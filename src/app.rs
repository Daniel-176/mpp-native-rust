use crate::audio::{self, Audio};
use crate::config::{Config, LocalStorage};
use crate::i18n::I18n;
use crate::midi::{self, MidiEv};
use crate::model::*;
use crate::net::{now_ms, Event, Net, Out};
use crate::piano::{self, KeyDef};
use eframe::egui::{self, Color32, Key, Pos2, Rect, TextureHandle};
use serde_json::{json, Value};
use std::cmp::{Ordering as CmpOrdering, Reverse};
use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

pub struct Assets {
    pub crown: TextureHandle,
    pub crownsolo: TextureHandle,
    pub nochat: TextureHandle,
    pub cursor: TextureHandle,
    pub arrow: TextureHandle,
    pub volume: TextureHandle,
    pub reddit: TextureHandle,
    pub github: TextureHandle,
    pub discord: TextureHandle,
}

fn tex(ctx: &egui::Context, name: &str, bytes: &[u8]) -> TextureHandle {
    let img = image::load_from_memory(bytes).expect("asset").to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    ctx.load_texture(name, egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()), egui::TextureOptions::NEAREST)
}

pub enum Dialog {
    Motd(String),
    NewRoom { name: String, visible: bool },
    Rename { name: String, color: [u8; 3] },
    RoomSettings {
        visible: bool,
        chat: bool,
        crownsolo: bool,
        nocussing: bool,
        noindex: bool,
        allow_bots: bool,
        color: [u8; 3],
        color2: [u8; 3],
        limit: String,
    },
    ClientSettings,
    /// NextFrontend room-list modal (`#room-list`)
    RoomList,
    Language(usize),
    Account { token: String },
    TokenPrompt { token: String, remember: bool },
    LocalStorageEditor { entries: Vec<(String, String)>, error: Option<String> },
}

#[derive(PartialEq, Clone, Copy)]
pub enum Popup {
    None,
    Sound,
    Midi,
}

pub struct Notif {
    pub id: String,
    pub title: String,
    pub text: String,
    pub born: Instant,
    pub duration: f64,
}

pub struct KeyState {
    pub time_played: Option<Instant>,
    /// when this key's sample finished loading (drives the fade-in; `None` = not loaded, drawn at 20% alpha)
    pub loaded_at: Option<Instant>,
    pub blips: VecDeque<(Instant, Color32)>,
}

const MAX_NOTE_BLIPS_PER_KEY: usize = 20;

struct NoteBatch {
    notes: Vec<Value>,
    base_ms: f64,
    arrived: Instant,
    part_id: String,
    color: Color32,
}

struct PendingVisual {
    when: Instant,
    seq: u64,
    idx: usize,
    color: Color32,
    part_id: String,
}

impl PartialEq for PendingVisual {
    fn eq(&self, other: &Self) -> bool { self.when == other.when && self.seq == other.seq }
}
impl Eq for PendingVisual {}
impl PartialOrd for PendingVisual {
    fn partial_cmp(&self, other: &Self) -> Option<CmpOrdering> { Some(self.cmp(other)) }
}
impl Ord for PendingVisual {
    fn cmp(&self, other: &Self) -> CmpOrdering { self.when.cmp(&other.when).then_with(|| self.seq.cmp(&other.seq)) }
}

pub struct App {
    pub cfg: Config,
    pub(crate) local_storage: LocalStorage,
    pub i18n: I18n,
    pub net: Net,
    pub audio: Audio,
    pub assets: Assets,
    pub keys: Vec<KeyDef>,
    pub key_state: Vec<KeyState>,
    /// prerendered white/black key textures + the (ww, wh, bw, bh) they were built for
    pub piano_tex: Option<((i32, i32, i32, i32), TextureHandle, TextureHandle)>,
    pub(crate) images: crate::images::ImageCache,
    // protocol state
    pub net_status: String,
    pub net_error: Option<String>,
    pub show_log: bool,
    pub show_fps_graph: bool,
    frame_times_ms: VecDeque<f32>,
    last_frame_start: Option<Instant>,
    pub btn_rects: HashMap<String, Rect>,
    pub connected: bool,
    pub me_id: String,
    pub permissions: Value,
    pub account_info: Option<Value>,
    pub ppl: Vec<Participant>,
    pub channel: Option<ChannelInfo>,
    pub channels: Vec<ChannelInfo>,
    pub chat: Vec<ChatMsg>,
    pub quota: NoteQuota,
    pub last_quota_tick: Instant,
    // ui state
    pub bg_cur: (Color32, Color32),
    pub bg_target: (Color32, Color32),
    pub dropdown: bool,
    pub dropdown_scroll: f32,
    pub popup: Popup,
    /// the font set currently installed: true = bundled DejaVu Sans (NextFrontend)
    pub fonts_dejavu: bool,
    pub dialog: Option<Dialog>,
    pub menu: Option<(String, Pos2)>,
    pub notifs: Vec<Notif>,
    pub chat_input: String,
    pub focus_chat: bool,
    /// a reply button is being held: egui drops the chat input's focus on any press elsewhere, which would hide the
    /// button (shown only while chatting) before the mouse is released and swallow the click
    pub reply_press: bool,
    pub chatting: bool,
    /// pixels the focused chat list is scrolled up from the bottom
    pub chat_scroll: f32,
    /// (message id, sender name, sender uid)
    pub reply_to: Option<(String, String, String)>,
    pub dm_target: Option<(String, String)>,
    pub muted_notes: HashSet<String>,
    pub muted_chat: HashSet<String>,
    pub hidden_cursors: HashSet<String>,
    pub cursor_pos: HashMap<String, (f32, f32)>,
    pub name_play: HashMap<String, Instant>,
    pub pending_vis: BinaryHeap<Reverse<PendingVisual>>,
    visual_seq: u64,
    note_tx: Sender<NoteBatch>,
    note_vis_rx: Receiver<(Instant, usize, Color32, String)>,
    pub held_kb: HashMap<Key, usize>,
    pub mouse_key: Option<usize>,
    pub midi_held: HashMap<u8, usize>,
    /// util/actions.ts: sustain pedal / auto sustain and the notes still ringing after key-up
    pub sustain: bool,
    pub auto_sustain: bool,
    pub held_notes: std::collections::HashSet<usize>,
    pub sustained_notes: std::collections::HashSet<usize>,
    pub transpose: i32,
    pub last_mouse_send: Instant,
    pub last_mouse: (f32, f32),
    pub mouse_pct: (f32, f32),
    pub motd_shown: bool,
    pub packs: Vec<String>,
    pub soundfonts: Vec<String>,
    pub midi_rx: Receiver<MidiEv>,
    pub midi_tx: Sender<MidiEv>,
    pub midi_conn: Option<midir::MidiInputConnection<()>>,
    pub midi_ports: Vec<String>,
    pub midi_out: Sender<midi::OutCmd>,
    pub midi_out_ports: Vec<String>,
}

