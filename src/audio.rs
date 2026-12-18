//! Low-latency sample player (cpal) with scheduled start/stop, like the Web Audio engine.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use rustysynth::{SoundFont, Synthesizer, SynthesizerSettings};

struct Voice {
    serial: u64,
    buf: Arc<Vec<f32>>,
    pos: usize,
    gain: f32,
    delay: u32,
    note: String,
    part: String,
    rel_delay: Option<u32>,
    rel_t: u32,
    stop_kind: bool, // true: key release (0.4s), false: retrigger (0.2s)
    releasing: bool,
    dead: bool,
}

struct Mixer {
    voices: Vec<Voice>,
    next_voice_serial: u64,
    sr: f32,
    master: f32,
}

const MAX_SIMULTANEOUS_VOICES: usize = 512;

pub enum AudioAction {
    Play { note: String, gain: f32, delay_ms: f64, part: String },
    Stop { note: String, delay_ms: f64, part: String },
}

impl Mixer {
    fn render(&mut self, out: &mut [f32], channels: usize) {
        out.iter_mut().for_each(|s| *s = 0.0);
        let sr = self.sr;
        let frames = out.len() / channels;
        for v in self.voices.iter_mut() {
            for f in 0..frames {
                if v.delay > 0 {
                    v.delay -= 1;
                    continue;
                }
                if !v.releasing {
                    if let Some(d) = v.rel_delay.as_mut() {
                        if *d == 0 {
                            v.releasing = true;
                        } else {
                            *d -= 1;
                        }
                    }
                }
                let mut env = 1.0f32;
                if v.releasing {
                    let t = v.rel_t as f32 / sr;
                    v.rel_t += 1;
                    env = if v.stop_kind {
                        if t < 0.16 {
                            1.0 - 0.9 * (t / 0.16)
                        } else if t < 0.4 {
                            0.1 * (1.0 - (t - 0.16) / 0.24)
                        } else {
                            v.dead = true;
                            0.0
                        }
                    } else if t < 0.2 {
                        1.0 - t / 0.2
                    } else {
                        v.dead = true;
                        0.0
                    };
                }
                if v.dead {
                    break;
                }
                let Some(&s) = v.buf.get(v.pos) else {
                    v.dead = true;
                    break;
                };
                v.pos += 1;
                let x = s * v.gain * env;
                for c in 0..channels {
                    out[f * channels + c] += x;
                }
            }
        }
        self.voices.retain(|v| !v.dead);
        let m = self.master * 0.5;
        for s in out.iter_mut() {
            *s = (*s * m).tanh();
        }
    }
}

type Bank = Arc<Mutex<HashMap<String, Arc<Vec<f32>>>>>;

/// A preset (bank + program) inside a SoundFont.
#[derive(Clone)]
pub struct Sf2Preset {
    pub bank: i32,
    pub patch: i32,
    pub name: String,
}

/// State of the SoundFont picker, shared between the loader thread and the UI.
#[derive(Clone)]
pub enum Sf2Status {
    Idle,
    Loading(String),
    Ready { file: String, font: Arc<SoundFont>, presets: Arc<Vec<Sf2Preset>> },
    Failed(String),
}

pub type Sf2Shared = Arc<Mutex<Sf2Status>>;

/// Seconds of each key rendered from the SoundFont. Held notes end here (with a short fade).
const SF2_NOTE_SECONDS: f32 = 5.0;

#[derive(Clone)]
struct Sf2Ctx {
    bank: Bank,
    generation: Arc<AtomicU64>,
    loaded: Arc<AtomicUsize>,
    total: Arc<AtomicUsize>,
    sr: u32,
}

pub struct Audio {
    mixer: Arc<Mutex<Mixer>>,
    bank: Bank,
    pub sf2: Sf2Shared,
    sf2_gen: Arc<AtomicU64>,
    pub sample_rate: u32,
    pub ok: bool,
    _stream: Option<cpal::Stream>,
    generation: Arc<AtomicU64>,
    pub loaded: Arc<AtomicUsize>,
    pub total: Arc<AtomicUsize>,
    /// Live callback diagnostics used by the F10 performance overlay.
    pub active_voices: Arc<AtomicUsize>,
    pub callback_last_us: Arc<AtomicU64>,
    pub callback_max_us: Arc<AtomicU64>,
    pub callback_overruns: Arc<AtomicU64>,
}

