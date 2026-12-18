//! Colour emoji via Twemoji (https://github.com/jdecked/twemoji, graphics CC-BY 4.0, see assets/twemoji/LICENSE-GRAPHICS.txt).
//!
//! egui can't draw colour emoji, so emoji sequences are cut out of the text and drawn as small images instead.
//! PNGs live in `assets/twemoji/<codepoints>.png` and are decoded lazily (once per emoji) into textures.
use eframe::egui::{self, Align2, Color32, Context, FontId, Painter, Pos2, Rect, TextureHandle, TextureId, TextureOptions, vec2};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

#[derive(Debug, PartialEq)]
pub enum Seg<'a> {
    Text(&'a str),
    Emoji(&'a str),
}

fn is_ri(c: char) -> bool {
    ('\u{1F1E6}'..='\u{1F1FF}').contains(&c)
}

fn is_skin_tone(c: char) -> bool {
    ('\u{1F3FB}'..='\u{1F3FF}').contains(&c)
}

/// Characters that can start an emoji. Deliberately generous: a sequence without a Twemoji file is drawn as text.
fn is_base(c: char) -> bool {
    let u = c as u32;
    if is_ri(c) {
        return false;
    }
    matches!(u,
        0x203C | 0x2049 | 0x2122 | 0x2139 | 0x2194..=0x2199 | 0x21A9 | 0x21AA | 0x231A | 0x231B | 0x2328 | 0x23CF
        | 0x23E9..=0x23F3 | 0x23F8..=0x23FA | 0x24C2 | 0x25AA | 0x25AB | 0x25B6 | 0x25C0 | 0x25FB..=0x25FE
        | 0x2600..=0x27BF | 0x2934 | 0x2935 | 0x2B05..=0x2B07 | 0x2B1B | 0x2B1C | 0x2B50 | 0x2B55 | 0x3030 | 0x303D
        | 0x3297 | 0x3299 | 0x1F000..=0x1F0FF | 0x1F170..=0x1F251 | 0x1F300..=0x1FAFF)
}

/// Byte length of the emoji sequence at the start of `s`, if there is one.
fn emoji_len(s: &str) -> Option<usize> {
    let mut it = s.char_indices().peekable();
    let (_, c0) = it.next()?;
    let mut end = c0.len_utf8();
    // flags
    if is_ri(c0) {
        let (i1, c1) = it.next()?;
        return if is_ri(c1) { Some(i1 + c1.len_utf8()) } else { None };
    }
    // keycaps: 1️⃣ #️⃣ *️⃣
    if matches!(c0, '0'..='9' | '#' | '*') {
        let mut n = it.next()?;
        if n.1 == '\u{FE0F}' {
            n = it.next()?;
        }
        return if n.1 == '\u{20E3}' { Some(n.0 + 3) } else { None };
    }
    // © and ® are only emoji with an explicit emoji variation selector
    let needs_vs = matches!(c0, '\u{A9}' | '\u{AE}');
    if !needs_vs && !is_base(c0) {
        return None;
    }
    let mut vs_seen = false;
    loop {
        match it.peek().copied() {
            Some((i, '\u{FE0F}')) => {
                vs_seen = true;
                end = i + 3;
                it.next();
            }
            Some((i, c)) if is_skin_tone(c) => {
                end = i + c.len_utf8();
                it.next();
            }
            Some((i, c)) if ('\u{E0020}'..='\u{E007F}').contains(&c) => {
                end = i + c.len_utf8();
                it.next();
            }
            Some((_, '\u{200D}')) => {
                let mut look = it.clone();
                look.next();
                match look.peek().copied() {
                    Some((_, c)) if is_base(c) => {
                        it.next(); // ZWJ
                        let (j, cc) = it.next().unwrap();
                        end = j + cc.len_utf8();
                    }
                    _ => break,
                }
            }
            _ => break,
        }
    }
    if needs_vs && !vs_seen {
        return None;
    }
    Some(end)
}

/// Split text into plain runs and emoji sequences.
pub fn segments(s: &str) -> Vec<Seg<'_>> {
    let mut v = vec![];
    let (mut start, mut i) = (0, 0);
    while i < s.len() {
        let c = s[i..].chars().next().unwrap();
        if let Some(n) = emoji_len(&s[i..]) {
            if start < i {
                v.push(Seg::Text(&s[start..i]));
            }
            v.push(Seg::Emoji(&s[i..i + n]));
            i += n;
            start = i;
        } else {
            i += c.len_utf8();
        }
    }
    if start < s.len() {
        v.push(Seg::Text(&s[start..]));
    }
    v
}