/// CSS: `font: 20pt verdana, "DejaVu Sans", sans-serif` (+ bold weights for status, chat names, titles).
pub fn load_fonts(ctx: &egui::Context, dejavu_first: bool) {
    let mut fonts = egui::FontDefinitions::default();
    let pairs: [(&str, &str); 9] = [
        ("C:\\Windows\\Fonts\\verdana.ttf", "C:\\Windows\\Fonts\\verdanab.ttf"),
        ("/usr/share/fonts/TTF/verdana.ttf", "/usr/share/fonts/TTF/verdanab.ttf"),
        ("/usr/share/fonts/TTF/Verdana.ttf", "/usr/share/fonts/TTF/Verdana_Bold.ttf"),
        ("/usr/share/fonts/truetype/msttcorefonts/Verdana.ttf", "/usr/share/fonts/truetype/msttcorefonts/Verdana_Bold.ttf"),
        ("/System/Library/Fonts/Supplemental/Verdana.ttf", "/System/Library/Fonts/Supplemental/Verdana Bold.ttf"),
        ("C:\\Windows\\Fonts\\DejaVuSans.ttf", "C:\\Windows\\Fonts\\DejaVuSans-Bold.ttf"),
        ("/usr/share/fonts/TTF/DejaVuSans.ttf", "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf"),
        ("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"),
        ("/usr/share/fonts/dejavu/DejaVuSans.ttf", "/usr/share/fonts/dejavu/DejaVuSans-Bold.ttf"),
    ];
    let cjk = [
        "C:\\Windows\\Fonts\\msyh.ttc",
        "C:\\Windows\\Fonts\\malgun.ttf",
        "C:\\Windows\\Fonts\\YuGothR.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/OTF/NotoSansCJK-Regular.ttc",
        "/System/Library/Fonts/PingFang.ttc",
    ];
    // Browser fonts fall through to platform symbol fonts for glyphs Verdana lacks.
    // egui needs that fallback chain explicitly or MPP names full of Unicode symbols
    // become tofu squares even though the browser frontend renders them correctly.
    let symbols = [
        "C:\\Windows\\Fonts\\seguisym.ttf",
        "C:\\Windows\\Fonts\\seguiemj.ttf",
        "/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/System/Library/Fonts/Apple Symbols.ttf",
    ];
    let mut bold_names: Vec<String> = vec![];
    let mut found = false;
    // NextFrontend (mppnet-experimental screen.css): `font-family: 'DejaVu Sans'` only, no Verdana. The font is bundled,
    // so it also works where DejaVu isn't installed.
    if dejavu_first {
        fonts.font_data.insert("main".into(), std::sync::Arc::new(egui::FontData::from_static(include_bytes!("../assets/fonts/DejaVuSans.ttf"))));
        fonts.families.get_mut(&egui::FontFamily::Proportional).unwrap().insert(0, "main".into());
        fonts.font_data.insert("main-bold".into(), std::sync::Arc::new(egui::FontData::from_static(include_bytes!("../assets/fonts/DejaVuSans-Bold.ttf"))));
        bold_names.push("main-bold".into());
        found = true;
    }
    for (r, b) in pairs {
        if found {
            break;
        }
        if let Ok(bytes) = std::fs::read(r) {
            crate::logi!("font: using {r}");
            fonts.font_data.insert("main".into(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
            fonts.families.get_mut(&egui::FontFamily::Proportional).unwrap().insert(0, "main".into());
            if let Ok(bb) = std::fs::read(b) {
                fonts.font_data.insert("main-bold".into(), std::sync::Arc::new(egui::FontData::from_owned(bb)));
                bold_names.push("main-bold".into());
            }
            found = true;
            break;
        }
    }
    if !found {
        crate::logw!("font: neither Verdana nor DejaVu Sans found, using egui's built-in font");
    }
    if let Some(b) = cjk.iter().find_map(|p| std::fs::read(p).ok()) {
        fonts.font_data.insert("cjk".into(), std::sync::Arc::new(egui::FontData::from_owned(b)));
        for f in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            fonts.families.get_mut(&f).unwrap().push("cjk".into());
        }
    }
    if let Some(b) = symbols.iter().find_map(|p| std::fs::read(p).ok()) {
        fonts.font_data.insert("symbols".into(), std::sync::Arc::new(egui::FontData::from_owned(b)));
        for f in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            fonts.families.get_mut(&f).unwrap().push("symbols".into());
        }
    }
    // "bold" family: bold face first, then the regular fallbacks (so every glyph still renders)
    let mut bold_family = bold_names;
    bold_family.extend(fonts.families[&egui::FontFamily::Proportional].clone());
    fonts.families.insert(egui::FontFamily::Name("bold".into()), bold_family);
    ctx.set_fonts(fonts);
}

pub fn bold(size: f32) -> egui::FontId {
    egui::FontId::new(size, egui::FontFamily::Name("bold".into()))
}

pub fn strip_html(s: &str) -> String {
    let s = s.replace("<br>", "\n").replace("<br/>", "\n");
    let mut out = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"")
}

pub fn darken(c: Color32, n: u8) -> Color32 {
    Color32::from_rgb(c.r().saturating_sub(n), c.g().saturating_sub(n), c.b().saturating_sub(n))
}

impl App {
    pub fn theme(&self) -> crate::theme::Theme {
        crate::theme::ThemeId::from_key(&self.cfg.theme).theme()
    }

