use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    pub ws_url: String,
    pub origin: String,
    pub token: Option<String>,
    pub remember_token: bool,
    pub sounds_dir: String,
    pub sound_pack: String,
    pub sf2_dir: String,
    pub sf2_file: Option<String>,
    pub sf2_bank: i32,
    pub sf2_patch: i32,
    pub volume: f32,
    pub language: String,
    pub last_room: String,
    pub show_timestamps: bool,
    pub show_ids: bool,
    pub no_chat_colors: bool,
    pub hide_chat: bool,
    pub show_piano_notes: bool,
    pub highlight_scale_notes: String,
    pub hide_piano: bool,
    pub hide_cursors: bool,
    pub hide_bots: bool,
    pub force_dark_bg: bool,
    /// ThemeId::key(); native-only, kept in config.json
    pub theme: String,
    /// highlight colour of NextFrontend dialogs (#rrggbb)
    pub accent: String,
    /// render chat markdown (bold, italic, code, spoilers...)
    pub markdown: bool,
    /// NextFrontend room list: popularity | name | capacity
    pub room_sort: String,
    pub midi_input: Option<String>,
    pub midi_output: Option<String>,
    pub piano_mutes: Vec<String>,
    pub chat_mutes: Vec<String>,
    pub cursor_hides: Vec<String>,
    pub output_own_notes: bool,
    pub virtual_piano_layout: bool,
    pub smooth_cursor: bool,
    pub show_chat_tooltips: bool,
    pub no_prevent_default: bool,
    pub cancel_dms: bool,
    pub has_seen_dm_warning: bool,
    pub snowflakes: bool,
    pub disable_midi_drum_channel: bool,
    pub knows_how_to_dm: bool,
    pub knows_you_can_use_keyboard: bool,
    pub has_been_here_before: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            ws_url: "wss://backend.multiplayerpiano.net/".into(),
            origin: "https://multiplayerpiano.net".into(),
            token: None,
            remember_token: true,
            sounds_dir: "sounds".into(),
            sound_pack: "mppclassic".into(),
            sf2_dir: "sf2".into(),
            sf2_file: None,
            sf2_bank: 0,
            sf2_patch: 0,
            volume: 0.6,
            language: "en".into(),
            last_room: "lobby".into(),
            show_timestamps: false,
            show_ids: false,
            no_chat_colors: false,
            hide_chat: false,
            show_piano_notes: false,
            highlight_scale_notes: String::new(),
            hide_piano: false,
            hide_cursors: false,
            hide_bots: false,
            force_dark_bg: false,
            theme: "frontend".into(),
            accent: "#4a90e2".into(),
            markdown: true,
            room_sort: "popularity".into(),
            midi_input: None,
            midi_output: None,
            piano_mutes: vec![],
            chat_mutes: vec![],
            cursor_hides: vec![],
            output_own_notes: true,
            virtual_piano_layout: false,
            smooth_cursor: false,
            show_chat_tooltips: false,
            no_prevent_default: false,
            cancel_dms: false,
            has_seen_dm_warning: false,
            snowflakes: false,
            disable_midi_drum_channel: true,
            knows_how_to_dm: false,
            knows_you_can_use_keyboard: false,
            has_been_here_before: false,
        }
    }
}

fn config_dir() -> PathBuf {
    let mut p = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    p.push("mpp-native");
    let _ = std::fs::create_dir_all(&p);
    p
}

pub fn local_storage_path() -> PathBuf {
    config_dir().join("localStorage.json")
}

pub fn path() -> PathBuf {
    config_dir().join("config.json")
}

#[derive(Clone, Default)]
pub struct LocalStorage {
    pub values: BTreeMap<String, String>,
    pub present: bool,
    pub malformed: bool,
}

impl LocalStorage {
    pub fn load() -> Self {
        let text = std::fs::read_to_string(local_storage_path()).ok();
        let present = text.is_some();
        let parsed = text
            .as_deref()
            .map(serde_json::from_str::<BTreeMap<String, serde_json::Value>>);
        let malformed = parsed.as_ref().map_or(false, Result::is_err);
        let values = parsed
            .and_then(Result::ok)
            .map(|m| {
                m.into_iter().filter_map(|(k, v)| {
                    let value = match v {
                        serde_json::Value::String(s) => s,
                        serde_json::Value::Null => return None,
                        other => other.to_string(),
                    };
                    Some((k, value))
                }).collect()
            })
            .unwrap_or_default();
        Self { values, present, malformed }
    }

