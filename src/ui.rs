use crate::app::*;
use crate::model::*;
use crate::net::Out;
use crate::piano;
use crate::theme::{CanvasStyle, Theme, ThemeId};
use crate::twemoji;
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, Context, FontId, Id, Painter, Rect, Sense, Stroke, StrokeKind, Ui,
};
use serde_json::json;
use std::collections::HashMap;
use std::time::Duration;

const WHITE: Color32 = Color32::WHITE;

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

pub(crate) fn chat_urls(text: &str) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    let mut offset = 0;
    for token in text.split_whitespace() {
        let leading = token.len() - token.trim_start_matches(|c: char| matches!(c, '(' | '[' | '{' | '<' | '"' | '\'')).len();
        let candidate = &token[leading..];
        let end = candidate.trim_end_matches(|c: char| matches!(c, ')' | ']' | '}' | '>' | '.' | ',' | '!' | '?' | '"' | '\''));
        let is_url = end.starts_with("https://") || end.starts_with("http://") || end.starts_with("www.");
        if is_url && !end.is_empty() {
            let start = offset + leading;
            let finish = start + end.len();
            let raw = if end.starts_with("www.") { format!("https://{end}") } else { end.to_owned() };
            out.push((start, finish, normalize_imgur_url(&raw)));
        }
        offset += token.len() + 1;
    }
    out
}

fn normalize_imgur_url(url: &str) -> String {
    let trimmed = url.trim_end_matches('/');
    if let Some(id) = trimmed.strip_prefix("https://imgur.com/a/").or_else(|| trimmed.strip_prefix("http://imgur.com/a/")) {
        let id = id.split(['?', '#', '/']).next().unwrap_or("");
        if !id.is_empty() {
            return format!("https://i.imgur.com/{id}.png");
        }
    }
    url.to_owned()
}

pub fn shadow_text(p: &Painter, pos: egui::Pos2, anchor: Align2, text: &str, size: f32, color: Color32) -> Rect {
    // CSS `text-shadow: #444 1px 1px` (inherited from body) also applies to emoji; a dark, offset copy of the image approximates it
    if twemoji::has_emoji(text) {
        let dark = rgba(0x44, 0x44, 0x44, color.a());
        twemoji::text_tinted(p, pos + vec2(1.0, 1.0), anchor, text, FontId::proportional(size), dark, dark);
        return twemoji::text(p, pos, anchor, text, FontId::proportional(size), color);
    }
    p.text(pos + vec2(1.0, 1.0), anchor, text, FontId::proportional(size), rgba(0x44, 0x44, 0x44, color.a()));
    p.text(pos, anchor, text, FontId::proportional(size), color)
}

pub fn text_w(p: &Painter, text: &str, size: f32) -> f32 {
    twemoji::width(p, text, &FontId::proportional(size))
}

fn radial(p: &Painter, rect: Rect, c1: Color32, c2: Color32) {
    // CSS "ellipse at center" with farthest-corner sizing
    let c = rect.center();
    let (rx, ry) = (rect.width() / 2.0 * 1.4143, rect.height() / 2.0 * 1.4143);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(c, c1);
    let n = 64;
    for i in 0..=n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        mesh.colored_vertex(pos2(c.x + a.cos() * rx, c.y + a.sin() * ry), c2);
    }
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 2 + i);
    }
    p.add(egui::Shape::mesh(mesh));
}

fn vgrad(p: &Painter, rect: Rect, stops: &[(f32, Color32)]) {
    let mut mesh = egui::Mesh::default();
    for (t, c) in stops {
        let y = rect.min.y + rect.height() * t;
        mesh.colored_vertex(pos2(rect.min.x, y), *c);
        mesh.colored_vertex(pos2(rect.max.x, y), *c);
    }
    for i in 0..(stops.len() as u32 - 1) {
        let b = i * 2;
        mesh.add_triangle(b, b + 1, b + 2);
        mesh.add_triangle(b + 1, b + 3, b + 2);
    }
    p.add(egui::Shape::mesh(mesh));
}

fn ugly_button(ui: &Ui, p: &Painter, th: &Theme, rect: Rect, id: &str, label: &str, stuck: bool) -> bool {
    let resp = ui.interact(rect, Id::new(("btn", id)), Sense::click());
    // `.ugly-button { transition: all 0.25s }`: the fill eases between normal and hover, and presses dip
    let ht = crate::anim::toggle(ui.ctx(), Id::new(("btn_hover", id)), resp.hovered(), 0.25);
    let down = resp.is_pointer_button_down_on();
    let mut bg = if stuck { th.btn_stuck } else { crate::anim::mix(th.btn_fill, th.btn_hover, ht) };
    if down {
        bg = crate::anim::mix(bg, Color32::BLACK, 0.18);
    }
    p.rect_filled(rect, th.btn_radius, bg);
    p.rect_stroke(rect, th.btn_radius, Stroke::new(1.0_f32, th.btn_stroke), StrokeKind::Inside);
    shadow_text(p, pos2(rect.min.x + 6.0, rect.center().y + if down { 1.0 } else { 0.0 }), Align2::LEFT_CENTER, label, 12.0, WHITE);
    resp.clicked()
}

/// Append `t` to the job; with `rich`, emoji that have a Twemoji image become a run of transparent spaces
/// (recorded in `emoji` by section index) that is as wide as the image.
fn append_rich(job: &mut LayoutJob, emoji: &mut HashMap<u32, String>, first: &mut f32, t: &str, font: &FontId, col: Color32, bg: Color32, sw: f32, rich: bool) {
    let fmt = TextFormat { font_id: font.clone(), color: col, background: bg, ..Default::default() };
    let put = |job: &mut LayoutJob, s: &str, f: TextFormat, first: &mut f32| {
        job.append(s, *first, f);
        *first = 0.0;
    };
    if !rich || !twemoji::has_emoji(t) {
        put(job, t, fmt, first);
        return;
    }
    for seg in twemoji::segments(t) {
        match seg {
            twemoji::Seg::Emoji(e) if twemoji::available(e) => {
                let n = (twemoji::side(font.size) / sw.max(1.0)).ceil().max(1.0) as usize;
                let idx = job.sections.len() as u32;
                put(job, &" ".repeat(n), TextFormat { font_id: font.clone(), color: Color32::TRANSPARENT, ..Default::default() }, first);
                emoji.insert(idx, e.to_string());
            }
            twemoji::Seg::Emoji(s) | twemoji::Seg::Text(s) => put(job, s, fmt.clone(), first),
        }
    }
}

