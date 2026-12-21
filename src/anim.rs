//! Small UI animation helpers. Some mirror the web frontends' CSS transitions (buttons and rows ease their colour over
//! 0.15 to 0.25s, the yellow submit button fades to #ff8 on hover); the rest are additions: dialogs and popups ease in,
//! the settings tab underline slides, check marks draw themselves.
use eframe::egui::{Color32, Context, Id};

pub fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Eased 0..1 progress of an "open" animation for something that is drawn every frame while it exists. It starts again
/// when the thing hasn't been drawn for a moment (a closed dialog reopened).
pub fn open_progress(ctx: &Context, key: &str, secs: f32) -> f32 {
    let now = ctx.input(|i| i.time);
    let id = Id::new(("open_anim", key));
    let (start, last): (f64, f64) = ctx.data(|d| d.get_temp(id)).unwrap_or((now, now));
    let start = if now - last > 0.25 { now } else { start };
    ctx.data_mut(|d| d.insert_temp(id, (start, now)));
    let p = (((now - start) as f32) / secs).clamp(0.0, 1.0);
    if p < 1.0 {
        ctx.request_repaint();
    }
    ease_out(p)
}

/// Eased 0..1 value that follows `on` over `secs` (a CSS `transition`).
pub fn toggle(ctx: &Context, id: Id, on: bool, secs: f32) -> f32 {
    ease_out(ctx.animate_bool_with_time(id, on, secs))
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    a.lerp_to_gamma(b, t.clamp(0.0, 1.0))
}