/// Lightweight handle for scheduling note audio from the note dispatcher thread.
#[derive(Clone)]
pub struct AudioHandle {
    mixer: Arc<Mutex<Mixer>>,
    bank: Bank,
}

fn build<T: SizedSample + FromSample<f32>>(
    dev: &cpal::Device,
    cfg: &cpal::StreamConfig,
    mixer: Arc<Mutex<Mixer>>,
    active_voices: Arc<AtomicUsize>,
    callback_last_us: Arc<AtomicU64>,
    callback_max_us: Arc<AtomicU64>,
    callback_overruns: Arc<AtomicU64>,
) -> Result<cpal::Stream, cpal::BuildStreamError> {
    let ch = cfg.channels as usize;
    let sr = cfg.sample_rate.0.max(1) as u64;
    let mut tmp: Vec<f32> = Vec::new();
    dev.build_output_stream(
        cfg,
        move |data: &mut [T], _| {
            let started = std::time::Instant::now();
            tmp.resize(data.len(), 0.0);
            if let Ok(mut m) = mixer.lock() {
                m.render(&mut tmp, ch);
                active_voices.store(m.voices.len(), Ordering::Relaxed);
            } else {
                tmp.iter_mut().for_each(|s| *s = 0.0);
            }
            for (o, s) in data.iter_mut().zip(tmp.iter()) {
                *o = T::from_sample(*s);
            }
            let elapsed_us = started.elapsed().as_micros().min(u64::MAX as u128) as u64;
            callback_last_us.store(elapsed_us, Ordering::Relaxed);
            callback_max_us.fetch_max(elapsed_us, Ordering::Relaxed);
            let expected_us = ((data.len() / ch.max(1)) as u64).saturating_mul(1_000_000) / sr;
            if elapsed_us > expected_us {
                callback_overruns.fetch_add(1, Ordering::Relaxed);
            }
        },
        |e| eprintln!("audio error: {e}"),
        None,
    )
}

impl Audio {
    pub fn new(volume: f32) -> Audio {
        let mut sr = 44100u32;
        let mixer = Arc::new(Mutex::new(Mixer { voices: vec![], next_voice_serial: 0, sr: sr as f32, master: volume }));
        let mut stream = None;
        let active_voices = Arc::new(AtomicUsize::new(0));
        let callback_last_us = Arc::new(AtomicU64::new(0));
        let callback_max_us = Arc::new(AtomicU64::new(0));
        let callback_overruns = Arc::new(AtomicU64::new(0));
        let host = cpal::default_host();
        if let Some(dev) = host.default_output_device() {
            if let Ok(cfg) = dev.default_output_config() {
                sr = cfg.sample_rate().0;
                mixer.lock().unwrap().sr = sr as f32;
                let sc = cfg.config();
                let res = match cfg.sample_format() {
                    cpal::SampleFormat::F32 => build::<f32>(&dev, &sc, mixer.clone(), active_voices.clone(), callback_last_us.clone(), callback_max_us.clone(), callback_overruns.clone()),
                    cpal::SampleFormat::I16 => build::<i16>(&dev, &sc, mixer.clone(), active_voices.clone(), callback_last_us.clone(), callback_max_us.clone(), callback_overruns.clone()),
                    cpal::SampleFormat::U16 => build::<u16>(&dev, &sc, mixer.clone(), active_voices.clone(), callback_last_us.clone(), callback_max_us.clone(), callback_overruns.clone()),
                    _ => Err(cpal::BuildStreamError::StreamConfigNotSupported),
                };
                if let Ok(s) = res {
                    if s.play().is_ok() {
                        stream = Some(s);
                    }
                }
            }
        }
        Audio {
            mixer,
            bank: Arc::new(Mutex::new(HashMap::new())),
            sf2: Arc::new(Mutex::new(Sf2Status::Idle)),
            sf2_gen: Arc::new(AtomicU64::new(0)),
            sample_rate: sr,
            ok: stream.is_some(),
            _stream: stream,
            generation: Arc::new(AtomicU64::new(0)),
            loaded: Arc::new(AtomicUsize::new(0)),
            total: Arc::new(AtomicUsize::new(0)),
            active_voices,
            callback_last_us,
            callback_max_us,
            callback_overruns,
        }
    }