impl App {
    /// chat.ts `receive()`: [reply ➦][timestamp][To/From/DM][id] name [➥ replied-to] message. Returns the layout job plus
    /// `section index -> emoji` for the runs of invisible spaces that `twemoji::overlay` replaces with images.
    /// `sw` = width of a space at 13pt.
    fn chat_job(&self, m: &ChatMsg, wrap: f32, lead: f32, alpha: f32, sw: f32, reveal: bool) -> (LayoutJob, HashMap<u32, String>) {
        let mut job = LayoutJob::default();
        job.wrap.max_width = wrap;
        let f = FontId::proportional(13.0);
        let fb = bold(13.0);
        let mono = FontId::monospace(13.0);
        let none = Color32::TRANSPARENT;
        let me = self.me_uid();
        let tint = |c: Color32| (if self.cfg.no_chat_colors { WHITE } else { c }).gamma_multiply(alpha);
        let white = WHITE.gamma_multiply(alpha);
        let dm_col = Color32::from_rgb(0xff, 0x55, 0xff).gamma_multiply(alpha);
        let mut first = lead;
        let mut emoji: HashMap<u32, String> = HashMap::new();
        macro_rules! add {
            ($t:expr, $font:expr, $col:expr, $bg:expr, $rich:expr) => {
                append_rich(&mut job, &mut emoji, &mut first, $t, $font, $col, $bg, sw, $rich)
            };
        }
        // message text with markdown (see markdown.rs): bold, italic, underline, strike, code and spoilers
        let md_on = self.cfg.markdown;
        macro_rules! addm {
            ($t:expr, $col:expr) => {{
                let text: &str = $t;
                let spans = if md_on {
                    crate::markdown::parse(text)
                } else {
                    vec![crate::markdown::Span { text: text.to_string(), style: Default::default() }]
                };
                for sp in spans {
                    let st = sp.style;
                    let font = if st.code { &mono } else if st.bold { &fb } else { &f };
                    let mut col: Color32 = $col;
                    let mut bg = none;
                    let mut rich = true;
                    let mut txt = sp.text.clone();
                    if st.code {
                        // `code { background: #222 }`: literal text in a monospace font, no emoji images
                        col = Color32::from_rgb(0xee, 0xee, 0xee).gamma_multiply(alpha);
                        bg = Color32::from_rgb(0x22, 0x22, 0x22).gamma_multiply(alpha);
                        rich = false;
                    }
                    if st.spoiler {
                        if reveal {
                            bg = Color32::from_rgba_unmultiplied(64, 80, 80, 191).gamma_multiply(alpha);
                        } else {
                            // hidden: a dark box about as wide as the text. Spaces rather than the text itself, since the
                            // chat's drop shadow is drawn with an override colour that would show hidden glyphs.
                            let n = ((txt.chars().count() as f32) * 6.5 / sw.max(1.0)).ceil().max(1.0) as usize;
                            txt = " ".repeat(n);
                            bg = Color32::from_rgb(0x22, 0x22, 0x22).gamma_multiply(alpha);
                            rich = false;
                        }
                    }
                    let before = job.sections.len();
                    append_rich(&mut job, &mut emoji, &mut first, &txt, font, col, bg, sw, rich);
                    for sec in &mut job.sections[before..] {
                        if sec.format.color == Color32::TRANSPARENT {
                            continue; // emoji placeholders
                        }
                        sec.format.italics = st.italic;
                        if st.underline {
                            sec.format.underline = Stroke::new(1.0_f32, sec.format.color);
                        }
                        if st.strike {
                            sec.format.strikethrough = Stroke::new(1.0_f32, sec.format.color);
                        }
                    }
                }
            }};
        }
        if self.cfg.show_timestamps {
            use chrono::TimeZone;
            // Date.toLocaleTimeString() in en-US: local time, 12h clock
            let ts = chrono::Local
                .timestamp_millis_opt(m.t as i64)
                .single()
                .map(|d| d.format("%-I:%M:%S %p").to_string())
                .unwrap_or_default();
            add!(&format!("{ts}  "), &mono, white, none, false);
        }
        let sender_col = tint(m.sender.color);
        match &m.recipient {
            Some(rec) => {
                let (label, other_id) = if m.sender.uid == me {
                    ("To", rec.uid.as_str())
                } else if rec.uid == me {
                    ("From", m.sender.uid.as_str())
                } else {
                    ("DM", m.sender.uid.as_str())
                };
                add!(&format!("{label}  "), &f, dm_col, none, false);
                if label == "DM" {
                    if self.cfg.show_ids {
                        add!(&format!("{}  ", other_id.chars().take(6).collect::<String>()), &mono, white, none, false);
                    }
                    add!(&format!("{}  ", m.sender.name), &fb, sender_col, none, true);
                    add!("->  ", &f, dm_col, none, false);
                    if self.cfg.show_ids {
                        add!(&format!("{}  ", rec.uid.chars().take(6).collect::<String>()), &mono, white, none, false);
                    }
                    add!(&format!("{}:  ", rec.name), &fb, tint(rec.color), none, true);
                } else {
                    if self.cfg.show_ids {
                        add!(&format!("{}  ", other_id.chars().take(6).collect::<String>()), &mono, white, none, false);
                    }
                    let (n, c) = if label == "To" { (&rec.name, rec.color) } else { (&m.sender.name, m.sender.color) };
                    add!(&format!("{n}:  "), &fb, tint(c), none, true);
                }
            }
            None => {
                if self.cfg.show_ids {
                    add!(&format!("{}  ", m.sender.uid.chars().take(6).collect::<String>()), &mono, white, none, false);
                }
                add!(&format!("{}:  ", m.sender.name), &fb, sender_col, none, true);
            }
        }
        if let Some(rid) = &m.reply_to {
            match self.chat.iter().find(|c| &c.id == rid) {
                Some(orig) => add!(&format!(" \u{27a5} {} ", orig.sender.name), &f, white, orig.sender.color.gamma_multiply(alpha), true),
                None => add!(" \u{27a5} Unknown Message ", &f, white, Color32::GRAY.gamma_multiply(alpha), false),
            }
            add!("  ", &f, white, none, false);
        }
        // `@<participant id>` mentions: the user's nick, highlighted with their colour when it is you
        let mut rest = m.text.as_str();
        while !rest.is_empty() {
            let hit = rest.match_indices('@').find_map(|(i, _)| {
                let id = rest.get(i + 1..i + 25)?;
                if id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
                    Some((i, id))
                } else {
                    None
                }
            });
            let Some((i, id)) = hit else {
                addm!(rest, sender_col);
                break;
            };
            let Some(user) = self.ppl.iter().find(|p| p.id == id) else {
                // unknown id: keep the text as typed (up to and including the '@')
                addm!(&rest[..i + 1], sender_col);
                rest = &rest[i + 1..];
                continue;
            };
            if i > 0 {
                addm!(&rest[..i], sender_col);
            }
            if user.id == self.me_id {
                add!(&format!(" {} ", user.name), &f, white, user.color.gamma_multiply(alpha), true);
            } else {
                add!(&format!("@{}", user.name), &f, sender_col, none, true);
            }
            rest = &rest[i + 25..];
        }
        (job, emoji)
    }

    pub fn paint(&mut self, ctx: &Context, ui: &mut Ui) {
        let screen = ui.max_rect();
        let (w, h) = (screen.width(), screen.height());
        let p = ui.painter().clone();
        if let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) {
            self.mouse_pct = ((pos.x / w * 100.0).clamp(0.0, 100.0), (pos.y / h * 100.0).clamp(0.0, 100.0));
        }
        radial(&p, screen, self.bg_cur.0, self.bg_cur.1);
        self.images.poll(ctx);

        let mut th = ThemeId::from_key(&self.cfg.theme).theme();
        th.accent = parse_color(&self.cfg.accent);
        th.publish(ctx);
        if self.fonts_dejavu != th.dejavu_font {
            load_fonts(ctx, th.dejavu_font);
            self.fonts_dejavu = th.dejavu_font;
        }
        let blocked = self.dialog.is_some();
        let chat_enabled = self.channel.as_ref().map(|c| c.chat_enabled()).unwrap_or(true);

        // ---------- chat (below the piano in z-order) ----------
        let input_rect = Rect::from_min_max(pos2(4.0, h - 87.0), pos2(w - 4.0, h - 68.0));
        if !self.cfg.hide_chat && chat_enabled {
            let bottom = input_rect.min.y - 4.0;
            let chatting = self.chatting;
            let sw = p.fonts(|f| f.glyph_width(&FontId::proportional(13.0), ' '));
            // lay out the visible history, newest first. Idle: newest 50, each older one fainter, up to the top of the
            // window. Focused (`#chat.chatting ul`): everything opaque, `max-height: 50em; overflow-y: scroll`.
            // the message under the pointer last frame: its spoilers are revealed (`.spoiler:hover`)
            let hover_id: Option<String> = ctx.data_mut(|d| d.remove_temp::<String>(Id::new("chat_hover")));
            let mut items: Vec<(usize, std::sync::Arc<egui::Galley>, HashMap<u32, String>, f32, f32)> = vec![];
            let (mut total, mut shown) = (0.0f32, 0usize);
            for (i, m) in self.chat.iter().enumerate().rev() {
                // muted users' messages are hidden (chat.ts: display none)
                if self.muted_chat.contains(&m.sender.uid) {
                    continue;
                }
                shown += 1;
                if shown > if chatting { 256 } else { 50 } {
                    break;
                }
                let alpha = if chatting { 1.0 } else { (1.0 - shown as f32 * 0.03).max(0.0) };
                if alpha <= 0.01 {
                    break;
                }
                let (job, emo) = self.chat_job(m, w - 30.0, 0.0, alpha, sw, chatting && hover_id.as_deref() == Some(m.id.as_str()));
                let g = p.layout_job(job);
                // room for the thumbnail, once it has loaded
                let thumb_h = crate::images::image_url(&m.text)
                    .and_then(|url| self.images.size(&url))
                    .map_or(0.0, |s| s.y + 4.0);
                let hh = g.size().y + 6.0 + thumb_h;
                total += hh;
                items.push((i, g, emo, alpha, hh));
                if !chatting && total > bottom - 40.0 {
                    break;
                }
            }
            let view_h = if chatting { total.min(650.0) } else { total.min(bottom - 40.0) };
            let max_scroll = (total - view_h).max(0.0);
            if chatting {
                // mouse wheel over the list scrolls it (scrollTop)
                let list = Rect::from_min_max(pos2(0.0, bottom - view_h), pos2(w, bottom));
                if ctx.input(|i| i.pointer.hover_pos()).map_or(false, |hp| list.contains(hp)) {
                    self.chat_scroll += ctx.input(|i| i.smooth_scroll_delta.y);
                }
                self.chat_scroll = self.chat_scroll.clamp(0.0, max_scroll);
            } else {
                self.chat_scroll = 0.0;
            }
            let top_edge = bottom - view_h;
            let mut rows: Vec<(usize, f32, std::sync::Arc<egui::Galley>, f32, HashMap<u32, String>, f32)> = vec![];
            let mut y = bottom + self.chat_scroll;
            for (i, g, emo, alpha, hh) in items {
                let row_bottom = y;
                y -= hh;
                if row_bottom <= top_edge {
                    break;
                }
                if y >= bottom {
                    continue;
                }
                rows.push((i, y, g, alpha, emo, hh));
            }
            // Keep the foreground chat sheet clear of the separately interactive input.
            let clip = Rect::from_min_max(pos2(0.0, top_edge - 4.0), pos2(w, bottom));
            // Focused chat sits above the piano, matching the browser client's stacking order.
            let chat_p = if chatting {
                p.clone().with_layer_id(egui::LayerId::new(egui::Order::Foreground, Id::new("chat-overlay")))
            } else {
                p.clone()
            }
            .with_clip_rect(clip);
            // Use a selectable egui Label for the actual text galley. Keeping it
            // on the chat painter's layer preserves the focused-chat stacking
            // order while retaining the rich LayoutJob formatting.
            let chat_layer = if chatting {
                egui::LayerId::new(egui::Order::Foreground, Id::new("chat-overlay"))
            } else {
                ui.layer_id()
            };
            let mut selectable_ui = ui.new_child(egui::UiBuilder::new().layer_id(chat_layer).max_rect(screen));
            selectable_ui.set_clip_rect(clip);
            if chatting {
                chat_p.rect_filled(clip, 5.0, rgba(64, 80, 80, 190));
                if max_scroll > 0.0 {
                    // always-visible scrollbar (overflow-y: scroll)
                    let track = Rect::from_min_max(pos2(w - 12.0, top_edge), pos2(w - 3.0, bottom));
                    chat_p.rect_filled(track, 4.0, rgba(255, 255, 255, 24));
                    let th = (view_h * view_h / total).max(24.0);
                    let ty = bottom - th - (self.chat_scroll / max_scroll) * (view_h - th);
                    chat_p.rect_filled(Rect::from_min_size(pos2(track.min.x, ty), vec2(9.0, th)), 4.0, rgba(255, 255, 255, 120));
                }
            }
            let list_clip = Rect::from_min_max(pos2(0.0, top_edge), pos2(w, bottom));
            for (i, y, g, alpha, emo, hh) in rows {
                let me_uid = self.me_uid();
                let involved = self.chat[i].recipient.as_ref().map_or(true, |r| r.uid == me_uid || self.chat[i].sender.uid == me_uid);
                let row_rect = Rect::from_min_max(pos2(4.0, y), pos2(w - 14.0, y + hh));
                // The selectable text label sits above this canvas painter in
                // egui's hit testing, so a row hover widget underneath it misses
                // pointer motion over the text. Test the pointer against the row
                // geometry directly so the reply control appears over text too.
                let row_hovered = chatting && involved && list_clip.intersects(row_rect)
                    && ctx.input(|input| input.pointer.hover_pos().map_or(false, |pos| row_rect.contains(pos)));
                if row_hovered {
                    let id = self.chat[i].id.clone();
                    ctx.data_mut(|d| d.insert_temp(Id::new("chat_hover"), id));
                }
                // Reserve the reply control's inline space only while it is visible.
                let text_x = if row_hovered { 28.0 } else { 8.0 };
                // #chat text-shadow: #888 1px 1px, #aaa while chatting
                let sh = if self.chatting { 0xaa } else { 0x88 };
                chat_p.galley_with_override_text_color(pos2(text_x + 1.0, y + 4.0), g.clone(), rgba(sh, sh, sh, (alpha * 255.0) as u8));
                let text_rect = Rect::from_min_size(pos2(text_x, y + 3.0), vec2((w - text_x - 18.0).max(1.0), g.size().y));
                // `Ui::put` centers its child by default, which shifts a short
                // galley toward the middle of the screen. Give each label a
                // top-left layout so it occupies the same origin as the painter.
                let mut label_ui = selectable_ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt(("chat-select", self.chat[i].id.as_str()))
                        .max_rect(text_rect)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                label_ui.set_clip_rect(clip);
                let link_resp = label_ui.add(egui::Label::new(g.clone()).selectable(true));
                if link_resp.clicked() {
                    if let Some(pointer) = ctx.input(|input| input.pointer.interact_pos()) {
                        let cursor = g.cursor_from_pos(pointer - pos2(text_x, y + 3.0));
                        let message_text = &self.chat[i].text;
                        let link_char = cursor.ccursor.index;
                        let clicked_url = chat_urls(message_text).into_iter().find_map(|(start, end, url)| {
                            // Mentions are rendered as participant names, so the full original
                            // message may not appear verbatim in the galley. Locate each URL's
                            // own text in the rendered galley instead.
                            let raw_url = &message_text[start..end];
                            let rendered_start = g.job.text.find(raw_url)?;
                            let rendered_start = g.job.text[..rendered_start].chars().count();
                            let rendered_end = rendered_start + raw_url.chars().count();
                            (rendered_start..rendered_end).contains(&link_char).then_some(url)
                        });
                        if let Some(url) = clicked_url {
                            ctx.open_url(egui::OpenUrl::new_tab(url));
                        }
                    }
                }
                twemoji::overlay(&chat_p, pos2(text_x, y + 3.0), &g, &emo, 13.0, (alpha * 255.0) as u8);
                // Only rows that are on screen start downloads.
                if let Some(url) = crate::images::image_url(&self.chat[i].text) {
                    if let Some((tex, size)) = self.images.show(&url) {
                        let ir = Rect::from_min_size(pos2(text_x, y + g.size().y + 5.0), size);
                        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                        chat_p.image(tex, ir, uv, WHITE.gamma_multiply(alpha));
                        let hit = ir.intersect(list_clip);
                        if chatting && hit.is_positive() {
                            let id = Id::new(("chat-image", self.chat[i].id.as_str()));
                            if selectable_ui.interact(hit, id, Sense::click()).clicked() {
                                ctx.open_url(egui::OpenUrl::new_tab(url));
                            }
                        }
                    }
                }
                if self.reply_to.as_ref().map_or(false, |r| r.0 == self.chat[i].id) {
                    chat_p.rect_stroke(row_rect, 3.0, Stroke::new(1.5_f32, Color32::from_rgb(0xff, 0xff, 0x88)), StrokeKind::Inside);
                }
                // reply button (not shown on DMs between other people)
                if !involved || !row_hovered {
                    continue;
                }
                let br = Rect::from_min_size(pos2(7.0, y + 2.0), vec2(20.0, 17.0));
                if !list_clip.contains(br.center()) {
                    continue;
                }
                let resp = ui.interact(br, Id::new(("reply", i)), Sense::click());
                if resp.is_pointer_button_down_on() {
                    self.reply_press = true;
                }
                if alpha > 0.15 {
                    chat_p.rect_filled(br, 2.0, rgba(0x11, 0x11, 0x11, (alpha * 255.0) as u8));
                    chat_p.rect_stroke(br, 2.0, Stroke::new(1.0_f32, rgba(0x44, 0x44, 0x44, (alpha * 255.0) as u8)), StrokeKind::Inside);
                    let c = br.center();
                    let wc = WHITE.gamma_multiply(alpha);
                    chat_p.line_segment([pos2(c.x - 5.0, c.y + 2.0), pos2(c.x + 1.0, c.y + 2.0)], Stroke::new(2.0_f32, wc));
                    chat_p.line_segment([pos2(c.x + 1.0, c.y + 2.0), pos2(c.x + 1.0, c.y - 2.0)], Stroke::new(2.0_f32, wc));
                    chat_p.add(egui::Shape::convex_polygon(
                        vec![pos2(c.x + 1.0, c.y - 6.0), pos2(c.x + 6.0, c.y - 1.0), pos2(c.x + 1.0, c.y + 4.0)],
                        wc,
                        Stroke::NONE,
                    ));
                }
                if resp.clicked() && alpha > 0.15 {
                    let m = self.chat[i].clone();
                    match &m.recipient {
                        None => {
                            self.reply_to = Some((m.id.clone(), m.sender.name.clone(), m.sender.uid.clone()));
                            self.focus_chat = true;
                        }
                        Some(rec) => {
                            let other = if m.sender.uid == me_uid { rec.clone() } else { m.sender.clone() };
                            if self.ppl.iter().any(|p| p.uid == other.uid) {
                                self.dm_target = Some((other.uid.clone(), other.name.clone()));
                                self.reply_to = Some((m.id.clone(), other.name.clone(), other.uid.clone()));
                                self.focus_chat = true;
                            } else {
                                self.notify(
                                    "dm-reply-missing",
                                    "User not found.",
                                    "The user who you are trying to reply to in a DM is not found, so a DM could not be started.",
                                    30000.0,
                                );
                            }
                        }
                    }
                }
            }
        }

        // ---------- piano (port of CanvasRenderer.redraw) ----------
        let ppp = ctx.pixels_per_point();
        let g = piano::geometry(&self.keys, screen, ppp, th.canvas);
        if !self.cfg.hide_piano {
            let now = std::time::Instant::now();
            let flat = th.canvas == CanvasStyle::Flat;
            // prerenderKeys(): one texel per device pixel, rebuilt only when the key size changes (gradient canvas only)
            let (white_tex, black_tex) = if flat {
                (egui::TextureId::Managed(0), egui::TextureId::Managed(0))
            } else {
                let sig = (g.ww as i32, g.wh as i32, g.bw as i32, g.bh as i32);
                if self.piano_tex.as_ref().map(|t| t.0) != Some(sig) {
                    let (wi, bi) = piano::key_images(sig.0 as usize, sig.1 as usize, sig.2 as usize, sig.3 as usize);
                    self.piano_tex = Some((
                        sig,
                        ctx.load_texture("piano-white", wi, egui::TextureOptions::NEAREST),
                        ctx.load_texture("piano-black", bi, egui::TextureOptions::NEAREST),
                    ));
                }
                let t = self.piano_tex.as_ref().unwrap();
                (t.1.id(), t.2.id())
            };
            // mppnet-experimental renderer.color: the room colour (default #ecfaed); white keys are that +0x33 per channel
            let flat_white = {
                let base = match (&self.channel, self.cfg.force_dark_bg) {
                    (Some(c), false) => c.settings.get("color").and_then(|x| x.as_str()).map(parse_color),
                    _ => None,
                }
                .unwrap_or(Color32::from_rgb(0xec, 0xfa, 0xed));
                Color32::from_rgb(base.r().saturating_add(0x33), base.g().saturating_add(0x33), base.b().saturating_add(0x33))
            };
            // key.loaded / key.timeLoaded
            for (i, k) in self.keys.iter().enumerate() {
                let has = self.audio.has(&k.name);
                let ks = &mut self.key_state[i];
                match (has, ks.loaded_at) {
                    (true, None) => ks.loaded_at = Some(now),
                    (false, Some(_)) => ks.loaded_at = None,
                    _ => {}
                }
            }
            let clip = p.with_clip_rect(g.canvas.intersect(p.clip_rect()));
            let scale: Option<&[&str]> = piano::SCALES.iter().find(|s| s.0 == self.cfg.highlight_scale_notes).map(|s| s.1);
            let px = |v: f32| v / ppp;
            for pass in [false, true] {
                // shadowRender[j]: rgba(0,0,0,.5), blur = 3*keyMovement, offset (sharp ? km : 0, km)
                // canvas shadowBlur b has sigma b/2; an equivalent linear feather is ~2.5 sigma wide
                let blur = px(g.km * 3.0 * 1.25);
                for (i, k) in self.keys.iter().enumerate() {
                    if k.sharp != pass {
                        continue;
                    }
                    let r = g.rects[i];
                    let (ox, oy) = (if k.sharp { g.km } else { 0.0 }, g.km);
                    let sr = Rect::from_min_max(
                        g.pt(r.min.x + 0.5 + ox, r.min.y + 0.5 + oy),
                        g.pt(r.max.x - 0.5 + ox, r.max.y - 0.5 + oy),
                    );
                    let mut shape = egui::epaint::RectShape::filled(sr, 0.0, rgba(0, 0, 0, 128));
                    if blur > 0.0 {
                        shape = shape.with_blur_width(blur);
                    }
                    clip.add(shape);
                }
                for (i, k) in self.keys.iter().enumerate() {
                    if k.sharp != pass {
                        continue;
                    }
                    let ks = &self.key_state[i];
                    let alpha = match ks.loaded_at {
                        None => 0.2,
                        Some(t) => {
                            let age = now.duration_since(t).as_secs_f32();
                            if age < 1.0 { age * 0.8 + 0.2 } else { 1.0 }
                        }
                    };
                    // key press: y = floor(km - (age / 100ms) * km)
                    let mut yoff = 0.0;
                    if let Some(t) = ks.time_played {
                        let age = now.duration_since(t).as_secs_f32() * 1000.0;
                        if age < 100.0 {
                            yoff = (g.km - age / 100.0 * g.km).floor();
                        }
                    }
                    let r = g.rects[i];
                    let (kx, ky) = (r.min.x, r.min.y + yoff);
                    let key_rect = Rect::from_min_max(g.pt(kx, ky), g.pt(kx + r.width(), ky + r.height()));
                    if flat {
                        // fillRect(x, y, sharp ? blackKeyWidth : whiteKeyWidth - 1, ...)
                        let w = if k.sharp { r.width() } else { r.width() - 1.0 };
                        let fr = Rect::from_min_max(g.pt(kx, ky), g.pt(kx + w, ky + r.height()));
                        let col = if k.sharp { Color32::from_rgb(0x22, 0x22, 0x22) } else { flat_white };
                        clip.rect_filled(fr, 0.0, col.gamma_multiply(alpha));
                    } else {
                        let tint = Color32::from_white_alpha((alpha * 255.0).round() as u8);
                        clip.image(
                            if k.sharp { black_tex } else { white_tex },
                            key_rect,
                            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                            tint,
                        );
                    }

                    if self.cfg.show_piano_notes {
                        let kw = if k.sharp { g.bw } else { g.ww };
                        let kh = if k.sharp { g.bh } else { g.wh };
                        let font = FontId::proportional(px(kw / 2.0));
                        let col = (if k.sharp { WHITE } else { Color32::BLACK }).gamma_multiply(alpha);
                        let name = piano::display_name(k);
                        let cx = kx + kw / 2.0;
                        // fillText uses the alphabetic baseline; egui anchors at the bottom of the row (baseline + descent)
                        let descent = kw / 2.0 * 0.21;
                        if k.sharp {
                            clip.text(g.pt(cx, ky + kh - 31.0 + descent), Align2::CENTER_BOTTOM, &name, font.clone(), col);
                        }
                        clip.text(g.pt(cx, ky + kh - 11.0 + descent), Align2::CENTER_BOTTOM, piano::flat_name(&name), font, col);
                    }

                    if let Some(scale) = scale {
                        let n = piano::flat_name(&piano::display_name(k));
                        let no_oct = &n[..n.len() - 1];
                        if ks.loaded_at.is_some() && scale.iter().any(|s| *s == no_oct) {
                            clip.rect_filled(Rect::from_min_max(g.pt(kx, ky), g.pt(kx + r.width(), ky + r.height())), 0.0, rgba(0, 255, 0, 77));
                        }
                    }

                    // blips (absolute y inside the key column, not moved by the key press)
                    let (bx0, by0, bwid, bhgt) = if k.sharp { g.black_blip } else { g.white_blip };
                    let bx = kx + bx0;
                    let mut yy = by0;
                    for (t, c) in &ks.blips {
                        let age = now.duration_since(*t).as_secs_f32();
                        if age < 1.0 {
                            let a = if flat { (alpha - age).max(0.0) } else { alpha - age * alpha };
                            clip.rect_filled(Rect::from_min_max(g.pt(bx, yy), g.pt(bx + bwid, yy + bhgt)), 0.0, c.gamma_multiply(a));
                        }
                        yy -= if flat { bhgt + 1.0 } else { (bhgt * 1.1).floor() };
                    }
                }
            }
            for ks in self.key_state.iter_mut() {
                ks.blips.retain(|(t, _)| now.duration_since(*t).as_secs_f32() < 1.0);
            }
            // mouse interaction (the key rects are what getHit() tests, the whole canvas is the hit area)
            let resp = ui.interact(g.canvas, Id::new("piano"), Sense::click_and_drag());
            let pos = ctx.input(|i| i.pointer.interact_pos());
            let down = resp.is_pointer_button_down_on() || (self.mouse_key.is_some() && ctx.input(|i| i.pointer.primary_down()));
            if down && !blocked {
                if let Some(pos) = pos {
                    let hit = piano::hit(&self.keys, &g, pos);
                    match (self.mouse_key, hit) {
                        (None, Some((i, v))) if resp.is_pointer_button_down_on() => {
                            if self.press(i, v) {
                                self.mouse_key = Some(i);
                            }
                        }
                        (Some(old), Some((i, v))) if old != i => {
                            self.release(old);
                            self.mouse_key = if self.press(i, v) { Some(i) } else { None };
                        }
                        (Some(old), None) => {
                            self.release(old);
                            self.mouse_key = None;
                        }
                        _ => {}
                    }
                }
            } else if let Some(old) = self.mouse_key.take() {
                self.release(old);
            }
        }

        // ---------- dropped crown ----------
        if let Some(c) = self.channel.as_ref().and_then(|c| c.crown.clone()) {
            if c.get("participantId").is_none() && c.get("endPos").is_some() {
                let e = &c["endPos"];
                let pos = pos2(num(&e["x"]) / 100.0 * w, num(&e["y"]) / 100.0 * h);
                let r = Rect::from_min_size(pos, vec2(16.0, 16.0));
                p.image(self.assets.crown.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), WHITE);
                if ui.interact(r, Id::new("crown"), Sense::click()).clicked() {
                    self.net.send(json!({"m":"chown","id":self.me_id}));
                }
            }
        }

        // ---------- names ----------
        let mut x = 6.0;
        let mut y = 6.0;
        // `#names { width: calc(100% - 110px) }` starting at x=4, boxes carry a 2px margin
        let max_x = w * th.names_frac - th.names_minus + 2.0;
        let mut menu_open: Option<(String, egui::Pos2)> = None;
        let crown_owner = self
            .channel
            .as_ref()
            .and_then(|c| c.crown.as_ref())
            .and_then(|c| c.get("participantId"))
            .and_then(|c| c.as_str())
            .map(String::from);
        let ppl = self.ppl.clone();
        // the web keeps the name divs sorted by their `namediv-<_id>` DOM id
        let mut ordered = ppl.clone();
        ordered.sort_by(|a, b| a.uid.cmp(&b.uid));
        for pt in ordered.iter().filter(|q| !(self.cfg.hide_bots && q.is_bot())) {
            let muted = self.muted_notes.contains(&pt.uid) || self.muted_chat.contains(&pt.uid);
            let mut badges: Vec<(String, Color32)> = vec![];
            // BOT/ADMIN tags, VANISH and AFK didn't exist in the 2016 client (GoldenDays)
            if pt.vanished && th.cursor_tags {
                badges.push(("VANISH".into(), Color32::from_rgb(0x00, 0xff, 0xcc)));
            }
            if let (Some(t), true) = (&pt.tag, th.cursor_tags) {
                badges.push(t.clone());
            }
            let mut content: f32 = text_w(&p, &pt.name, 12.0);
            let mut bw_total = 0.0;
            for (t, _) in &badges {
                bw_total += text_w(&p, t, 10.0) + 8.0 + 5.0;
            }
            let afk_w = if pt.afk && th.cursor_tags { text_w(&p, "AFK", 10.0) + 8.0 + 5.0 } else { 0.0 };
            content += bw_total + afk_w;
            let bw = content.max(50.0) + 8.0;
            if x + bw > max_x && x > 6.0 {
                x = 6.0;
                y += 27.0;
            }
            let mut ry = y;
            if let Some(t) = self.name_play.get(&pt.id) {
                if t.elapsed() < Duration::from_millis(30) {
                    ry -= 4.0;
                }
            }
            let r = Rect::from_min_size(pos2(x, ry), vec2(bw, 23.0));
            p.rect_filled(r, 2.0, pt.color);
            let mut cx = r.min.x + 4.0 + (r.width() - 8.0 - content) / 2.0;
            for (t, c) in &badges {
                let tw = text_w(&p, t, 10.0) + 8.0;
                let br = Rect::from_min_size(pos2(cx, r.center().y - 7.5), vec2(tw, 15.0));
                p.rect_filled(br, 2.0, *c);
                shadow_text(&p, br.center(), Align2::CENTER_CENTER, t, 10.0, WHITE);
                cx += tw + 5.0;
            }
            let name_col = if muted { Color32::from_rgb(0xff, 0x88, 0x88) } else { WHITE };
            let nm = shadow_text(&p, pos2(cx, r.center().y), Align2::LEFT_CENTER, &pt.name, 12.0, name_col);
            if pt.afk && th.cursor_tags {
                let tw = text_w(&p, "AFK", 10.0) + 8.0;
                let br = Rect::from_min_size(pos2(nm.max.x + 5.0, r.center().y - 7.5), vec2(tw, 15.0));
                p.rect_filled(br, 2.0, rgba(0, 0, 0, 64));
                shadow_text(&p, br.center(), Align2::CENTER_CENTER, "AFK", 10.0, WHITE);
            }
            // `.me:after { content: "Me" }`, replaced by `.muted-*:after { content: "MUTE"; font-size: 8px }`
            if muted {
                shadow_text(&p, pos2(r.center().x, r.min.y - 4.0), Align2::RIGHT_TOP, "MUTE", 8.0, WHITE);
            } else if pt.id == self.me_id {
                shadow_text(&p, pos2(r.center().x, r.min.y - 4.0), Align2::RIGHT_TOP, &self.tr("Me"), 10.0, WHITE);
            }
            if crown_owner.as_deref() == Some(pt.id.as_str()) {
                p.image(self.assets.crown.id(), Rect::from_min_size(pos2(r.min.x + 4.0, r.min.y - 8.0), vec2(16.0, 16.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), WHITE);
            }
            let resp = ui.interact(r, Id::new(("name", &pt.id)), Sense::click());
            if resp.clicked() && !blocked {
                if pt.id == self.me_id {
                    self.dialog = Some(Dialog::Rename { name: pt.name.clone(), color: [pt.color.r(), pt.color.g(), pt.color.b()] });
                } else {
                    menu_open = Some((pt.id.clone(), pos2(r.min.x, r.max.y + 2.0)));
                }
            }
            x += bw + 4.0;
        }
        if menu_open.is_some() {
            self.menu = menu_open;
        }

        // ---------- top-right buttons ----------
        let tex_r = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        for (i, (url, tx)) in [
            ("https://www.reddit.com/r/multiplayerpianonet/", self.assets.reddit.id()),
            ("https://github.com/mppnet/frontend", self.assets.github.id()),
            ("https://discord.gg/338D2xMufC", self.assets.discord.id()),
        ]
        .iter()
        .enumerate()
        {
            let c = pos2(w - 78.0 + i as f32 * 30.0, 19.0);
            let r = Rect::from_center_size(c, vec2(24.0, 24.0));
            let resp = ui.interact(r, Id::new(("top", i)), Sense::click());
            p.rect_filled(r, 3.0, if resp.hovered() { Color32::from_rgb(0x22, 0x22, 0x22) } else { Color32::from_rgb(0x11, 0x11, 0x11) });
            p.rect_stroke(r, 3.0, Stroke::new(1.0_f32, Color32::from_rgb(0x44, 0x44, 0x44)), StrokeKind::Inside);
            p.image(*tx, Rect::from_center_size(c, vec2(16.0, 16.0)), tex_r, WHITE);
            if resp.clicked() {
                ctx.open_url(egui::OpenUrl::new_tab(*url));
            }
        }
        let rules = Rect::from_center_size(pos2(w - 26.0, 46.0), vec2(40.0, 20.0));
        let rtxt = self.tr("Rules");
        if ugly_button(ui, &p, &th, rules, "rules", &rtxt, false) {
            ctx.open_url(egui::OpenUrl::new_tab("https://docs.google.com/document/d/1wQvGwQdaI8PuEjSWxKDDThVIoAlCYIxQOyfyi4o6HcM/edit?usp=sharing"));
        }

        // ---------- chat input ----------
        if !self.cfg.hide_chat && chat_enabled {
            let id = Id::new("chat_input");
            if (self.focus_chat || self.reply_press) && !blocked {
                ctx.memory_mut(|m| m.request_focus(id));
                self.focus_chat = false;
            }
            let border = if self.chatting { Color32::from_rgb(0xff, 0xff, 0x88) } else { WHITE };
            p.rect_stroke(input_rect, 4.0, Stroke::new(1.0_f32, border), StrokeKind::Inside);
            // chat.ts placeholders
            let hint = match (&self.reply_to, &self.dm_target) {
                (Some((_, n, ru)), Some((du, _))) if ru == du => format!("Replying to {n} in a DM."),
                (_, Some((_, n))) => format!("Direct messaging {n}."),
                (Some((_, n, _)), None) => format!("Replying to {n}"),
                _ => self.tr("You can chat with this thing."),
            };
            let resp = ui.put(
                input_rect.shrink2(vec2(3.0, 0.0)),
                egui::TextEdit::singleline(&mut self.chat_input)
                    .id(id)
                    .frame(false)
                    .font(FontId::proportional(13.0))
                    .text_color(WHITE)
                    .hint_text(egui::RichText::new(hint).color(Color32::from_rgb(0xcc, 0xcc, 0xcc)).size(13.0))
                    .char_limit(512)
                    .desired_width(input_rect.width() - 6.0)
                    .vertical_align(egui::Align::Center),
            );
            // the press that starts on a reply button surrenders the input's focus in the same frame; stay in chat mode
            self.chatting = resp.has_focus() || self.reply_press;
            if !ctx.input(|i| i.pointer.primary_down()) {
                self.reply_press = false;
            }
            if resp.lost_focus() && ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                self.send_chat();
            }
        }

        // ---------- bottom bar ----------
        let by = h - 63.0;
        p.rect_filled(Rect::from_min_max(pos2(0.0, by), pos2(w, h - 3.0)), 0.0, th.bottom_bg.unwrap_or(self.bg_cur.1));
        // room selector
        let room_r = Rect::from_min_size(pos2(24.0, by + 4.0), vec2(252.0, 24.0));
        p.rect_filled(room_r, 0.0, th.room_fill);
        p.rect_stroke(room_r, 0.0, Stroke::new(1.0_f32, th.room_stroke), StrokeKind::Inside);
        let exp = Rect::from_min_max(pos2(room_r.max.x - 25.0, room_r.min.y + 1.0), pos2(room_r.max.x - 1.0, room_r.max.y - 1.0));
        p.rect_filled(exp, 0.0, th.room_expand);
        p.image(self.assets.arrow.id(), Rect::from_min_size(pos2(exp.min.x + 4.0, exp.min.y), vec2(16.0, 16.0)), tex_r, WHITE);
        let (room_name, room_col) = match &self.channel {
            Some(c) => (
                c.id.clone(),
                if c.flag("lobby") {
                    Color32::from_rgb(0xee, 0xff, 0xbb)
                } else if !c.settings.get("visible").and_then(|v| v.as_bool()).unwrap_or(true) {
                    th.room_hidden
                } else {
                    WHITE
                },
            ),
            None => ("--".to_string(), WHITE),
        };
        shadow_text(
            &p.with_clip_rect(Rect::from_min_max(room_r.min, pos2(exp.min.x, room_r.max.y))),
            pos2(room_r.min.x + 6.0, room_r.center().y),
            Align2::LEFT_CENTER,
            &room_name,
            12.0,
            room_col,
        );
        let room_resp = ui.interact(room_r, Id::new("room_box"), Sense::click());
        if room_resp.clicked() && !blocked {
            if th.room_list_modal {
                // mppnet-experimental: the room box opens the `#room-list` modal instead of a drop-down
                self.dropdown = false;
                self.dialog = Some(Dialog::RoomList);
                self.net.send(json!({"m": "+ls"}));
            } else {
                self.dropdown = !self.dropdown;
                self.dropdown_scroll = 0.0;
                self.net.send(json!({"m": if self.dropdown {"+ls"} else {"-ls"}}));
            }
        }

        // status
        let count = self.ppl.len();
        if self.connected && self.channel.is_some() {
            // #status is left:0/bottom:10 with 5px padding in screen.css.
            let key = if count == 1 { "people are playing_one" } else { "people are playing_other" };
            // #status: both sizes are inline text, so they share one baseline
            let num = p.layout_no_wrap(count.to_string(), bold(35.0), WHITE);
            let words = p.layout_no_wrap(format!(" {}", self.tr(key)), bold(20.0), WHITE);
            let ascent = |g: &egui::Galley| {
                g.rows.first().and_then(|r| r.glyphs.first()).map_or(0.0, |glyph| glyph.pos.y)
            };
            let baseline = by + 49.0;
            let words_x = 5.0 + num.size().x;
            p.galley(pos2(5.0, baseline - ascent(&num)), num.clone(), WHITE);
            p.galley(pos2(words_x, baseline - ascent(&words)), words.clone(), WHITE);
        } else {
            let st = self.tr(&self.net_status.replace("(Offline mode)", "Offline mode"));
            p.text(pos2(6.0, by + 50.0), Align2::LEFT_BOTTOM, st, FontId::proportional(20.0), WHITE);
            if let Some(e) = &self.net_error {
                let short: String = e.chars().take(70).collect();
                p.text(pos2(6.0, by + 49.0), Align2::LEFT_TOP, format!("{short}  (F12: logs)"), FontId::proportional(10.0), Color32::from_rgb(0xff, 0x88, 0x88));
            }
        }

        // buttons (2 rows, column flow)
        let owner = self.is_owner();
        let vanished = self.me().map(|m| m.vanished).unwrap_or(false);
        let mut btns: Vec<(&str, String)> = vec![
            ("new_room", self.tr("New Room...")),
            ("play_alone", self.tr("Play Alone")),
            ("midi", self.tr("MIDI In/Out")),
            ("sound", self.tr("Sound Select")),
            ("synth", self.tr("Synth")),
            ("client", self.tr("Client Settings")),
            ("account", self.tr("Account")),
        ];
        if owner || self.perm("chsetAnywhere") {
            btns.push(("room_settings", self.tr("Room Settings")));
        }
        if self.perm("clearChat") {
            btns.push(("clear_chat", self.tr("Clear Chat")));
        }
        if self.perm("chownAnywhere") && !owner {
            btns.push(("get_crown", self.tr("Get Crown")));
        }
        if self.perm("vanish") {
            btns.push(("vanish", if vanished { "Unvanish".into() } else { self.tr("Vanish") }));
        }
        btns.push(("lang", self.tr("Language")));
        let mut bx = 300.0;
        let mut clicked: Option<&str> = None;
        for col in btns.chunks(2) {
            let cw = th.btn_fixed_width.unwrap_or_else(|| col.iter().map(|(_, l)| text_w(&p, l, 12.0)).fold(0.0, f32::max) + 12.0 + 12.0);
            for (row, (id, label)) in col.iter().enumerate() {
                let r = Rect::from_min_size(pos2(bx, by + 4.0 + row as f32 * th.btn_row_pitch), vec2(cw, 24.0));
                self.btn_rects.insert(id.to_string(), r);
                let stuck = (*id == "sound" && self.popup == Popup::Sound) || (*id == "midi" && self.popup == Popup::Midi);
                if ugly_button(ui, &p, &th, r, id, label, stuck) && !blocked {
                    clicked = Some(*id);
                }
            }
            bx += cw + th.btn_col_gap;
        }
        if let Some(id) = clicked {
            self.on_button(id);
        }

        // volume
        let vr = Rect::from_min_size(pos2(w - 130.0, by + 10.0), vec2(100.0, 40.0));
        p.image(self.assets.volume.id(), Rect::from_center_size(vr.center(), vec2(100.0, 10.0)), tex_r, WHITE);
        let vresp = ui.interact(vr, Id::new("volume"), Sense::click_and_drag());
        if (vresp.dragged() || vresp.clicked()) && !blocked {
            if let Some(pos) = vresp.interact_pointer_pos() {
                self.cfg.volume = ((pos.x - vr.min.x - 5.0) / 90.0).clamp(0.0, 1.0);
                self.audio.set_volume(self.cfg.volume);
            }
        }
        if vresp.drag_stopped() {
            self.save_local_storage();
        }
        let tx = vr.min.x + self.cfg.volume * 90.0;
        let thumb = Rect::from_min_size(pos2(tx, vr.center().y - 10.0), vec2(10.0, 20.0));
        p.rect_filled(thumb.translate(vec2(0.0, 3.0)), 1.0, rgba(0, 0, 0, 110));
        vgrad(&p, thumb, &[(0.0, Color32::from_gray(0x2a)), (1.0, Color32::from_gray(0x44))]);
        p.rect_stroke(thumb, 1.0, Stroke::new(1.0_f32, Color32::from_gray(0x22)), StrokeKind::Inside);
        p.rect_filled(Rect::from_min_size(pos2(tx + 3.0, thumb.min.y), vec2(1.0, 20.0)), 0.0, rgba(255, 255, 255, 40));
        p.text(
            pos2(w - 30.0, by + 50.0),
            Align2::RIGHT_BOTTOM,
            format!("{}: {}%", self.tr("Volume"), (self.cfg.volume * 100.0).floor()),
            FontId::proportional(10.0),
            Color32::from_rgb(0xcc, 0xcc, 0xcc),
        );

        // quota bar
        p.rect_filled(Rect::from_min_max(pos2(0.0, h - 3.0), pos2(w, h)), 0.0, Color32::from_rgb(0xff, 0x88, 0x00));
        let frac = (self.quota.points / self.quota.max.max(1.0)).clamp(0.0, 1.0) as f32;
        p.rect_filled(Rect::from_min_max(pos2(0.0, h - 3.0), pos2(w * frac, h)), 0.0, Color32::from_rgb(0xff, 0xdd, 0x00));

        // ---------- room dropdown ----------
        if self.dropdown {
            let rows = self.channels.len() + 1;
            let max_h = h - 65.0;
            let list_h = (rows as f32 * 20.0 + 2.0).min(max_h);
            let list = Rect::from_min_max(pos2(room_r.min.x - 1.0, room_r.min.y - list_h), pos2(room_r.max.x + 1.0, room_r.min.y));
            p.rect_filled(list, 0.0, th.dd_fill);
            let lp = p.with_clip_rect(list);
            if ctx.input(|i| i.pointer.hover_pos()).map(|q| list.contains(q)).unwrap_or(false) {
                let d = ctx.input(|i| i.smooth_scroll_delta.y);
                self.dropdown_scroll = (self.dropdown_scroll + d).clamp(-(rows as f32 * 20.0 + 2.0 - list_h).max(0.0), 0.0);
            }
            let mut join: Option<(String, Option<serde_json::Value>)> = None;
            let mut new_room = false;
            let chans = self.channels.clone();
            for (i, c) in chans.iter().enumerate() {
                let r = Rect::from_min_size(pos2(list.min.x, list.min.y + 1.0 + 20.0 + i as f32 * 20.0 + self.dropdown_scroll), vec2(list.width(), 20.0));
                if r.max.y < list.min.y + 20.0 || r.min.y > list.max.y {
                    continue;
                }
                let resp = ui.interact(r.intersect(list), Id::new(("room_row", &c.id)), Sense::click());
                if resp.hovered() {
                    lp.rect_filled(r, 0.0, th.dd_hover);
                }
                let col = if c.flag("lobby") {
                    Color32::from_rgb(0xee, 0xff, 0xbb)
                } else if !c.settings.get("visible").and_then(|v| v.as_bool()).unwrap_or(true) {
                    th.room_hidden
                } else {
                    WHITE
                };
                shadow_text(&lp, pos2(r.min.x + 6.0, r.center().y), Align2::LEFT_CENTER, &format!("{}/{} {}", c.count, c.limit(), c.id), 12.0, col);
                let mut ix = r.max.x - 18.0;
                if !c.chat_enabled() {
                    lp.image(self.assets.nochat.id(), Rect::from_min_size(pos2(ix, r.center().y - 6.0), vec2(12.0, 12.0)), tex_r, WHITE);
                    ix -= 14.0;
                }
                if c.flag("crownsolo") {
                    lp.image(self.assets.crownsolo.id(), Rect::from_min_size(pos2(ix, r.center().y - 6.0), vec2(12.0, 12.0)), tex_r, WHITE);
                }
                if resp.clicked() {
                    join = Some((c.id.clone(), None));
                }
            }
            let nr = Rect::from_min_size(pos2(list.min.x, list.min.y + 1.0), vec2(list.width(), 20.0));
            let nresp = ui.interact(nr, Id::new("room_new"), Sense::click());
            lp.rect_filled(nr, 0.0, if nresp.hovered() { th.dd_new_hover } else { th.dd_new });
            lp.text(pos2(nr.min.x + 6.0, nr.center().y), Align2::LEFT_CENTER, self.tr("New Room..."), FontId::proportional(12.0), WHITE);
            if nresp.clicked() {
                new_room = true;
            }
            p.rect_stroke(list, 0.0, Stroke::new(1.0_f32, th.dd_border), StrokeKind::Inside);
            if let Some((id, set)) = join {
                self.set_channel(&id, set);
                self.dropdown = false;
                self.net.send(json!({"m":"-ls"}));
            }
            if new_room {
                self.dropdown = false;
                self.net.send(json!({"m":"-ls"}));
                self.dialog = Some(Dialog::NewRoom { name: String::new(), visible: true });
            }
            if ctx.input(|i| i.pointer.primary_clicked()) {
                if let Some(q) = ctx.input(|i| i.pointer.interact_pos()) {
                    if !list.contains(q) && !room_r.contains(q) {
                        self.dropdown = false;
                        self.net.send(json!({"m":"-ls"}));
                    }
                }
            }
        }

        // ---------- cursors (painted last: above chat + bottom bar, below modals) ----------
        if !self.cfg.hide_cursors {
            for pt in ppl.iter() {
                if pt.id == self.me_id || self.hidden_cursors.contains(&pt.uid) || pt.vanished || (self.cfg.hide_bots && pt.is_bot()) {
                    continue;
                }
                let (cx, cy) = self.cursor_pos.get(&pt.id).copied().unwrap_or((pt.x, pt.y));
                if cx > 110.0 || cy > 110.0 {
                    continue;
                }
                let pos = pos2(cx / 100.0 * w - 2.0, cy / 100.0 * h - 2.0);
                p.image(
                    self.assets.cursor.id(),
                    Rect::from_min_size(pos, vec2(th.cursor_w, 24.0)),
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(th.cursor_w / 23.0, 24.0 / 30.0)),
                    WHITE,
                );
                let tag = if th.cursor_tags { pt.tag.as_ref() } else { None };
                let mut lx = pos.x + th.cursor_label_off.0;
                let ly = pos.y + th.cursor_label_off.1;
                let mut label_w = text_w(&p, &pt.name, 10.0) + 6.0;
                if let Some((t, _)) = tag {
                    label_w += text_w(&p, t, 10.0) + 8.0 + 5.0;
                }
                let r = Rect::from_min_size(pos2(lx, ly), vec2(label_w + 2.0, th.cursor_label_h));
                p.rect_filled(r, 2.0, th.cursor_label_bg.unwrap_or(pt.color));
                lx += 4.0;
                if let Some((t, c)) = tag {
                    let tw = text_w(&p, t, 10.0) + 8.0;
                    let br = Rect::from_min_size(pos2(lx - 2.0, r.center().y - 6.0), vec2(tw, 12.0));
                    p.rect_filled(br, 4.0, *c);
                    shadow_text(&p, br.center(), Align2::CENTER_CENTER, t, 10.0, WHITE);
                    lx += tw + 3.0;
                }
                shadow_text(&p, pos2(lx, r.center().y), Align2::LEFT_CENTER, &pt.name, 10.0, WHITE);
            }
        }

        // ---------- mouse position broadcast ----------
        if self.connected && self.last_mouse_send.elapsed() >= Duration::from_millis(50) {
            let (mx, my) = self.mouse_pct;
            if (mx - self.last_mouse.0).abs() > 0.1 || (my - self.last_mouse.1).abs() > 0.1 {
                self.last_mouse = (mx, my);
                self.last_mouse_send = std::time::Instant::now();
                self.net.send(json!({"m":"m","x":(mx * 100.0).round() / 100.0,"y":(my * 100.0).round() / 100.0}));
            }
        }
    }

    pub fn on_button(&mut self, id: &str) {
        match id {
            "new_room" => self.dialog = Some(Dialog::NewRoom { name: String::new(), visible: true }),
            "play_alone" => {
                let name = format!("Room{}", rand::random::<u64>() % 1_000_000_000_000);
                self.set_channel(&name, Some(json!({"visible": false})));
                self.notify(
                    "share",
                    &self.tr("Playing alone"),
                    "You are playing alone in a room by yourself. Anyone who knows the room name can join you.",
                    10000.0,
                );
            }
            "midi" => {
                self.popup = if self.popup == Popup::Midi { Popup::None } else { Popup::Midi };
                self.midi_ports = crate::midi::list_inputs();
                self.midi_out_ports = crate::midi::list_outputs();
            }
            "sound" => {
                self.popup = if self.popup == Popup::Sound { Popup::None } else { Popup::Sound };
                self.packs = crate::audio::list_packs(&self.cfg.sounds_dir);
                self.soundfonts = crate::audio::list_soundfonts(&self.cfg.sf2_dir);
            }
            "synth" => self.notify("synth", &self.tr("Synth"), "The synth isn't available in the native client yet.", 5000.0),
            "client" => self.dialog = Some(Dialog::ClientSettings),
            "account" => self.dialog = Some(Dialog::Account { token: self.cfg.token.clone().unwrap_or_default() }),
            "room_settings" => {
                if let Some(c) = &self.channel {
                    let col = |k: &str, d: &str| {
                        let c = parse_color(c.settings.get(k).and_then(|v| v.as_str()).unwrap_or(d));
                        [c.r(), c.g(), c.b()]
                    };
                    self.dialog = Some(Dialog::RoomSettings {
                        visible: c.settings.get("visible").and_then(|v| v.as_bool()).unwrap_or(true),
                        chat: c.chat_enabled(),
                        crownsolo: c.flag("crownsolo"),
                        nocussing: c.flag("no cussing"),
                        noindex: c.flag("noindex"),
                        allow_bots: c.settings.get("allowBots").and_then(|v| v.as_bool()).unwrap_or(true),
                        color: col("color", "#220022"),
                        color2: col("color2", "#000022"),
                        limit: c.limit().to_string(),
                    });
                }
            }
            "clear_chat" => self.net.send(json!({"m":"clearchat"})),
            "get_crown" => self.net.send(json!({"m":"chown","id":self.me_id})),
            "vanish" => {
                let v = self.me().map(|m| m.vanished).unwrap_or(false);
                self.net.send(json!({"m":"vanish","vanish":!v}));
            }
            "lang" => {
                let i = crate::i18n::LANGS.iter().position(|l| l.0 == self.cfg.language).unwrap_or(3);
                self.dialog = Some(Dialog::Language(i));
            }
            _ => {}
        }
    }
}

#[allow(dead_code)]
fn _unused(_: Out) {}