    /// Background (centre, edge) for a room's settings: its colour (`color2` defaults to colour - 0x40), else the theme default.
    pub fn channel_bg(&self, settings: &Value) -> (Color32, Color32) {
        match settings.get("color").and_then(|c| c.as_str()) {
            Some(c) if !self.cfg.force_dark_bg => {
                let a = parse_color(c);
                let b = settings.get("color2").and_then(|c| c.as_str()).map(parse_color).unwrap_or(darken(a, 0x40));
                (a, b)
            }
            _ => self.theme().default_bg,
        }
    }

    pub fn new(cc: &eframe::CreationContext<'_>) -> App {
        let ctx = &cc.egui_ctx;
        load_fonts(ctx, false);
        let mut v = egui::Visuals::dark();
        v.override_text_color = None;
        ctx.set_visuals(v);
        let mut cfg = Config::load();
        let local_storage = LocalStorage::load();
        // A malformed file has no usable values: applying it would reset config.json.
        if local_storage.present && !local_storage.malformed {
            local_storage.apply(&mut cfg, true);
        } else if !local_storage.present {
            // frontend-main writes this on the first visit.
            cfg.has_been_here_before = true;
        }
        {
            let args: Vec<String> = std::env::args().collect();
            for w in args.windows(2) {
                match w[0].as_str() {
                    "--url" => cfg.ws_url = w[1].clone(),
                    "--origin" => cfg.origin = w[1].clone(),
                    _ => {}
                }
            }
        }
        crate::logi!("config: url={} origin={} saved token={}", cfg.ws_url, cfg.origin, if cfg.token.is_some() { "yes" } else { "no" });
        let assets = Assets {
            crown: tex(ctx, "crown", include_bytes!("../assets/crown.png")),
            crownsolo: tex(ctx, "crownsolo", include_bytes!("../assets/crownsolo.png")),
            nochat: tex(ctx, "nochat", include_bytes!("../assets/no-chat.png")),
            cursor: tex(ctx, "cursor", include_bytes!("../assets/cursor.png")),
            arrow: tex(ctx, "arrow", include_bytes!("../assets/arrow.png")),
            volume: tex(ctx, "volume", include_bytes!("../assets/volume2.png")),
            reddit: tex(ctx, "reddit", include_bytes!("../assets/reddit.ico")),
            github: tex(ctx, "github", include_bytes!("../assets/github.ico")),
            discord: tex(ctx, "discord", include_bytes!("../assets/discord.ico")),
        };
        let keys = piano::build_keys();
        let key_state = keys.iter().map(|_| KeyState { time_played: None, loaded_at: None, blips: VecDeque::new() }).collect();
        let audio = Audio::new(cfg.volume);
        let names: Vec<String> = keys.iter().map(|k| k.name.clone()).collect();
        let sf2_startup = cfg.sf2_file.clone().filter(|f| std::path::Path::new(&cfg.sf2_dir).join(f).is_file());
        if let Some(f) = sf2_startup {
            audio.sf2_open(std::path::Path::new(&cfg.sf2_dir).join(&f), f, Some((cfg.sf2_bank, cfg.sf2_patch)), names);
        } else {
            audio.load_pack(std::path::Path::new(&cfg.sounds_dir).join(&cfg.sound_pack), names);
        }
        let key_indices: HashMap<String, usize> = keys.iter().enumerate().map(|(i, k)| (k.name.clone(), i)).collect();
        let audio_notes = audio.handle();
        let midi_out = midi::spawn_output();
        let midi_notes = midi_out.clone();
        let (note_tx, note_rx) = channel::<NoteBatch>();
        let (note_vis_tx, note_vis_rx) = channel::<(Instant, usize, Color32, String)>();
        std::thread::Builder::new().name("mpp-note-dispatch".into()).spawn(move || {
            while let Ok(batch) = note_rx.recv() {
                let mut audio_actions = Vec::with_capacity(batch.notes.len());
                for note in batch.notes {
                    let name = note.get("n").and_then(Value::as_str).unwrap_or("");
                    let mut ms = batch.base_ms + note.get("d").and_then(Value::as_f64).unwrap_or(0.0);
                    if ms < 0.0 { ms = 0.0; }
                    if ms > 10000.0 { continue; }
                    if !key_indices.contains_key(name) { continue; }
                    let remaining_ms = (ms - batch.arrived.elapsed().as_secs_f64() * 1000.0).max(0.0);
                    // MIDI out: key 0 (a-1) is MIDI note 21
                    let midi_note = key_indices[name] as u8 + 21;
                    let midi_due = Instant::now() + Duration::from_secs_f64(remaining_ms / 1000.0);
                    let velocity = if note.get("s").is_some() {
                        0
                    } else {
                        (note.get("v").map(num).unwrap_or(DEFAULT_VELOCITY).clamp(0.0, 1.0) * 100.0) as u8
                    };
                    let _ = midi_notes.send(midi::OutCmd::Note { due: midi_due, note: midi_note, velocity });
                    if note.get("s").is_some() {
                        audio_actions.push(audio::AudioAction::Stop {
                            note: name.to_owned(), delay_ms: remaining_ms, part: batch.part_id.clone(),
                        });
                    } else {
                        let vel = note.get("v").map(num).unwrap_or(DEFAULT_VELOCITY).clamp(0.0, 1.0);
                        audio_actions.push(audio::AudioAction::Play {
                            note: name.to_owned(), gain: vel, delay_ms: remaining_ms, part: batch.part_id.clone(),
                        });
                        let idx = key_indices[name];
                        let due = batch.arrived + Duration::from_millis(ms as u64);
                        let _ = note_vis_tx.send((due, idx, batch.color, batch.part_id.clone()));
                    }
                }
                audio_notes.schedule_batch(audio_actions);
            }
        }).expect("note dispatch thread");
        let net = Net::spawn(ctx.clone(), cfg.ws_url.clone(), cfg.origin.clone(), cfg.token.clone(), cfg.last_room.clone());
        let (midi_tx, midi_rx) = channel();
        let default_bg = crate::theme::ThemeId::from_key(&cfg.theme).theme().default_bg;
        let muted_notes = cfg.piano_mutes.iter().cloned().collect();
        let muted_chat = cfg.chat_mutes.iter().cloned().collect();
        let hidden_cursors = cfg.cursor_hides.iter().cloned().collect();
        let mut app = App {
            i18n: I18n::new(&cfg.language),
            packs: audio::list_packs(&cfg.sounds_dir),
            soundfonts: audio::list_soundfonts(&cfg.sf2_dir),
            cfg,
            local_storage,
            net,
            audio,
            assets,
            keys,
            key_state,
            piano_tex: None,
            images: crate::images::ImageCache::new(ctx.clone()),
            net_status: "Waiting for token...".into(),
            net_error: None,
            show_log: crate::log::verbose(),
            show_fps_graph: false,
            frame_times_ms: VecDeque::with_capacity(120),
            last_frame_start: None,
            btn_rects: HashMap::new(),
            connected: false,
            me_id: String::new(),
            permissions: json!({}),
            account_info: None,
            ppl: vec![],
            channel: None,
            channels: vec![],
            chat: vec![],
            quota: NoteQuota::new(),
            last_quota_tick: Instant::now(),
            bg_cur: default_bg,
            bg_target: default_bg,
            dropdown: false,
            dropdown_scroll: 0.0,
            popup: Popup::None,
            fonts_dejavu: false,
            dialog: None,
            menu: None,
            notifs: vec![],
            chat_input: String::new(),
            focus_chat: false,
            reply_press: false,
            chatting: false,
            chat_scroll: 0.0,
            reply_to: None,
            dm_target: None,
            muted_notes,
            muted_chat,
            hidden_cursors,
            cursor_pos: HashMap::new(),
            name_play: HashMap::new(),
            pending_vis: BinaryHeap::new(),
            visual_seq: 0,
            note_tx,
            note_vis_rx,
            held_kb: HashMap::new(),
            mouse_key: None,
            midi_held: HashMap::new(),
            sustain: false,
            auto_sustain: false,
            held_notes: Default::default(),
            sustained_notes: Default::default(),
            transpose: 0,
            last_mouse_send: Instant::now(),
            last_mouse: (-10.0, -10.0),
            mouse_pct: (0.0, 0.0),
            motd_shown: false,
            midi_rx,
            midi_tx,
            midi_conn: None,
            midi_ports: vec![],
            midi_out,
            midi_out_ports: vec![],
        };
        if app.cfg.token.as_ref().map_or(true, |t| t.trim().is_empty()) {
            app.dialog = Some(Dialog::TokenPrompt {
                token: String::new(),
                remember: app.cfg.remember_token,
            });
            crate::logi!("window ready; no saved token, showing the token dialog");
        } else {
            let _ = app.net.tx.send(Out::Start);
            crate::logi!("window ready; starting with saved token");
        }
        app.save_local_storage();
        if let Some(name) = app.cfg.midi_output.clone() {
            let _ = app.midi_out.send(midi::OutCmd::Select(Some(name)));
        }
        if let Some(name) = app.cfg.midi_input.clone() {
            app.midi_conn = midi::connect(&name, app.midi_tx.clone(), ctx.clone());
        }
        app
    }