pub fn has_emoji(s: &str) -> bool {
    segments(s).iter().any(|g| matches!(g, Seg::Emoji(_)))
}

/// Twemoji file stem candidates: FE0F is stripped unless the sequence has a ZWJ (twemoji's own rule), with the
/// other form as a fallback.
fn stems(seq: &str) -> Vec<String> {
    let join = |skip_vs: bool| {
        seq.chars()
            .filter(|c| !(skip_vs && *c == '\u{FE0F}'))
            .map(|c| format!("{:x}", c as u32))
            .collect::<Vec<_>>()
            .join("-")
    };
    let (full, stripped) = (join(false), join(true));
    let first_full = seq.contains('\u{200D}');
    let mut v = if first_full { vec![full.clone(), stripped.clone()] } else { vec![stripped, full.clone()] };
    v.dedup();
    v
}

fn dir() -> Option<&'static PathBuf> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        let mut c = vec![PathBuf::from("assets/twemoji")];
        if let Ok(exe) = std::env::current_exe() {
            if let Some(d) = exe.parent() {
                c.push(d.join("assets/twemoji"));
            }
        }
        c.push(PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/twemoji")));
        c.into_iter().find(|p| p.is_dir())
    })
    .as_ref()
}

fn path_for(seq: &str) -> Option<PathBuf> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<PathBuf>>>> = OnceLock::new();
    let mut m = CACHE.get_or_init(Default::default).lock().ok()?;
    if let Some(r) = m.get(seq) {
        return r.clone();
    }
    let found = dir().and_then(|d| stems(seq).into_iter().map(|s| d.join(format!("{s}.png"))).find(|p| p.is_file()));
    m.insert(seq.to_string(), found.clone());
    found
}

/// Is there a Twemoji image for this sequence?
pub fn available(seq: &str) -> bool {
    path_for(seq).is_some()
}

/// Texture for an emoji (decoded + downscaled to 36px on first use).
pub fn texture(ctx: &Context, seq: &str) -> Option<TextureId> {
    static TEX: OnceLock<Mutex<HashMap<String, Option<TextureHandle>>>> = OnceLock::new();
    let mut m = TEX.get_or_init(Default::default).lock().ok()?;
    if let Some(t) = m.get(seq) {
        return t.as_ref().map(|t| t.id());
    }
    let handle = path_for(seq).and_then(|p| std::fs::read(p).ok()).and_then(|b| image::load_from_memory(&b).ok()).map(|img| {
        let small = image::imageops::resize(&img.to_rgba8(), 36, 36, image::imageops::FilterType::Lanczos3);
        let ci = egui::ColorImage::from_rgba_unmultiplied([36, 36], small.as_raw());
        ctx.load_texture(format!("twemoji-{seq}"), ci, TextureOptions::LINEAR)
    });
    let id = handle.as_ref().map(|h| h.id());
    m.insert(seq.to_string(), handle);
    id
}

/// Edge length an emoji gets next to text of this font size.
pub fn side(font_size: f32) -> f32 {
    (font_size * 1.2).round().max(8.0)
}

fn draw(p: &Painter, id: TextureId, center: Pos2, side: f32, tint: Color32) {
    let r = Rect::from_center_size(center, vec2(side, side));
    p.image(id, r, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), tint);
}

/// Width of `text` when drawn by [`text`].
pub fn width(p: &Painter, text: &str, font: &FontId) -> f32 {
    if !has_emoji(text) {
        return p.layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE).size().x;
    }
    let mut w = 0.0;
    for s in segments(text) {
        w += match s {
            Seg::Emoji(e) if available(e) => side(font.size) + 1.0,
            Seg::Emoji(t) | Seg::Text(t) => p.layout_no_wrap(t.to_string(), font.clone(), Color32::WHITE).size().x,
        };
    }
    w
}

/// Like `Painter::text` (single line) but emoji are drawn as Twemoji images. Returns the occupied rect.
pub fn text(p: &Painter, pos: Pos2, anchor: Align2, text: &str, font: FontId, color: Color32) -> Rect {
    text_tinted(p, pos, anchor, text, font, color, Color32::from_white_alpha(color.a()))
}

