//! Client themes. A theme styles the piano canvas (`CanvasStyle`) and the bottom-bar UI
//! (room selector, room list, buttons). Colours come from the reference stylesheets:
//! - `Frontend`:     the original look (frontend-main): gradient keys, dark UI.
//! - `NextFrontend`: mppnet-experimental `renderer.ts` (flat keys tinted by the room colour) + its `screen.css` UI.
//! - `GoldenDays`:   mpp16 `screen.css` UI (green-grey bar, translucent buttons); piano canvas as in mpp16 `script.js`
//!                   (gradient keys with rounded borders, i.e. the same canvas as `Frontend`).
use eframe::egui::{Color32, Context, Id};

const fn c(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeId {
    Frontend,
    NextFrontend,
    GoldenDays,
}

impl ThemeId {
    pub const ALL: [ThemeId; 3] = [ThemeId::Frontend, ThemeId::NextFrontend, ThemeId::GoldenDays];

    pub fn key(self) -> &'static str {
        match self {
            ThemeId::Frontend => "frontend",
            ThemeId::NextFrontend => "nextfrontend",
            ThemeId::GoldenDays => "goldendays",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ThemeId::Frontend => "Frontend (default)",
            ThemeId::NextFrontend => "NextFrontend",
            ThemeId::GoldenDays => "GoldenDays",
        }
    }

    pub fn from_key(s: &str) -> ThemeId {
        Self::ALL.into_iter().find(|t| t.key() == s).unwrap_or(ThemeId::Frontend)
    }

    pub fn theme(self) -> Theme {
        match self {
            ThemeId::Frontend | ThemeId::NextFrontend => Theme {
                canvas: if self == ThemeId::NextFrontend { CanvasStyle::Flat } else { CanvasStyle::Gradient },
                bottom_bg: None,
                default_bg: (c(0x22, 0x00, 0x22), c(0x00, 0x00, 0x22)),
                dialog_heading: Color32::WHITE,
                room_fill: c(0x44, 0x44, 0x44),
                room_stroke: c(0xcc, 0xcc, 0xcc),
                room_expand: c(0x77, 0x77, 0x77),
                room_hidden: c(0x88, 0xcc, 0xff),
                btn_fill: c(0x11, 0x11, 0x11),
                btn_hover: c(0x22, 0x22, 0x22),
                btn_stuck: Color32::from_rgba_unmultiplied(204, 187, 170, 90),
                btn_stroke: c(0x44, 0x44, 0x44),
                btn_radius: 2.0,
                // .buttons: grid, column flow, 2 rows, 2px gaps, auto width
                btn_fixed_width: None,
                btn_col_gap: 2.0,
                btn_row_pitch: 26.0,
                dd_fill: c(0x44, 0x44, 0x44),
                dd_border: c(0xcc, 0xcc, 0xcc),
                dd_hover: c(0x66, 0x66, 0x66),
                dd_new: c(0x11, 0x11, 0x11),
                dd_new_hover: c(0x33, 0x33, 0x33),
                // .dialog: frontend-main #222 / #555; mppnet-experimental `background: #111; border: 1px solid #aaa; box-shadow: 0 0 60px #000`
                dialog_fill: if self == ThemeId::NextFrontend { Color32::from_rgba_unmultiplied(0x11, 0x11, 0x11, 217) } else { c(0x22, 0x22, 0x22) },
                dialog_stroke: if self == ThemeId::NextFrontend { Color32::from_white_alpha(40) } else { c(0x55, 0x55, 0x55) },
                dialog_glow: if self == ThemeId::NextFrontend { 60 } else { 8 },
                modern_modals: self == ThemeId::NextFrontend,
                accent: c(0x4a, 0x90, 0xe2),
                submit_text: Color32::BLACK,
                dialog_text: Color32::WHITE,
                dialog_shadow: c(0x44, 0x44, 0x44),
                notif_fill: c(0x22, 0x22, 0x22),
                notif_stroke: c(0x55, 0x55, 0x55),
                notif_text: Color32::WHITE,
                notif_shadow: c(0x44, 0x44, 0x44),
                // #modal .bg: mpp16/frontend-main use #48a at 50%; mppnet-experimental uses rgb(24, 24, 24) at 50%
                modal_bg: if self == ThemeId::NextFrontend { Color32::from_rgba_unmultiplied(24, 24, 24, 128) } else { Color32::from_rgba_unmultiplied(0x44, 0x88, 0xaa, 128) },
                modal_blur: self == ThemeId::NextFrontend,
                room_list_modal: self == ThemeId::NextFrontend,
                notif_accent: c(0xff, 0x55, 0x00),
                dejavu_font: self == ThemeId::NextFrontend,
                pack_edge: c(0x55, 0x55, 0x55),
                pack_browse_edge: c(0xff, 0x88, 0x44),
                pack_on: c(0x2b, 0x56, 0x2b),
                pack_text: Color32::WHITE,
                pack_selected_text: Color32::WHITE,
                conn_text: Color32::WHITE,
                pointer: c(0x22, 0x22, 0x22),
                // .cursor .name { left: 18px; top: 12px; background: <player colour> } + .curtag pill
                cursor_label_bg: None,
                cursor_label_off: (18.0, 12.0),
                cursor_label_h: 15.0,
                cursor_w: 18.0,
                cursor_tags: true,
                // #names { width: calc(100% - 110px) }
                names_frac: 1.0,
                names_minus: 110.0,
            },
            ThemeId::GoldenDays => Theme {
                canvas: CanvasStyle::Gradient,
                // `#bottom { background: #9a9 }` only shows until script.js runs: setColor() then sets
                // `bottom.style.background = color2` (colour2 defaults to colour1 - 0x40) and the body gradient, and
                // setColorToDefault() is setColor("#000000", "#000000")
                bottom_bg: None,
                default_bg: (c(0, 0, 0), c(0, 0, 0)),
                // `a { color: #f46 }`, the red of screen.css
                dialog_heading: c(0xff, 0x44, 0x66),
                room_fill: c(0x88, 0x99, 0x88),
                room_stroke: c(0xaa, 0xbb, 0xaa),
                room_expand: c(0xaa, 0xbb, 0xaa),
                room_hidden: c(0x0d, 0x37, 0x61),
                btn_fill: Color32::from_rgba_unmultiplied(170, 187, 170, 89),
                btn_hover: Color32::from_rgba_unmultiplied(187, 204, 170, 89),
                btn_stuck: Color32::from_rgba_unmultiplied(204, 187, 170, 89),
                btn_stroke: c(0x88, 0x99, 0x88),
                btn_radius: 3.0,
                // .ugly-button { width: 100px } + 10px padding + 2px border = 112; buttons sit 120px apart,
                // rows at top 4px / 32px
                btn_fixed_width: Some(112.0),
                btn_col_gap: 8.0,
                btn_row_pitch: 28.0,
                dd_fill: c(0x88, 0x99, 0x88),
                dd_border: c(0xaa, 0xbb, 0xaa),
                dd_hover: c(0xaa, 0xbb, 0xaa),
                dd_new: c(0x99, 0xaa, 0x99),
                dd_new_hover: c(0xcc, 0xdd, 0xcc),
                // .dialog { background: #cdc; border: 1px solid #9a9 }; .notification-body { background: #fea; color: #444 }
                // dialogs inherit `color: white; text-shadow: #444 1px 1px` from body; notifications set `color: #444; text-shadow: #ccc 1px 1px`
                dialog_fill: c(0xcc, 0xdd, 0xcc),
                dialog_stroke: c(0x99, 0xaa, 0x99),
                dialog_glow: 8,
                modern_modals: false,
                accent: c(0x4a, 0x90, 0xe2),
                submit_text: Color32::WHITE,
                dialog_text: Color32::WHITE,
                dialog_shadow: c(0x44, 0x44, 0x44),
                notif_shadow: c(0xcc, 0xcc, 0xcc),
                // #modal .bg { background: #48a; opacity: .5 }
                modal_bg: Color32::from_rgba_unmultiplied(0x44, 0x88, 0xaa, 128),
                modal_blur: false,
                room_list_modal: false,
                notif_fill: c(0xff, 0xee, 0xaa),
                notif_stroke: c(0xff, 0xee, 0xaa),
                notif_text: c(0x44, 0x44, 0x44),
                notif_accent: c(0xff, 0x88, 0x44),
                dejavu_font: false,
                // .notification .pack { border: 1px solid #f84 } .enabled { background: #dfd } :after { color: #4a4 }
                pack_edge: c(0xff, 0x88, 0x44),
                pack_browse_edge: c(0xaa, 0x44, 0x44),
                pack_on: c(0xdd, 0xff, 0xdd),
                pack_text: c(0x44, 0x44, 0x44),
                pack_selected_text: c(0x44, 0xaa, 0x44),
                conn_text: c(0x44, 0x44, 0x44),
                pointer: c(0xff, 0xee, 0xaa),
                // .cursor { width: 16px } .cursor .name { left: 16px; top: 8px; background: #000 }, no tags in 2016
                cursor_label_bg: Some(Color32::BLACK),
                cursor_label_off: (16.0, 8.0),
                cursor_label_h: 14.0,
                cursor_w: 16.0,
                cursor_tags: false,
                // #names { width: 80% }
                names_frac: 0.8,
                names_minus: 0.0,
            },
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CanvasStyle {
    /// frontend-main / mpp16: prerendered gradient keys with a rounded border
    Gradient,
    /// mppnet-experimental: flat keys, white keys tinted from the room colour, black keys #222
    Flat,
}

#[derive(Clone, Copy)]
pub struct Theme {
    pub canvas: CanvasStyle,
    /// `None`: follow the room's second background colour (`var(--color2)`)
    pub bottom_bg: Option<Color32>,
    /// background (centre, edge) when the room has no colour, and before connecting
    pub default_bg: (Color32, Color32),
    /// underlined section titles in dialogs ("Chat", "Piano", "Misc")
    pub dialog_heading: Color32,
    pub room_fill: Color32,
    pub room_stroke: Color32,
    pub room_expand: Color32,
    /// colour of a room that is not visible in the list
    pub room_hidden: Color32,
    pub btn_fill: Color32,
    pub btn_hover: Color32,
    pub btn_stuck: Color32,
    pub btn_stroke: Color32,
    pub btn_radius: f32,
    /// `Some(w)`: every button is `w` wide, otherwise a column is as wide as its widest label
    pub btn_fixed_width: Option<f32>,
    pub btn_col_gap: f32,
    pub btn_row_pitch: f32,
    pub dd_fill: Color32,
    pub dd_border: Color32,
    pub dd_hover: Color32,
    pub dd_new: Color32,
    pub dd_new_hover: Color32,
    /// `.dialog` (modal) and `.notification-body`
    pub dialog_fill: Color32,
    pub dialog_stroke: Color32,
    pub dialog_text: Color32,
    /// CSS `text-shadow` inherited by every label (1px 1px)
    pub dialog_shadow: Color32,
    /// `box-shadow` blur radius of `.dialog`
    pub dialog_glow: u8,
    /// rounded, translucent dialogs with a title bar and flat controls (NextFrontend)
    pub modern_modals: bool,
    /// highlight colour of modern dialogs (tab underline, check marks, selections); set from the config at runtime
    pub accent: Color32,
    /// text colour of the yellow submit button
    pub submit_text: Color32,
    pub notif_fill: Color32,
    pub notif_stroke: Color32,
    pub notif_text: Color32,
    pub notif_shadow: Color32,
    /// `#modal .bg` (unmultiplied RGBA)
    pub modal_bg: Color32,
    /// blur the scene behind a modal dialog
    pub modal_blur: bool,
    /// rooms open in a modal list (with sort + "cheez" highlight) instead of the drop-down
    pub room_list_modal: bool,
    /// title underline and close "x" of a notification
    pub notif_accent: Color32,
    /// bundled DejaVu Sans instead of Verdana/system fonts
    pub dejavu_font: bool,
    /// sound selector rows (`.notification .pack`) and the MIDI port rows (`.connection`)
    pub pack_edge: Color32,
    pub pack_browse_edge: Color32,
    pub pack_on: Color32,
    pub pack_text: Color32,
    pub pack_selected_text: Color32,
    pub conn_text: Color32,
    /// the little triangle under a notification
    pub pointer: Color32,
    /// other players' cursors: label background (`None`: the player's colour), label offset from the cursor, cursor width
    pub cursor_label_bg: Option<Color32>,
    pub cursor_label_off: (f32, f32),
    pub cursor_label_h: f32,
    pub cursor_w: f32,
    /// draw server tags and badges (BOT, MOD, VANISH, AFK...) in the cursor labels and the names row
    pub cursor_tags: bool,
    /// `#names` box: right edge = `names_frac * width - names_minus`
    pub names_frac: f32,
    pub names_minus: f32,
}

impl Theme {
    /// Overlays are drawn far from `App::paint`, so the active theme is published on the context once per frame.
    pub fn publish(&self, ctx: &Context) {
        ctx.data_mut(|d| d.insert_temp(Id::new("active_theme"), *self));
    }

    pub fn current(ctx: &Context) -> Theme {
        ctx.data(|d| d.get_temp::<Theme>(Id::new("active_theme"))).unwrap_or_else(|| ThemeId::Frontend.theme())
    }
}