    pub fn apply(&self, cfg: &mut Config, reset_missing: bool) {
        let get = |key: &str| self.values.get(key).map(String::as_str);
        if let Some(v) = get("token") { cfg.token = Some(v.to_owned()); }
        else if reset_missing { cfg.token = None; }
        if let Some(v) = get("soundSelection") { cfg.sound_pack = v.to_owned(); }
        else if reset_missing { cfg.sound_pack = "mppclassic".into(); }
        if let Some(v) = get("channelBeforeLogin") { cfg.last_room = v.to_owned(); }
        else if reset_missing { cfg.last_room = "lobby".into(); }
        if let Some(v) = get("volume").and_then(|v| v.parse().ok()) { cfg.volume = v; }
        else if reset_missing { cfg.volume = 0.6; }

        macro_rules! bool_pref {
            ($field:ident, $key:literal, $default:expr) => {
                if let Some(v) = get($key) { cfg.$field = v == "true"; }
                else if reset_missing { cfg.$field = $default; }
            };
        }
        bool_pref!(show_ids, "showIdsInChat", false);
        bool_pref!(show_timestamps, "showTimestampsInChat", false);
        bool_pref!(no_chat_colors, "noChatColors", false);
        bool_pref!(force_dark_bg, "noBackgroundColor", false);
        bool_pref!(output_own_notes, "outputOwnNotes", true);
        bool_pref!(virtual_piano_layout, "virtualPianoLayout", false);
        bool_pref!(smooth_cursor, "smoothCursor", false);
        bool_pref!(show_chat_tooltips, "showChatTooltips", false);
        bool_pref!(show_piano_notes, "showPianoNotes", false);
        bool_pref!(hide_cursors, "hideAllCursors", false);
        bool_pref!(hide_piano, "hidePiano", false);
        bool_pref!(hide_chat, "hideChat", false);
        bool_pref!(no_prevent_default, "noPreventDefault", false);
        bool_pref!(hide_bots, "hideBotUsers", false);
        bool_pref!(cancel_dms, "cancelDMs", false);
        bool_pref!(has_seen_dm_warning, "hasSeenDMWarning", false);
        bool_pref!(snowflakes, "snowflakes", false);
        bool_pref!(disable_midi_drum_channel, "disableMIDIDrumChannel", true);
        bool_pref!(knows_how_to_dm, "knowsHowToDm", false);
        bool_pref!(knows_you_can_use_keyboard, "knowsYouCanUseKeyboard", false);
        bool_pref!(has_been_here_before, "gHasBeenHereBefore", false);

        macro_rules! list_pref {
            ($field:ident, $key:literal) => {
                if let Some(v) = get($key) {
                    cfg.$field = v.split(',').filter(|x| !x.is_empty()).map(str::to_owned).collect();
                } else if reset_missing { cfg.$field.clear(); }
            };
        }
        list_pref!(piano_mutes, "pianoMutes");
        list_pref!(chat_mutes, "chatMutes");
        list_pref!(cursor_hides, "cursorHides");
        if let Some(v) = get("highlightScaleNotes") { cfg.highlight_scale_notes = v.to_owned(); }
        else if reset_missing { cfg.highlight_scale_notes.clear(); }
    }

    pub fn save(&self) {
        if self.malformed {
            return;
        }
        if let Ok(json) = serde_json::to_string_pretty(&self.values) {
            let _ = std::fs::write(local_storage_path(), json);
        }
    }
}

impl Config {
    pub fn load() -> Self {
        let mut c: Config = std::fs::read_to_string(path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let args: Vec<String> = std::env::args().collect();
        for w in args.windows(2) {
            match w[0].as_str() {
                "--url" => c.ws_url = w[1].clone(),
                "--origin" => c.origin = w[1].clone(),
                _ => {}
            }
        }
        c
    }

    pub fn save(&self) {
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path(), s);
        }
    }
}