    pub fn tr(&self, k: &str) -> String {
        self.i18n.t(k)
    }

    pub fn save_local_storage(&mut self) {
        self.cfg.piano_mutes = self.muted_notes.iter().cloned().collect();
        self.cfg.piano_mutes.sort();
        self.cfg.chat_mutes = self.muted_chat.iter().cloned().collect();
        self.cfg.chat_mutes.sort();
        self.cfg.cursor_hides = self.hidden_cursors.iter().cloned().collect();
        self.cfg.cursor_hides.sort();
        let values = &mut self.local_storage.values;
        if self.cfg.remember_token {
            if let Some(token) = &self.cfg.token { values.insert("token".into(), token.clone()); }
        } else {
            values.remove("token");
        }
        let set_text = |values: &mut std::collections::BTreeMap<String, String>, key: &str, value: String, default: &str, always: bool| {
            if always || value != default || values.contains_key(key) { values.insert(key.into(), value); }
        };
        set_text(values, "volume", self.cfg.volume.to_string(), "0.6", true);
        set_text(values, "soundSelection", self.cfg.sound_pack.clone(), "mppclassic", false);
        set_text(values, "channelBeforeLogin", self.cfg.last_room.clone(), "lobby", false);
        set_text(values, "pianoMutes", self.cfg.piano_mutes.join(","), "", false);
        set_text(values, "chatMutes", self.cfg.chat_mutes.join(","), "", false);
        set_text(values, "cursorHides", self.cfg.cursor_hides.join(","), "", false);
        set_text(values, "highlightScaleNotes", self.cfg.highlight_scale_notes.clone(), "", false);
        macro_rules! store_bool {
            ($key:literal, $value:expr, $default:expr) => {
                set_text(values, $key, $value.to_string(), if $default { "true" } else { "false" }, false)
            };
        }
        store_bool!("showIdsInChat", self.cfg.show_ids, false);
        store_bool!("showTimestampsInChat", self.cfg.show_timestamps, false);
        store_bool!("noChatColors", self.cfg.no_chat_colors, false);
        store_bool!("noBackgroundColor", self.cfg.force_dark_bg, false);
        store_bool!("outputOwnNotes", self.cfg.output_own_notes, true);
        store_bool!("virtualPianoLayout", self.cfg.virtual_piano_layout, false);
        store_bool!("smoothCursor", self.cfg.smooth_cursor, false);
        store_bool!("showChatTooltips", self.cfg.show_chat_tooltips, false);
        store_bool!("showPianoNotes", self.cfg.show_piano_notes, false);
        store_bool!("hideAllCursors", self.cfg.hide_cursors, false);
        store_bool!("hidePiano", self.cfg.hide_piano, false);
        store_bool!("hideChat", self.cfg.hide_chat, false);
        store_bool!("noPreventDefault", self.cfg.no_prevent_default, false);
        store_bool!("hideBotUsers", self.cfg.hide_bots, false);
        store_bool!("cancelDMs", self.cfg.cancel_dms, false);
        store_bool!("hasSeenDMWarning", self.cfg.has_seen_dm_warning, false);
        store_bool!("snowflakes", self.cfg.snowflakes, false);
        store_bool!("disableMIDIDrumChannel", self.cfg.disable_midi_drum_channel, true);
        store_bool!("knowsHowToDm", self.cfg.knows_how_to_dm, false);
        store_bool!("knowsYouCanUseKeyboard", self.cfg.knows_you_can_use_keyboard, false);
        store_bool!("gHasBeenHereBefore", self.cfg.has_been_here_before, false);
        self.cfg.save();
        self.local_storage.save();
    }