/// [`text`] with an explicit tint for the emoji images (used for the CSS text-shadow copy, which is dark).
pub fn text_tinted(p: &Painter, pos: Pos2, anchor: Align2, text: &str, font: FontId, color: Color32, emoji_tint: Color32) -> Rect {
    if !has_emoji(text) {
        return p.text(pos, anchor, text, font, color);
    }
    enum Item {
        T(std::sync::Arc<egui::Galley>),
        E(TextureId),
    }
    let sd = side(font.size);
    let mut items = vec![];
    let mut total = 0.0;
    for s in segments(text) {
        match s {
            Seg::Emoji(e) if texture(p.ctx(), e).is_some() => {
                items.push((Item::E(texture(p.ctx(), e).unwrap()), sd + 1.0));
                total += sd + 1.0;
            }
            Seg::Emoji(t) | Seg::Text(t) => {
                let g = p.layout_no_wrap(t.to_string(), font.clone(), color);
                let w = g.size().x;
                items.push((Item::T(g), w));
                total += w;
            }
        }
    }
    let h = p.fonts(|f| f.row_height(&font)).max(sd);
    let rect = anchor.anchor_size(pos, vec2(total, h));
    let mut x = rect.min.x;
    for (it, w) in items {
        match it {
            Item::T(g) => {
                let y = rect.center().y - g.size().y / 2.0;
                p.galley(egui::pos2(x, y), g, color);
            }
            Item::E(id) => draw(p, id, egui::pos2(x + sd / 2.0, rect.center().y + 0.5), sd, emoji_tint),
        }
        x += w;
    }
    rect
}

/// Draw the emoji of a laid-out chat line. The galley holds invisible runs of spaces at the sections listed in
/// `map` (section index -> emoji sequence); each run is replaced by the image, vertically sitting on the baseline.
pub fn overlay(p: &Painter, origin: Pos2, galley: &egui::Galley, map: &HashMap<u32, String>, font_size: f32, alpha: u8) {
    if map.is_empty() {
        return;
    }
    let sd = side(font_size);
    for row in &galley.rows {
        let mut k = 0;
        while k < row.glyphs.len() {
            let g = &row.glyphs[k];
            let Some(seq) = map.get(&g.section_index) else {
                k += 1;
                continue;
            };
            let (mut w, mut j) = (0.0, k);
            while j < row.glyphs.len() && row.glyphs[j].section_index == g.section_index {
                w += row.glyphs[j].advance_width;
                j += 1;
            }
            if let Some(id) = texture(p.ctx(), seq) {
                let cx = origin.x + g.pos.x + w / 2.0;
                let cy = origin.y + g.pos.y - sd * 0.82 + sd / 2.0;
                draw(p, id, egui::pos2(cx, cy), sd, Color32::from_white_alpha(alpha));
            }
            k = j;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn emoji_of(s: &str) -> Vec<&str> {
        segments(s).into_iter().filter_map(|g| if let Seg::Emoji(e) = g { Some(e) } else { None }).collect()
    }

    #[test]
    fn splits_text_and_emoji() {
        assert_eq!(segments("hi 😀!"), vec![Seg::Text("hi "), Seg::Emoji("😀"), Seg::Text("!")]);
        assert_eq!(segments("plain"), vec![Seg::Text("plain")]);
    }

    #[test]
    fn sequences_stay_in_one_piece() {
        assert_eq!(emoji_of("👨‍👩‍👧"), vec!["👨‍👩‍👧"]); // ZWJ family
        assert_eq!(emoji_of("🇧🇷"), vec!["🇧🇷"]); // flag
        assert_eq!(emoji_of("👍🏽"), vec!["👍🏽"]); // skin tone
        assert_eq!(emoji_of("❤️"), vec!["❤️"]); // variation selector
        assert_eq!(emoji_of("1️⃣"), vec!["1️⃣"]); // keycap
        assert_eq!(emoji_of("🏴󠁧󠁢󠁥󠁮󠁧󠁿"), vec!["🏴󠁧󠁢󠁥󠁮󠁧󠁿"]); // tag sequence
        assert_eq!(emoji_of("😀😀"), vec!["😀", "😀"]);
    }

    #[test]
    fn ordinary_characters_are_not_emoji() {
        assert!(emoji_of("a1 #2 *3 (c) © ® 5").is_empty());
        assert_eq!(emoji_of("©️"), vec!["©️"]);
        assert!(emoji_of("🇧").is_empty()); // lone regional indicator
    }

    #[test]
    fn file_stems_follow_twemoji_naming() {
        assert_eq!(stems("❤️"), vec!["2764", "2764-fe0f"]);
        assert_eq!(stems("😀"), vec!["1f600"]);
        assert_eq!(stems("🏳️‍🌈")[0], "1f3f3-fe0f-200d-1f308");
        assert_eq!(stems("1️⃣")[0], "31-20e3");
    }

    #[test]
    fn bundled_images_cover_common_emoji() {
        for e in ["😀", "❤️", "👍🏽", "🇧🇷", "👨‍👩‍👧", "🏳️‍🌈", "1️⃣", "🎹", "🎵", "©️"] {
            assert!(available(e), "missing twemoji png for {e}");
        }
    }
}
