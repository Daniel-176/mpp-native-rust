use eframe::egui::Color32;
use serde_json::Value;
use std::time::Instant;

pub const DEFAULT_VELOCITY: f32 = 0.5;
pub const TIMING_TARGET: f64 = 1000.0;

pub fn parse_color(s: &str) -> Color32 {
    let h = s.trim().trim_start_matches('#');
    let p = |a: &str| u8::from_str_radix(a, 16).unwrap_or(0);
    match h.len() {
        3 => {
            let d = |i: usize| p(&h[i..i + 1]) * 17;
            Color32::from_rgb(d(0), d(1), d(2))
        }
        6 => Color32::from_rgb(p(&h[0..2]), p(&h[2..4]), p(&h[4..6])),
        _ => Color32::from_rgb(0x77, 0x77, 0x77),
    }
}

pub fn color_hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

pub fn num(v: &Value) -> f32 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(0.0) as f32,
        Value::String(s) => s.parse().unwrap_or(0.0),
        _ => 0.0,
    }
}

#[derive(Clone, Debug)]
pub struct Participant {
    /// per-connection participant id (`id`)
    pub id: String,
    /// persistent user id (`_id`): what mutes, DMs and kickbans refer to
    pub uid: String,
    pub name: String,
    pub color: Color32,
    pub x: f32,
    pub y: f32,
    pub tag: Option<(String, Color32)>,
    pub afk: bool,
    pub vanished: bool,
}

impl Participant {
    pub fn from_json(v: &Value) -> Option<Participant> {
        let id = v.get("id").or_else(|| v.get("_id"))?.as_str()?.to_string();
        let uid = v.get("_id").and_then(|i| i.as_str()).unwrap_or(&id).to_string();
        let mut p = Participant {
            id,
            uid,
            name: String::new(),
            color: Color32::from_rgb(0x77, 0x77, 0x77),
            x: 200.0,
            y: 100.0,
            tag: None,
            afk: false,
            vanished: false,
        };
        p.update(v);
        Some(p)
    }
    /// Mirrors Client.participantUpdate: absent tag/vanished are cleared.
    pub fn update(&mut self, v: &Value) {
        if let Some(u) = v.get("_id").and_then(|i| i.as_str()) {
            self.uid = u.to_string();
        }
        if let Some(n) = v.get("name").and_then(|n| n.as_str()) {
            self.name = n.to_string();
        }
        if let Some(c) = v.get("color").and_then(|n| n.as_str()) {
            self.color = parse_color(c);
        }
        if let Some(x) = v.get("x") {
            self.x = num(x);
        }
        if let Some(y) = v.get("y") {
            self.y = num(y);
        }
        self.afk = v.get("afk").and_then(|a| a.as_bool()).unwrap_or(false);
        self.vanished = v.get("vanished").and_then(|a| a.as_bool()).unwrap_or(false);
        // connection.ts tagColor(): object tags carry their own colour, plain string tags use a fixed palette
        self.tag = v.get("tag").and_then(|t| {
            if let Some(s) = t.as_str() {
                let c = match s {
                    "BOT" => "#55f",
                    "OWNER" => "#a00",
                    "ADMIN" => "#f55",
                    "MOD" => "#0a0",
                    "MEDIA" => "#f5f",
                    _ => "#777",
                };
                return Some((s.to_string(), parse_color(c)));
            }
            Some((t.get("text")?.as_str()?.to_string(), parse_color(t.get("color")?.as_str()?)))
        });
    }
    pub fn is_bot(&self) -> bool {
        self.tag.as_ref().map(|t| t.0 == "BOT").unwrap_or(false)
    }
}

#[derive(Clone)]
pub struct ChannelInfo {
    pub id: String,
    pub count: i64,
    pub settings: Value,
    pub crown: Option<Value>,
}

impl ChannelInfo {
    pub fn from_json(v: &Value) -> Option<Self> {
        Some(ChannelInfo {
            id: v.get("_id").or_else(|| v.get("id"))?.as_str()?.to_string(),
            count: v.get("count").and_then(|c| c.as_i64()).unwrap_or(0),
            settings: v.get("settings").cloned().unwrap_or(Value::Null),
            crown: v.get("crown").cloned(),
        })
    }
    pub fn flag(&self, k: &str) -> bool {
        self.settings.get(k).and_then(|b| b.as_bool()).unwrap_or(false)
    }
    pub fn chat_enabled(&self) -> bool {
        self.settings.get("chat").and_then(|b| b.as_bool()).unwrap_or(true)
    }
    pub fn limit(&self) -> i64 {
        match self.settings.get("limit") {
            Some(Value::Number(n)) => n.as_i64().unwrap_or(20),
            Some(Value::String(s)) => s.parse().unwrap_or(20),
            _ => 20,
        }
    }
}

#[derive(Clone)]
pub struct ChatMsg {
    pub id: String,
    pub t: f64,
    pub text: String,
    pub sender: Participant,
    pub recipient: Option<Participant>,
    pub reply_to: Option<String>,
    pub born: Instant,
}

pub struct NoteQuota {
    pub allowance: f64,
    pub max: f64,
    pub hist_len: usize,
    pub points: f64,
    pub history: Vec<f64>,
}

impl NoteQuota {
    pub fn new() -> Self {
        let mut q = NoteQuota { allowance: 8000.0, max: 24000.0, hist_len: 3, points: 0.0, history: vec![] };
        q.reset();
        q
    }
    pub fn set(&mut self, allowance: f64, max: f64, hist: usize) {
        if allowance != self.allowance || max != self.max || hist != self.hist_len {
            self.allowance = allowance;
            self.max = max;
            self.hist_len = hist.max(1);
            self.reset();
        }
    }
    pub fn reset(&mut self) {
        self.points = self.max;
        self.history = vec![self.points; self.hist_len];
    }
    pub fn tick(&mut self) {
        self.history.insert(0, self.points);
        self.history.truncate(self.hist_len);
        if self.points < self.max {
            self.points = (self.points + self.allowance).min(self.max);
        }
    }
    pub fn spend(&mut self, mut needed: f64) -> bool {
        let sum: f64 = self.history.iter().sum();
        if sum <= 0.0 {
            needed *= self.allowance;
        }
        if self.points < needed {
            false
        } else {
            self.points -= needed;
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quota_blocks_when_empty() {
        let mut q = NoteQuota::new();
        q.set(200.0, 600.0, 3);
        let mut n = 0;
        while q.spend(1.0) { n += 1; if n > 10000 { break; } }
        assert_eq!(n, 600);
    }
    #[test]
    fn colors() {
        assert_eq!(color_hex(parse_color("#abc")), "#aabbcc");
    }
}