    pub fn me(&self) -> Option<&Participant> {
        self.ppl.iter().find(|p| p.id == self.me_id)
    }
    pub fn find(&self, id: &str) -> Option<&Participant> {
        self.ppl.iter().find(|p| p.id == id)
    }
    pub fn is_owner(&self) -> bool {
        self.channel
            .as_ref()
            .and_then(|c| c.crown.as_ref())
            .and_then(|c| c.get("participantId"))
            .and_then(|p| p.as_str())
            .map(|p| p == self.me_id)
            .unwrap_or(false)
    }
    pub fn perm(&self, k: &str) -> bool {
        self.permissions.get(k).and_then(|b| b.as_bool()).unwrap_or(false)
    }
    pub fn prevents_playing(&self) -> bool {
        self.connected
            && !self.is_owner()
            && self.channel.as_ref().map(|c| c.flag("crownsolo")).unwrap_or(false)
            && !self.perm("playNotesAnywhere")
    }
    pub fn notify(&mut self, id: &str, title: &str, text: &str, duration: f64) {
        self.notifs.retain(|n| n.id != id);
        self.notifs.push(Notif { id: id.into(), title: title.into(), text: text.into(), born: Instant::now(), duration });
    }

    pub fn set_channel(&mut self, id: &str, set: Option<Value>) {
        let _ = self.net.tx.send(Out::SetChannel(id.to_string(), set));
    }

    /// Start loading a SoundFont so its presets can be listed in Sound Select.
    pub fn open_sf2(&mut self, file: &str) {
        let names: Vec<String> = self.keys.iter().map(|k| k.name.clone()).collect();
        self.audio.sf2_open(std::path::Path::new(&self.cfg.sf2_dir).join(file), file.to_string(), None, names);
    }

    /// Use one preset (bank voice) of the loaded SoundFont for the piano.
    pub fn apply_sf2(&mut self, file: &str, font: std::sync::Arc<rustysynth::SoundFont>, bank: i32, patch: i32) {
        self.cfg.sf2_file = Some(file.to_string());
        self.cfg.sf2_bank = bank;
        self.cfg.sf2_patch = patch;
        self.cfg.save();
        let names: Vec<String> = self.keys.iter().map(|k| k.name.clone()).collect();
        self.audio.sf2_render(font, bank, patch, names);
    }

    pub fn load_pack(&mut self, name: &str) {
        self.audio.sf2_clear();
        if self.cfg.sf2_file.take().is_some() {
            self.cfg.save();
        }
        self.cfg.sound_pack = name.to_string();
        self.save_local_storage();
        let names: Vec<String> = self.keys.iter().map(|k| k.name.clone()).collect();
        self.audio.load_pack(std::path::Path::new(&self.cfg.sounds_dir).join(name), names);
    }

    // ---------- network events ----------
    pub fn poll_net(&mut self) {
        while let Ok(ev) = self.net.rx.try_recv() {
            match ev {
                Event::Status(s) => self.net_status = s,
                Event::Error(e) => self.net_error = e,
                Event::Connected => self.net_error = None,
                Event::Disconnected => {
                    self.connected = false;
                    self.channel = None;
                    self.ppl.clear();
                    self.me_id.clear();
                    self.bg_target = self.theme().default_bg;
                }
                Event::Msg(m) => self.handle_msg(m),
            }
        }
    }

    fn upsert(&mut self, v: &Value) {
        if let Some(id) = v.get("id").or_else(|| v.get("_id")).and_then(|i| i.as_str()) {
            if let Some(p) = self.ppl.iter_mut().find(|p| p.id == id) {
                p.update(v);
            } else if let Some(p) = Participant::from_json(v) {
                self.ppl.push(p);
            }
        }
    }

    fn chat_from(&self, v: &Value) -> Option<ChatMsg> {
        let m = v.get("m")?.as_str()?;
        let (sender, recipient) = if m == "dm" {
            (Participant::from_json(v.get("sender")?)?, Participant::from_json(v.get("recipient")?))
        } else {
            (Participant::from_json(v.get("p")?)?, None)
        };
        Some(ChatMsg {
            id: v.get("id")?.as_str()?.to_string(),
            t: v.get("t").and_then(|t| t.as_f64()).unwrap_or_else(now_ms),
            text: v.get("a")?.as_str()?.to_string(),
            sender,
            recipient,
            reply_to: v.get("r").and_then(|r| r.as_str()).map(String::from),
            born: Instant::now(),
        })
    }