    pub fn set_volume(&self, v: f32) {
        if let Ok(mut m) = self.mixer.lock() {
            m.master = v;
        }
    }

    pub fn has(&self, note: &str) -> bool {
        self.bank.lock().map(|b| b.contains_key(note)).unwrap_or(false)
    }

    pub fn handle(&self) -> AudioHandle {
        AudioHandle { mixer: self.mixer.clone(), bank: self.bank.clone() }
    }

    pub fn play(&self, note: &str, vol: f32, delay_ms: f64, part: &str) {
        self.handle().play(note, vol, delay_ms, part);
    }

    pub fn stop(&self, note: &str, delay_ms: f64, part: &str) {
        self.handle().stop(note, delay_ms, part);
    }

    fn sf2_ctx(&self) -> Sf2Ctx {
        Sf2Ctx { bank: self.bank.clone(), generation: self.generation.clone(), loaded: self.loaded.clone(), total: self.total.clone(), sr: self.sample_rate }
    }

    /// Parse a `.sf2` on a background thread and publish its presets in `self.sf2`.
    /// With `apply = Some((bank, patch))` the preset is rendered into the key bank right after loading.
    /// `keys` are the piano key names in order (index 0 = MIDI note 21).
    pub fn sf2_open(&self, path: PathBuf, file: String, apply: Option<(i32, i32)>, keys: Vec<String>) {
        let token = self.sf2_gen.fetch_add(1, Ordering::SeqCst) + 1;
        *self.sf2.lock().unwrap() = Sf2Status::Loading(file.clone());
        let (shared, sgen, ctx) = (self.sf2.clone(), self.sf2_gen.clone(), self.sf2_ctx());
        let _ = std::thread::Builder::new().name("sf2-load".into()).spawn(move || {
            let parsed = std::fs::File::open(&path)
                .map_err(|e| e.to_string())
                .and_then(|f| SoundFont::new(&mut std::io::BufReader::new(f)).map_err(|e| e.to_string()));
            if sgen.load(Ordering::SeqCst) != token {
                return;
            }
            match parsed {
                Ok(font) => {
                    let font = Arc::new(font);
                    let presets = Arc::new(sf2_presets(&font));
                    *shared.lock().unwrap() = Sf2Status::Ready { file, font: font.clone(), presets };
                    if let Some((bank, patch)) = apply {
                        sf2_render_blocking(&ctx, &font, bank, patch, &keys);
                    }
                }
                Err(e) => *shared.lock().unwrap() = Sf2Status::Failed(e),
            }
        });
    }

    /// Render one preset of an already loaded SoundFont into the key bank (background thread).
    pub fn sf2_render(&self, font: Arc<SoundFont>, bank: i32, patch: i32, keys: Vec<String>) {
        let ctx = self.sf2_ctx();
        let _ = std::thread::Builder::new().name("sf2-render".into()).spawn(move || {
            sf2_render_blocking(&ctx, &font, bank, patch, &keys);
        });
    }

    /// Drop any loaded SoundFont (a normal pack is being selected instead).
    pub fn sf2_clear(&self) {
        self.sf2_gen.fetch_add(1, Ordering::SeqCst);
        *self.sf2.lock().unwrap() = Sf2Status::Idle;
    }

