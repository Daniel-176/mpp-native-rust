use midir::{MidiInput, MidiInputConnection, MidiOutput, MidiOutputConnection};
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

pub enum MidiEv {
    /// note, velocity, pitch-bend offset in semitones (midi.ts `pitchBends[channel]`)
    On(u8, f32, i32),
    Off(u8),
    /// sustain pedal (CC 64)
    Sustain(bool),
}

pub fn list_inputs() -> Vec<String> {
    MidiInput::new("mpp-native")
        .map(|m| m.ports().iter().filter_map(|p| m.port_name(p).ok()).collect())
        .unwrap_or_default()
}

pub fn connect(name: &str, tx: Sender<MidiEv>, ctx: eframe::egui::Context) -> Option<MidiInputConnection<()>> {
    let m = MidiInput::new("mpp-native").ok()?;
    let port = m.ports().into_iter().find(|p| m.port_name(p).map(|n| n == name).unwrap_or(false))?;
    let mut bends = [0i32; 16];
    m.connect(
        &port,
        "mpp-native-in",
        move |_, data, _| {
            if data.len() >= 3 {
                let (cmd, note, vel) = (data[0] >> 4, data[1], data[2]);
                let ch = (data[0] & 0x0f) as usize;
                let ev = if cmd == 8 || (cmd == 9 && vel == 0) {
                    Some(MidiEv::Off(note))
                } else if cmd == 9 {
                    Some(MidiEv::On(note, vel as f32 / 127.0, bends[ch]))
                } else if cmd == 11 && note == 64 {
                    Some(MidiEv::Sustain(vel > 20))
                } else if cmd == 14 {
                    let v = note as i32 + ((vel as i32) << 7) - 0x2000;
                    bends[ch] = (v as f32 / 1000.0).round() as i32;
                    None
                } else {
                    None
                };
                if let Some(e) = ev {
                    let _ = tx.send(e);
                    ctx.request_repaint();
                }
            }
        },
        (),
    )
    .ok()
}

// ---------- output (midi.ts `midiOutTest`) ----------

pub enum OutCmd {
    /// Switch to the named port, or close the current one.
    Select(Option<String>),
    /// Send a note on (velocity > 0) or off (velocity 0) at `due`.
    Note { due: Instant, note: u8, velocity: u8 },
}

pub fn list_outputs() -> Vec<String> {
    MidiOutput::new("mpp-native")
        .map(|m| m.ports().iter().filter_map(|p| m.port_name(p).ok()).collect())
        .unwrap_or_default()
}

fn open_output(name: &str) -> Option<MidiOutputConnection> {
    let m = MidiOutput::new("mpp-native").ok()?;
    let port = m.ports().into_iter().find(|p| m.port_name(p).map(|n| n == name).unwrap_or(false))?;
    m.connect(&port, "mpp-native-out").ok()
}

fn all_notes_off(conn: &mut MidiOutputConnection) {
    for note in 0..128u8 {
        let _ = conn.send(&[0x90, note, 0]);
    }
}

/// One thread owns the port and holds back notes until they are due.
pub fn spawn_output() -> Sender<OutCmd> {
    let (tx, rx) = channel::<OutCmd>();
    std::thread::spawn(move || {
        let mut conn: Option<MidiOutputConnection> = None;
        // (due, arrival order, note, velocity), earliest first
        let mut queue: BinaryHeap<Reverse<(Instant, u64, u8, u8)>> = BinaryHeap::new();
        let mut seq = 0u64;
        loop {
            let wait = queue
                .peek()
                .map_or(Duration::from_secs(3600), |Reverse(e)| e.0.saturating_duration_since(Instant::now()));
            match rx.recv_timeout(wait) {
                Ok(OutCmd::Select(name)) => {
                    if let Some(c) = conn.as_mut() {
                        all_notes_off(c);
                    }
                    queue.clear();
                    conn = name.and_then(|n| open_output(&n));
                }
                Ok(OutCmd::Note { due, note, velocity }) => {
                    if conn.is_some() {
                        seq += 1;
                        queue.push(Reverse((due, seq, note, velocity)));
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            while queue.peek().map_or(false, |Reverse(e)| e.0 <= Instant::now()) {
                if let (Some(Reverse((_, _, note, velocity))), Some(c)) = (queue.pop(), conn.as_mut()) {
                    let _ = c.send(&[0x90, note, velocity]);
                }
            }
        }
        if let Some(c) = conn.as_mut() {
            all_notes_off(c);
        }
    });
    tx
}