    fn handle_msg(&mut self, m: Value) {
        let kind = m.get("m").and_then(|x| x.as_str()).unwrap_or("").to_owned();
        match kind.as_str() {
            "hi" => {
                self.connected = true;
                if let Some(u) = m.get("u") {
                    if let Some(id) = u.get("_id").and_then(|i| i.as_str()) {
                        self.me_id = id.to_string();
                    }
                }
                self.permissions = m.get("permissions").cloned().unwrap_or(json!({}));
                self.account_info = m.get("accountInfo").cloned().filter(|a| !a.is_null());
                if let Some(t) = m.get("token").and_then(|t| t.as_str()) {
                    // Reconnects must use the newest token, remembered or not.
                    let _ = self.net.tx.send(crate::net::Out::SetToken(Some(t.to_string())));
                    if self.cfg.remember_token {
                        self.cfg.token = Some(t.to_string());
                        self.save_local_storage();
                    }
                }
                if !self.motd_shown {
                    if let Some(t) = m.get("motd").and_then(|t| t.as_str()) {
                        self.motd_shown = true;
                        self.dialog = Some(Dialog::Motd(t.to_string()));
                    }
                }
            }
            "ch" => {
                if let Some(ch) = m.get("ch").and_then(ChannelInfo::from_json) {
                    if let Some(p) = m.get("p").and_then(|p| p.as_str()) {
                        self.me_id = p.to_string();
                    }
                    if let Some(arr) = m.get("ppl").and_then(|p| p.as_array()) {
                        let ids: Vec<String> = arr
                            .iter()
                            .filter_map(|v| v.get("id").or_else(|| v.get("_id")).and_then(|i| i.as_str()).map(String::from))
                            .collect();
                        self.ppl.retain(|p| ids.contains(&p.id));
                        for v in arr {
                            self.upsert(v);
                        }
                    }
                    self.bg_target = self.channel_bg(&ch.settings);
                    if self.cfg.last_room != ch.id {
                        self.cfg.last_room = ch.id.clone();
                        self.save_local_storage();
                    }
                    self.channel = Some(ch);
                }
            }
            "p" => self.upsert(&m),
            "m" => {
                if let Some(id) = m.get("id").and_then(|i| i.as_str()) {
                    if let Some(p) = self.ppl.iter_mut().find(|p| p.id == id) {
                        p.x = num(&m["x"]);
                        p.y = num(&m["y"]);
                    }
                }
            }
            "bye" => {
                if let Some(id) = m.get("p").and_then(|i| i.as_str()) {
                    self.ppl.retain(|p| p.id != id);
                    self.cursor_pos.remove(id);
                }
            }
            "a" | "dm" => {
                if let Some(c) = self.chat_from(&m) {
                    self.chat.push(c);
                    if self.chat_scroll < 50.0 {
                        self.chat_scroll = 0.0; // chat.ts: stick to the bottom when already near it
                    }
                    if self.chat.len() > 256 {
                        self.chat.remove(0);
                    }
                }
            }
            "c" => {
                self.chat.clear();
                if let Some(a) = m.get("c").and_then(|c| c.as_array()) {
                    for v in a {
                        if let Some(c) = self.chat_from(v) {
                            self.chat.push(c);
                        }
                    }
                }
            }
            "n" => self.handle_notes(m),
            "nq" => {
                self.quota.set(
                    m.get("allowance").and_then(|v| v.as_f64()).unwrap_or(self.quota.allowance),
                    m.get("max").and_then(|v| v.as_f64()).unwrap_or(self.quota.max),
                    m.get("maxHistLen").and_then(|v| v.as_u64()).unwrap_or(3) as usize,
                );
            }
            "ls" => {
                let complete = m.get("c").and_then(|c| c.as_bool()).unwrap_or(false);
                if complete {
                    self.channels.clear();
                }
                if let Some(u) = m.get("u").and_then(|u| u.as_array()) {
                    for v in u {
                        if let Some(ch) = ChannelInfo::from_json(v) {
                            self.channels.retain(|c| c.id != ch.id);
                            if ch.count > 0 {
                                self.channels.push(ch);
                            }
                        }
                    }
                }
                self.channels.sort_by(|a, b| b.count.cmp(&a.count).then(a.id.cmp(&b.id)));
            }
            "notification" => {
                let id = m.get("id").and_then(|i| i.as_str()).map(String::from).unwrap_or_else(|| format!("n{}", rand::random::<u32>()));
                let title = m.get("title").and_then(|i| i.as_str()).unwrap_or("").to_string();
                let text = m.get("text").and_then(|i| i.as_str()).map(String::from).or_else(|| m.get("html").and_then(|h| h.as_str()).map(strip_html)).unwrap_or_default();
                let dur = m.get("duration").and_then(|d| d.as_f64()).unwrap_or(30000.0);
                self.notify(&id, &title, &text, dur);
            }
            _ => {}
        }
    }

    fn handle_notes(&mut self, mut m: Value) {
        let pid = m.get("p").and_then(|p| p.as_str()).unwrap_or("").to_string();
        let Some(part) = self.find(&pid).cloned() else { return };
        if self.muted_notes.contains(&part.uid) || (self.cfg.hide_bots && part.is_bot()) {
            return;
        }
        let base_ms = m.get("t").and_then(Value::as_f64).unwrap_or(0.0)
            - self.net.offset.load(Ordering::Relaxed) as f64 + TIMING_TARGET - now_ms();
        let Some(serde_json::Value::Array(notes)) = m.as_object_mut().and_then(|obj| obj.remove("n")) else { return };
        let _ = self.note_tx.send(NoteBatch { notes, base_ms, arrived: Instant::now(), part_id: pid, color: part.color });
    }

    // ---------- playing ----------
    pub fn visualize(&mut self, idx: usize, color: Color32) {
        let ks = &mut self.key_state[idx];
        let now = Instant::now();
        ks.time_played = Some(now);
        ks.blips.push_back((now, color));
        // Retain a useful visual trail during dense note runs while bounding
        // per-frame drawing. Pop from the front in O(1) once the per-key cap fills.
        while ks.blips.len() > MAX_NOTE_BLIPS_PER_KEY {
            ks.blips.pop_front();
        }
    }

    pub fn press(&mut self, idx: usize, vel: f32) -> bool {
        if self.prevents_playing() || !self.quota.spend(1.0) {
            return false;
        }
        let name = self.keys[idx].name.clone();
        let color = self.me().map(|p| p.color).unwrap_or(Color32::from_rgb(0x77, 0x77, 0x77));
        self.audio.play(&name, vel, 0.0, &self.me_id);
        self.send_own_midi(idx, (vel.clamp(0.0, 1.0) * 100.0) as u8);
        self.visualize(idx, color);
        let _ = self.net.tx.send(Out::StartNote(name, Some(vel as f64)));
        let id = self.me_id.clone();
        self.name_play.insert(id, Instant::now());
        self.held_notes.insert(idx);
        self.sustained_notes.insert(idx);
        true
    }

    pub fn release(&mut self, idx: usize) {
        if !self.held_notes.remove(&idx) {
            return;
        }
        if self.auto_sustain || self.sustain {
            self.sustained_notes.insert(idx);
            return;
        }
        if !self.quota.spend(1.0) {
            return;
        }
        let name = self.keys[idx].name.clone();
        self.audio.stop(&name, 0.0, &self.me_id);
        self.send_own_midi(idx, 0);
        let _ = self.net.tx.send(Out::StopNote(name));
        self.sustained_notes.remove(&idx);
    }

    fn send_own_midi(&self, idx: usize, velocity: u8) {
        if self.cfg.output_own_notes {
            let note = idx as u8 + 21;
            let _ = self.midi_out.send(midi::OutCmd::Note { due: Instant::now(), note, velocity });
        }
    }

    pub fn press_sustain(&mut self) {
        self.sustain = true;
    }