    /// Load `<dir>/<key><ext>` for every key listed in `<dir>/info.json` (or all 88 default keys).
    pub fn load_pack(&self, dir: PathBuf, all_keys: Vec<String>) {
        let gen = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.bank.lock().unwrap().clear();
        self.loaded.store(0, Ordering::SeqCst);
        let (keys, ext) = pack_info(&dir, all_keys);
        self.total.store(keys.len(), Ordering::SeqCst);
        let (bank, genref, loaded, sr) =
            (self.bank.clone(), self.generation.clone(), self.loaded.clone(), self.sample_rate);
        std::thread::spawn(move || {
            // Decode on all cores: workers pull the next key from a shared counter.
            let keys = Arc::new(keys);
            let next = Arc::new(AtomicUsize::new(0));
            let dir = Arc::new(dir);
            let ext = Arc::new(ext);
            // Decoding every sample on all available cores makes startup compete with
            // the UI and can pin a workstation at 100%. Two workers keep loading
            // concurrent while leaving CPU available for rendering and other apps.
            let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(1, 2);
            let workers: Vec<_> = (0..n)
                .map(|_| {
                    let (keys, next, dir, ext) = (keys.clone(), next.clone(), dir.clone(), ext.clone());
                    let (bank, genref, loaded) = (bank.clone(), genref.clone(), loaded.clone());
                    std::thread::spawn(move || loop {
                        let i = next.fetch_add(1, Ordering::SeqCst);
                        if i >= keys.len() || genref.load(Ordering::SeqCst) != gen {
                            return;
                        }
                        let k = &keys[i];
                        if let Some(buf) = decode(&dir.join(format!("{k}{ext}")), sr) {
                            if genref.load(Ordering::SeqCst) != gen {
                                return;
                            }
                            bank.lock().unwrap().insert(k.clone(), Arc::new(buf));
                        }
                        loaded.fetch_add(1, Ordering::SeqCst);
                    })
                })
                .collect();
            for w in workers {
                let _ = w.join();
            }
        });
    }
}

impl AudioHandle {
    pub fn play(&self, note: &str, vol: f32, delay_ms: f64, part: &str) {
        self.schedule_batch([AudioAction::Play { note: note.to_string(), gain: vol, delay_ms, part: part.to_string() }]);
    }

    pub fn stop(&self, note: &str, delay_ms: f64, part: &str) {
        self.schedule_batch([AudioAction::Stop { note: note.to_string(), delay_ms, part: part.to_string() }]);
    }

    pub fn schedule_batch(&self, actions: impl IntoIterator<Item = AudioAction>) {
        let mut chunk = Vec::with_capacity(256);
        for action in actions {
            chunk.push(action);
            if chunk.len() == 256 {
                self.schedule_chunk(std::mem::replace(&mut chunk, Vec::with_capacity(256)));
            }
        }
        if !chunk.is_empty() { self.schedule_chunk(chunk); }
    }

    fn schedule_chunk(&self, actions: Vec<AudioAction>) {
        let Ok(bank) = self.bank.lock() else { return };
        let Ok(mut mixer) = self.mixer.lock() else { return };
        for action in actions {
            match action {
                AudioAction::Play { note, gain, delay_ms, part } => {
                    let Some(buf) = bank.get(&note).cloned() else { continue };
                    let delay = (delay_ms.max(0.0) / 1000.0 * mixer.sr as f64) as u32;
                    if mixer.voices.len() >= MAX_SIMULTANEOUS_VOICES {
                        // Replace the quietest voice. Serial age remains reliable
                        // after swap_remove changes Vec order.
                        let weakest = mixer.voices.iter().enumerate()
                            .min_by(|(_, a), (_, b)| {
                                a.gain.abs().total_cmp(&b.gain.abs()).then_with(|| a.serial.cmp(&b.serial))
                            });
                        if let Some((index, voice)) = weakest {
                            if gain.abs() < voice.gain.abs() {
                                continue;
                            }
                            mixer.voices.swap_remove(index);
                        } else {
                            continue;
                        }
                    }
                    // Only begin the old same-note voices' retrigger release
                    // after the incoming voice has passed the cap policy. A
                    // rejected quiet note must not silence an existing one.
                    for voice in mixer.voices.iter_mut() {
                        if voice.note == note && voice.rel_delay.is_none() {
                            voice.rel_delay = Some(delay);
                            voice.stop_kind = false;
                        }
                    }
                    mixer.next_voice_serial = mixer.next_voice_serial.wrapping_add(1);
                    let serial = mixer.next_voice_serial;
                    // Bound callback work during extreme same-pitch note floods.
                    mixer.voices.push(Voice {
                        serial, buf, pos: 0, gain, delay, note, part, rel_delay: None, rel_t: 0,
                        stop_kind: false, releasing: false, dead: false,
                    });
                }
                AudioAction::Stop { note, delay_ms, part } => {
                    let delay = (delay_ms.max(0.0) / 1000.0 * mixer.sr as f64) as u32;
                    if let Some(voice) = mixer.voices.iter_mut().rev().find(|v| v.note == note && v.part == part && v.rel_delay.is_none()) {
                        voice.rel_delay = Some(delay);
                        voice.stop_kind = true;
                    }
                }
            }
        }
    }
}