    pub fn release_sustain(&mut self) {
        self.sustain = false;
        if self.auto_sustain {
            return;
        }
        let mut ring: Vec<usize> = self.sustained_notes.iter().copied().filter(|i| !self.held_notes.contains(i)).collect();
        ring.sort_unstable();
        for idx in ring {
            self.sustained_notes.remove(&idx);
            if self.quota.spend(1.0) {
                let name = self.keys[idx].name.clone();
                self.audio.stop(&name, 0.0, &self.me_id);
                self.send_own_midi(idx, 0);
                let _ = self.net.tx.send(Out::StopNote(name));
            }
        }
    }

    fn notify_transpose(&mut self) {
        let t = self.transpose;
        self.notify("transpose", "Transposing", &format!("Transpose level: {t}"), 1500.0);
    }

    pub fn velocity_from_mouse_y(&self) -> f32 {
        0.1 + (self.mouse_pct.1 / 100.0) * 0.6
    }

    // ---------- chat ----------
    pub fn me_uid(&self) -> String {
        self.me().map(|p| p.uid.clone()).unwrap_or_default()
    }

    /// chat.ts `send` + the Enter handler: an empty box ends a DM / cancels a reply, otherwise the raw text is sent.
    pub fn send_chat(&mut self) {
        let text = std::mem::take(&mut self.chat_input);
        if text.is_empty() {
            self.dm_target = None;
            self.reply_to = None;
            return;
        }
        let dming = self.dm_target.clone();
        let mut m = match &dming {
            Some((uid, _)) => json!({"m":"dm","message":text,"_id":uid}),
            None => json!({"m":"a","message":text}),
        };
        if let Some((rid, _, ruid)) = &self.reply_to {
            m["reply_to"] = json!(rid);
            m["_id"] = json!(ruid);
        }
        self.net.send(m);
        self.reply_to = None;
    }

    // ---------- per-frame input ----------
    pub fn handle_input(&mut self, ctx: &egui::Context) {
        // quota tick
        if self.last_quota_tick.elapsed() >= Duration::from_secs(2) {
            self.last_quota_tick = Instant::now();
            self.quota.tick();
        }
        // scheduled visuals
        let now = Instant::now();
        // Bound per-frame queue work: a burst of incoming note packets must not
        // monopolize the UI thread. Remaining visual events are consumed on later
        // frames while audio scheduling continues independently.
        for _ in 0..2048 {
            let Ok((when, idx, color, part_id)) = self.note_vis_rx.try_recv() else { break };
            self.visual_seq = self.visual_seq.wrapping_add(1);
            self.pending_vis.push(Reverse(PendingVisual { when, seq: self.visual_seq, idx, color, part_id }));
        }
        let mut due = Vec::with_capacity(2048);
        while due.len() < 2048 && self.pending_vis.peek().map_or(false, |v| v.0.when <= now) {
            if let Some(Reverse(v)) = self.pending_vis.pop() {
                due.push((v.idx, v.color, v.part_id));
            }
        }
        for (idx, color, pid) in due {
            self.visualize(idx, color);
            self.name_play.insert(pid, now);
        }
        // MIDI
        while let Ok(ev) = self.midi_rx.try_recv() {
            match ev {
                MidiEv::Sustain(on) => {
                    if !self.auto_sustain {
                        if on { self.press_sustain() } else { self.release_sustain() }
                    }
                }
                MidiEv::On(n, v, bend) => {
                    let i = n as i32 - 21 + self.transpose + bend;
                    if i >= 0 && (i as usize) < self.keys.len() && self.press(i as usize, v) {
                        self.midi_held.insert(n, i as usize);
                    }
                }
                MidiEv::Off(n) => {
                    if let Some(i) = self.midi_held.remove(&n) {
                        self.release(i);
                    }
                }
            }
        }
        // computer keyboard
        let typing = ctx.wants_keyboard_input() || self.dialog.is_some();
        let events = ctx.input(|i| i.events.clone());
        for ev in events {
            if let egui::Event::Key { key, pressed, repeat, modifiers, .. } = ev {
                if key == Key::F12 {
                    if pressed && !repeat {
                        self.show_log = !self.show_log;
                    }
                    continue;
                }
                if key == Key::F10 {
                    if pressed && !repeat {
                        self.show_fps_graph = !self.show_fps_graph;
                    }
                    continue;
                }
                if key == Key::F9 {
                    if pressed && !repeat {
                        let entries = self.local_storage.values.iter()
                            .map(|(key, value)| (key.clone(), serde_json::Value::String(value.clone()).to_string()))
                            .collect();
                        self.dialog = Some(Dialog::LocalStorageEditor { entries, error: None });
                    }
                    continue;
                }
                if !pressed {
                    if key == Key::Space {
                        self.release_sustain();
                    }
                    if let Some(i) = self.held_kb.remove(&key) {
                        self.release(i);
                    }
                    continue;
                }
                if repeat || typing {
                    continue;
                }
                // keyboard navigation: Shift+Alt+U rename, T new room, Y play alone
                if modifiers.shift && modifiers.alt {
                    match key {
                        Key::U => {
                            if let Some(pt) = self.me().cloned() {
                                self.dialog = Some(Dialog::Rename { name: pt.name.clone(), color: [pt.color.r(), pt.color.g(), pt.color.b()] });
                            }
                        }
                        Key::T => self.dialog = Some(Dialog::NewRoom { name: String::new(), visible: true }),
                        Key::Y => self.on_button("play_alone"),
                        _ => {}
                    }
                    continue;
                }
                match key {
                    Key::Enter => {
                        self.focus_chat = true;
                        // the freshly focused TextEdit would otherwise see this same Enter as "submit" and blur again
                        ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
                    }
                    Key::Space => self.press_sustain(),
                    Key::Backspace => self.auto_sustain = !self.auto_sustain,
                    Key::Tab => {}
                    Key::ArrowUp if self.transpose <= 100 => {
                        self.transpose += 12;
                        self.notify_transpose();
                    }
                    Key::ArrowDown if self.transpose >= -100 => {
                        self.transpose -= 12;
                        self.notify_transpose();
                    }
                    Key::ArrowRight if self.transpose < 100 => {
                        self.transpose += 1;
                        self.notify_transpose();
                    }
                    Key::ArrowLeft if self.transpose > -100 => {
                        self.transpose -= 1;
                        self.notify_transpose();
                    }
                    Key::Escape => {
                        self.dropdown = false;
                        self.menu = None;
                        self.popup = Popup::None;
                    }
                    k => {
                        if !self.held_kb.contains_key(&k) {
                            if let Some(i) = piano::key_to_index(&self.keys, k, modifiers, self.transpose) {
                                let v = self.velocity_from_mouse_y();
                                if self.press(i, v) {
                                    self.held_kb.insert(k, i);
                                }
                            }
                        }
                    }
                }
            }
        }
        // cursor smoothing
        let dt = ctx.input(|i| i.stable_dt).min(0.1);
        let k = 1.0 - (-dt / 0.04).exp();
        for p in &self.ppl {
            let e = self.cursor_pos.entry(p.id.clone()).or_insert((p.x, p.y));
            e.0 += (p.x - e.0) * k;
            e.1 += (p.y - e.1) * k;
        }
        // notifications expiry
        self.notifs.retain(|n| n.duration < 0.0 || n.born.elapsed().as_secs_f64() * 1000.0 < n.duration);
        // background transition (1s)
        let step = (dt / 1.0).min(1.0) * 3.0;
        let l = |a: Color32, b: Color32| {
            // Move at least 1 level per frame: rounding smaller steps away would
            // stall short of the target and keep requesting 60 FPS repaints.
            let f = |x: u8, y: u8| {
                let d = y as f32 - x as f32;
                if d == 0.0 {
                    return x;
                }
                let m = d * step.min(1.0);
                (x as f32 + if m.abs() < 1.0 { d.signum() } else { m }).round() as u8
            };
            Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
        };
        self.bg_cur = (l(self.bg_cur.0, self.bg_target.0), l(self.bg_cur.1, self.bg_target.1));
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let frame_start = Instant::now();
        if let Some(prev) = self.last_frame_start.replace(frame_start) {
            self.frame_times_ms.push_back(prev.elapsed().as_secs_f32() * 1000.0);
            if self.frame_times_ms.len() > 120 {
                self.frame_times_ms.pop_front();
            }
        }
        self.poll_net();
        self.handle_input(ctx);
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ctx, |ui| {
            self.paint(ctx, ui);
        });
        self.paint_overlays(ctx);
        if self.show_fps_graph {
            self.paint_fps_graph(ctx);
        }
        // A permanent 60 Hz repaint kept the whole custom canvas hot while idle.
        // Keep smooth timing for visible animations and use a slower idle cadence;
        // input and network events still request an immediate frame.
        let now = Instant::now();
        let smooth_animation = self.bg_cur != self.bg_target
            || self.mouse_key.is_some()
            || self.key_state.iter().any(|k| {
                k.time_played.map_or(false, |t| now.duration_since(t) < Duration::from_millis(100))
                    || k.blips.iter().any(|(t, _)| now.duration_since(*t) < Duration::from_secs(1))
                    || k.loaded_at.map_or(false, |t| now.duration_since(t) < Duration::from_secs(1))
            })
            || self.ppl.iter().any(|p| {
                self.cursor_pos.get(&p.id).map_or(false, |q| (q.0 - p.x).abs() + (q.1 - p.y).abs() > 0.25)
            });
        let loading_samples = self.audio.loaded.load(Ordering::Relaxed) < self.audio.total.load(Ordering::Relaxed);
        let frame_ms = if self.show_fps_graph || smooth_animation { 16 } else if loading_samples || !self.pending_vis.is_empty() { 33 } else { 50 };
        ctx.request_repaint_after(Duration::from_millis(frame_ms));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_local_storage();
        let _ = self.net.tx.send(Out::Quit);
    }
}