pub fn pack_info(dir: &Path, default_keys: Vec<String>) -> (Vec<String>, String) {
    if let Ok(s) = std::fs::read_to_string(dir.join("info.json")) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&s) {
            let keys: Vec<String> = v["keys"]
                .as_array()
                .map(|a| a.iter().filter_map(|k| k.as_str().map(String::from)).collect())
                .unwrap_or_else(|| default_keys.clone());
            let ext = v["ext"].as_str().unwrap_or(".mp3").to_string();
            return (keys, ext);
        }
    }
    (default_keys, ".mp3".into())
}

/// Folder names inside the sounds dir (each one is a pack).
pub fn list_packs(sounds_dir: &str) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(sounds_dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().is_dir())
                .filter_map(|e| e.file_name().into_string().ok())
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|s| s.to_lowercase());
    v
}

fn sf2_presets(font: &SoundFont) -> Vec<Sf2Preset> {
    let mut v: Vec<Sf2Preset> = font
        .get_presets()
        .iter()
        .map(|p| Sf2Preset {
            bank: p.get_bank_number(),
            patch: p.get_patch_number(),
            name: p.get_name().trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string(),
        })
        .collect();
    v.sort_by_key(|p| (p.bank, p.patch));
    v.dedup_by_key(|p| (p.bank, p.patch));
    v
}

/// Render one key with the given preset: note held for `SF2_NOTE_SECONDS`, mono, silence trimmed, short tail fade.
fn sf2_render_key(font: &Arc<SoundFont>, sr: u32, bank: i32, patch: i32, midi: i32) -> Option<Vec<f32>> {
    let mut settings = SynthesizerSettings::new(sr as i32);
    settings.enable_reverb_and_chorus = false;
    let mut synth = Synthesizer::new(font, &settings).ok()?;
    synth.set_master_volume(0.8);
    // Bank 128+ is percussion: that lives on channel 9, where rustysynth adds 128 to the bank itself.
    let (ch, cc_bank) = if bank >= 128 { (9, bank - 128) } else { (0, bank) };
    synth.process_midi_message(ch, 0xB0, 0, cc_bank);
    synth.process_midi_message(ch, 0xC0, patch, 0);
    synth.note_on(ch, midi, 100);
    let total = (sr as f32 * SF2_NOTE_SECONDS) as usize;
    let mut out: Vec<f32> = Vec::with_capacity(total);
    let mut l = vec![0f32; 4096];
    let mut r = vec![0f32; 4096];
    while out.len() < total {
        let n = (total - out.len()).min(4096);
        synth.render(&mut l[..n], &mut r[..n]);
        out.extend((0..n).map(|i| 0.5 * (l[i] + r[i])));
    }
    let mut end = out.len();
    while end > 0 && out[end - 1].abs() < 1e-4 {
        end -= 1;
    }
    if end == 0 {
        return None;
    }
    out.truncate(end);
    let fade = ((sr as f32 * 0.08) as usize).min(out.len());
    let start = out.len() - fade;
    for i in 0..fade {
        out[start + i] *= 1.0 - (i as f32 + 1.0) / fade as f32;
    }
    Some(out)
}

/// Replace the key bank with `keys` rendered from a SoundFont preset. Blocks until done (run on a thread).
fn sf2_render_blocking(ctx: &Sf2Ctx, font: &Arc<SoundFont>, bank: i32, patch: i32, keys: &[String]) {
    let gen = ctx.generation.fetch_add(1, Ordering::SeqCst) + 1;
    ctx.bank.lock().unwrap().clear();
    ctx.loaded.store(0, Ordering::SeqCst);
    ctx.total.store(keys.len(), Ordering::SeqCst);
    let next = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(1, 2);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::SeqCst);
                if i >= keys.len() || ctx.generation.load(Ordering::SeqCst) != gen {
                    return;
                }
                // The piano's key 0 is A0 = MIDI note 21.
                if let Some(buf) = sf2_render_key(font, ctx.sr, bank, patch, 21 + i as i32) {
                    if ctx.generation.load(Ordering::SeqCst) != gen {
                        return;
                    }
                    ctx.bank.lock().unwrap().insert(keys[i].clone(), Arc::new(buf));
                }
                ctx.loaded.fetch_add(1, Ordering::SeqCst);
            });
        }
    });
}

/// `.sf2` files inside the soundfont dir. Empty when the folder is missing.
pub fn list_soundfonts(dir: &str) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().is_file())
                .filter(|e| e.path().extension().and_then(|x| x.to_str()).map_or(false, |x| x.eq_ignore_ascii_case("sf2")))
                .filter_map(|e| e.file_name().into_string().ok())
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|s| s.to_lowercase());
    v
}

fn decode(path: &Path, target_sr: u32) -> Option<Vec<f32>> {
    if path.extension().and_then(|e| e.to_str()).map_or(false, |e| e.eq_ignore_ascii_case("mp3")) {
        let bytes = std::fs::read(path).ok()?;
        let decoded = nanomp3::decode_all::<f32>(&bytes);
        let channels = decoded.channels?.num() as usize;
        if channels == 0 || decoded.sample_rate == 0 {
            return None;
        }
        let mono = decoded
            .samples
            .chunks(channels)
            .map(|frame| frame.iter().sum::<f32>() / frame.len() as f32)
            .collect();
        return resample(mono, decoded.sample_rate, target_sr);
    }

    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;
    let file = std::fs::File::open(path).ok()?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(e) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(e);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .ok()?;
    let mut format = probed.format;
    let track = format.default_track()?.clone();
    let mut dec = symphonia::default::get_codecs().make(&track.codec_params, &Default::default()).ok()?;
    let src_sr = track.codec_params.sample_rate?;
    let mut mono: Vec<f32> = Vec::new();
    while let Ok(pkt) = format.next_packet() {
        if pkt.track_id() != track.id {
            continue;
        }
        if let Ok(buf) = dec.decode(&pkt) {
            let spec = *buf.spec();
            let ch = spec.channels.count().max(1);
            let mut sb = SampleBuffer::<f32>::new(buf.capacity() as u64, spec);
            sb.copy_interleaved_ref(buf);
            for fr in sb.samples().chunks(ch) {
                mono.push(fr.iter().sum::<f32>() / ch as f32);
            }
        }
    }
    if mono.is_empty() {
        return None;
    }
    resample(mono, src_sr, target_sr)
}

fn resample(mono: Vec<f32>, src_sr: u32, target_sr: u32) -> Option<Vec<f32>> {
    if mono.is_empty() || src_sr == 0 || target_sr == 0 {
        return None;
    }
    if src_sr == target_sr {
        return Some(mono);
    }
    let ratio = src_sr as f64 / target_sr as f64;
    let n = (mono.len() as f64 / ratio) as usize;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let p = i as f64 * ratio;
        let i0 = p as usize;
        let fr = (p - i0 as f64) as f32;
        let a = mono[i0];
        let b = *mono.get(i0 + 1).unwrap_or(&a);
        out.push(a + (b - a) * fr);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decodes_pack_sample() {
        let b = decode(Path::new("sounds/mppclassic/c1.mp3"), 48000).expect("decode");
        assert!(b.len() > 10000 && b.iter().any(|s| s.abs() > 0.01));
    }
}