impl App {
    fn paint_fps_graph(&self, ctx: &egui::Context) {
        let avg_ms = if self.frame_times_ms.is_empty() {
            0.0
        } else {
            self.frame_times_ms.iter().sum::<f32>() / self.frame_times_ms.len() as f32
        };
        let fps = if avg_ms > 0.0 { 1000.0 / avg_ms } else { 0.0 };
        let voices = self.audio.active_voices.load(Ordering::Relaxed);
        let cb_us = self.audio.callback_last_us.load(Ordering::Relaxed);
        let cb_max_us = self.audio.callback_max_us.load(Ordering::Relaxed);
        let cb_overruns = self.audio.callback_overruns.load(Ordering::Relaxed);
        egui::Area::new(egui::Id::new("fps-graph"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-10.0, -72.0))
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(260.0, 106.0), egui::Sense::hover());
                let p = ui.painter();
                p.rect_filled(rect, 4.0, egui::Color32::from_rgba_unmultiplied(12, 16, 20, 230));
                p.rect_stroke(rect, 4.0, egui::Stroke::new(1.0_f32, egui::Color32::from_gray(100)), egui::StrokeKind::Inside);
                p.text(rect.min + egui::vec2(7.0, 5.0), egui::Align2::LEFT_TOP,
                    format!("UI {:.1} FPS  ({:.1} ms)", fps, avg_ms), egui::FontId::proportional(12.0), egui::Color32::WHITE);
                p.text(rect.min + egui::vec2(7.0, 21.0), egui::Align2::LEFT_TOP,
                    format!("Audio {voices}/512 voices  callback {cb_us} us (peak {cb_max_us})  overruns {cb_overruns}"),
                    egui::FontId::proportional(10.0), egui::Color32::from_rgb(190, 220, 205));
                let plot = egui::Rect::from_min_max(rect.min + egui::vec2(7.0, 39.0), rect.max - egui::vec2(7.0, 7.0));
                p.line_segment([egui::pos2(plot.min.x, plot.max.y), plot.max], egui::Stroke::new(1.0_f32, egui::Color32::from_gray(70)));
                if self.frame_times_ms.len() > 1 {
                    let max_ms = self.frame_times_ms.iter().copied().fold(0.0_f32, f32::max).max(16.0);
                    let step = plot.width() / (self.frame_times_ms.len() - 1) as f32;
                    for i in 1..self.frame_times_ms.len() {
                        let point = |ix: usize| {
                            let x = plot.min.x + ix as f32 * step;
                            let y = plot.max.y - (self.frame_times_ms[ix] / max_ms).min(1.0) * plot.height();
                            egui::pos2(x, y)
                        };
                        p.line_segment([point(i - 1), point(i)], egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(100, 220, 170)));
                    }
                }
            });
    }
}

