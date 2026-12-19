use crate::theme::CanvasStyle;
use eframe::egui::{pos2, vec2, ColorImage, Key, Modifiers, Pos2, Rect};

pub struct KeyDef {
    pub name: String,
    pub base: String,
    pub octave: i32,
    pub sharp: bool,
    /// number of white keys before this key
    pub whites_before: usize,
    /// `PianoKey.spatial` from piano.ts: white-key slot for white keys, black-key slot (in white-key units) for sharps
    pub spatial: usize,
}

pub fn build_keys() -> Vec<KeyDef> {
    let mut v: Vec<(String, i32)> = vec![("a".into(), -1), ("as".into(), -1), ("b".into(), -1)];
    let bare = ["c", "cs", "d", "ds", "e", "f", "fs", "g", "gs", "a", "as", "b"];
    for oct in 0..7 {
        for n in bare {
            v.push((n.to_string(), oct));
        }
    }
    v.push(("c".into(), 7));
    let black_lut = [2usize, 1, 2, 1, 1];
    let (mut whites, mut black_spatial, mut black_it) = (0usize, 0usize, 0usize);
    v.into_iter()
        .map(|(b, o)| {
            let sharp = b.contains('s');
            let spatial = if sharp {
                let s = black_spatial;
                black_spatial += black_lut[black_it % 5];
                black_it += 1;
                s
            } else {
                whites
            };
            let k = KeyDef { name: format!("{b}{o}"), base: b, octave: o, sharp, whites_before: whites, spatial };
            if !sharp {
                whites += 1;
            }
            k
        })
        .collect()
}

/// "C4", "C#4" (renderer.ts: base letter + '#' + octave + 1)
pub fn display_name(k: &KeyDef) -> String {
    format!("{}{}{}", k.base[..1].to_uppercase(), if k.sharp { "#" } else { "" }, k.octave + 1)
}

pub fn flat_name(n: &str) -> String {
    n.replace("C#", "D♭").replace("D#", "E♭").replace("F#", "G♭").replace("G#", "A♭").replace("A#", "B♭")
}

/// `BASIC_PIANO_SCALES` from the web frontend's constants.ts (same order as the settings dropdown).
pub const SCALES: &[(&str, &[&str])] = &[
    ("Notes in C Major", &["C", "D", "E", "F", "G", "A", "B", "C"]),
    ("Notes in D Major", &["D", "E", "G♭", "G", "A", "B", "D♭", "D"]),
    ("Notes in E Major", &["E", "G♭", "A♭", "A", "B", "D♭", "E♭", "E"]),
    ("Notes in F Major", &["F", "G", "A", "B♭", "C", "D", "E", "F"]),
    ("Notes in G Major", &["G", "A", "B", "C", "D", "E", "G♭", "G"]),
    ("Notes in A Major", &["A", "B", "D♭", "D", "E", "G♭", "A♭", "A"]),
    ("Notes in B Major", &["B", "D♭", "E♭", "E", "G♭", "A♭", "B♭", "B"]),
    ("Notes in C# / Db Major", &["D♭", "E♭", "F", "G♭", "A♭", "B♭", "C", "D♭"]),
    ("Notes in D# / Eb Major", &["E♭", "F", "G", "A♭", "B♭", "C", "D", "E♭"]),
    ("Notes in F# / Gb Major", &["G♭", "A♭", "B♭", "B", "D♭", "E♭", "F", "G♭"]),
    ("Notes in G# / Ab Major", &["A♭", "B♭", "C", "D♭", "E♭", "F", "G", "A♭"]),
    ("Notes in A# / Bb Major", &["B♭", "C", "D", "E♭", "F", "G", "A", "B♭"]),
    ("Notes in A Minor", &["A", "B", "C", "D", "E", "F", "G", "A"]),
    ("Notes in A# / Bb Minor", &["B♭", "C", "D♭", "E♭", "F", "G♭", "A♭", "B♭"]),
    ("Notes in B Minor", &["B", "D♭", "D", "E", "G♭", "G", "A", "B"]),
    ("Notes in C Minor", &["C", "D", "E♭", "F", "G", "A♭", "B♭", "C"]),
    ("Notes in C# / Db Minor", &["D♭", "E♭", "E", "G♭", "A♭", "A", "B", "D♭"]),
    ("Notes in D Minor", &["D", "E", "F", "G", "A", "B♭", "C", "D"]),
    ("Notes in D# / Eb Minor", &["E♭", "F", "G♭", "A♭", "B♭", "B", "D♭", "E♭"]),
    ("Notes in E Minor", &["E", "G♭", "G", "A", "B", "C", "D", "E"]),
    ("Notes in F Minor", &["F", "G", "A♭", "B♭", "C", "D♭", "E♭", "F"]),
    ("Notes in F# / Gb Minor", &["G♭", "A♭", "A", "B", "D♭", "D", "E", "G♭"]),
    ("Notes in G Minor", &["G", "A", "B♭", "C", "D", "E♭", "F", "G"]),
    ("Notes in G# / Ab Minor", &["A♭", "B♭", "B", "D♭", "E♭", "E", "G♭", "A♭"]),
];

/// Geometry of the web canvas renderer (renderer.ts `resize`). All `*_dev` / key values are in
/// *device pixels* relative to the canvas, exactly like the browser's canvas; `canvas` is in egui points.
pub struct Geom {
    pub ppp: f32,
    pub canvas: Rect,
    pub ww: f32,
    pub wh: f32,
    pub bw: f32,
    pub bh: f32,
    pub boff: f32,
    pub km: f32,
    /// (x offset in key, y, w, h) of blips
    pub white_blip: (f32, f32, f32, f32),
    pub black_blip: (f32, f32, f32, f32),
    /// key rects, device px relative to the canvas
    pub rects: Vec<Rect>,
    /// flat (mppnet-experimental) canvas: different black key / blip sizes and a `h + 1` blip pitch
    pub flat: bool,
}

impl Geom {
    /// canvas-relative device px -> screen points
    pub fn pt(&self, x: f32, y: f32) -> Pos2 {
        self.canvas.min + vec2(x, y) / self.ppp
    }
    pub fn rect_pts(&self, r: Rect) -> Rect {
        Rect::from_min_max(self.pt(r.min.x, r.min.y), self.pt(r.max.x, r.max.y))
    }
}

/// `screen` is the whole window in points (the CSS viewport), `ppp` = devicePixelRatio.
///
/// CSS: `#piano { width: 95%; padding-left: 1%; margin: auto }` (content-box) and the renderer sets
/// `height = floor(width * 0.2)` and `margin-top = floor(innerHeight / 2 - height / 2)`.
pub fn geometry(keys: &[KeyDef], screen: Rect, ppp: f32, style: CanvasStyle) -> Geom {
    let flat = style == CanvasStyle::Flat;
    let (sw, sh) = (screen.width(), screen.height());
    // clientWidth (integer) - paddingLeft - paddingRight
    let client = (sw * 0.96).round();
    let width_css = client - sw * 0.01;
    let height_css = (width_css * 0.2).floor();
    let mut width = width_css * ppp;
    let mut height = height_css * ppp;
    if width < 52.0 * 2.0 {
        width = 52.0 * 2.0;
    }
    if height < width * 0.2 {
        height = (width * 0.2).floor();
    }
    let ww = (width / 52.0).floor();
    let wh = (height * 0.9).floor();
    let bh = (height * 0.5).floor();
    let (bw, white_blip, black_blip);
    if flat {
        // mppnet-experimental renderer.ts resize()
        bw = (ww * 0.75).floor() - 1.0;
        let wbw = (ww - 3.0).floor();
        let wbh = (wbw * 0.7).floor();
        white_blip = (((ww - wbw) / 2.0).floor(), (wh - wbh - 1.0).floor(), wbw, wbh);
        let bbw = (bw - 2.0).floor();
        let bbh = (bbw * 0.7).floor();
        black_blip = (((bw - bbw) / 2.0).floor(), (bh - bbh - 1.0).floor(), bbw, bbh);
    } else {
        bw = (ww * 0.75).floor();
        let wbw = (ww * 0.7).floor();
        let wbh = (wbw * 0.8).floor();
        white_blip = (((ww - wbw) / 2.0).floor(), (wh - wbh * 1.2).floor(), wbw, wbh);
        let bbw = (bw * 0.7).floor();
        let bbh = (bbw * 0.8).floor();
        black_blip = (((bw - bbw) / 2.0).floor(), (bh - bbh * 1.2).floor(), bbw, bbh);
    }
    let boff = (ww - bw / 2.0).floor();
    let km = (wh * 0.015).floor();

    let rects = keys
        .iter()
        .map(|k| {
            if k.sharp {
                Rect::from_min_size(pos2(boff + ww * k.spatial as f32, 0.0), vec2(bw, bh))
            } else {
                Rect::from_min_size(pos2(ww * k.spatial as f32, 0.0), vec2(ww, wh))
            }
        })
        .collect();

    // canvas top-left: margin-left (2%) + padding-left (1%), snapped to a device pixel like the browser does
    let x = ((sw * 0.03) * ppp).round() / ppp + screen.min.x;
    let y = (sh / 2.0 - height_css / 2.0).floor() + screen.min.y;
    Geom {
        ppp,
        canvas: Rect::from_min_size(pos2(x, y), vec2(width / ppp, height / ppp)),
        ww,
        wh,
        bw,
        bh,
        boff,
        km,
        white_blip,
        black_blip,
        rects,
        flat,
    }
}

/// Returns (key index, velocity) – black keys have priority, like the original getHit().
pub fn hit(keys: &[KeyDef], g: &Geom, p: Pos2) -> Option<(usize, f32)> {
    let d = ((p - g.canvas.min) * g.ppp).to_pos2();
    for sharp in [true, false] {
        for (i, k) in keys.iter().enumerate() {
            if k.sharp == sharp && g.rects[i].contains(d) {
                let hgt = if sharp { g.bh } else { g.wh };
                let v = ((d.y / hgt) + 0.25) * super::model::DEFAULT_VELOCITY;
                return Some((i, v.min(1.0)));
            }
        }
    }
    None
}

type Stops = &'static [(f32, [f32; 3])];

fn grad(stops: Stops, t: f32) -> [f32; 3] {
    if t <= stops[0].0 {
        return stops[0].1;
    }
    for w in stops.windows(2) {
        let ((t0, a), (t1, b)) = (w[0], w[1]);
        if t <= t1 {
            let f = (t - t0) / (t1 - t0);
            return [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f];
        }
    }
    stops[stops.len() - 1].1
}

/// Coverage of a rounded rect [0,w]x[0,h] with radius r at pixel centre (px,py).
fn rr_cov(px: f32, py: f32, w: f32, h: f32, r: f32) -> f32 {
    let r = r.min(w / 2.0).min(h / 2.0);
    let cx = (px - w / 2.0).abs() - (w / 2.0 - r);
    let cy = (py - h / 2.0).abs() - (h / 2.0 - r);
    let sd = (cx.max(0.0).powi(2) + cy.max(0.0).powi(2)).sqrt() + cx.max(cy).min(0.0) - r;
    (0.5 - sd).clamp(0.0, 1.0)
}

/// What renderer.ts `prerenderKeys` paints: a round-joined stroke (`stroke_w` wide, so the outer corner radius is
/// stroke_w/2) overdrawn by a vertical-gradient fill inset by 2px.
fn key_image(w: usize, h: usize, stroke: [f32; 3], stroke_w: f32, stops: Stops) -> ColorImage {
    let mut px = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let inside = x >= 2 && x + 2 < w && y >= 2 && y + 2 < h;
            let (c, a) = if inside {
                (grad(stops, (y as f32 + 0.5) / h as f32), 1.0)
            } else {
                (stroke, rr_cov(x as f32 + 0.5, y as f32 + 0.5, w as f32, h as f32, stroke_w / 2.0))
            };
            for ch in c {
                px.push((ch * a * 255.0).round() as u8);
            }
            px.push((a * 255.0).round() as u8);
        }
    }
    ColorImage::from_rgba_premultiplied([w, h], &px)
}

/// (white key image, black key image) – premultiplied RGBA, one texel per device pixel.
pub fn key_images(ww: usize, wh: usize, bw: usize, bh: usize) -> (ColorImage, ColorImage) {
    const WHITE: Stops = &[(0.0, [0.9333, 0.9333, 0.9333]), (0.75, [1.0, 1.0, 1.0]), (1.0, [0.8549, 0.8314, 0.8314])];
    const BLACK: Stops = &[(0.0, [0.0, 0.0, 0.0]), (1.0, [0.2667, 0.2667, 0.2667])];
    (
        key_image(ww.max(1), wh.max(1), [0.0, 0.0, 0.0], 10.0, WHITE),
        key_image(bw.max(1), bh.max(1), [0.1333, 0.1333, 0.1333], 8.0, BLACK),
    )
}

/// MPP keyboard layout (note base, octave offset), from keyboard.ts.
pub fn layout(key: Key) -> Option<(&'static str, i32)> {
    use Key::*;
    Some(match key {
        A => ("gs", 0), Z => ("a", 0), S => ("as", 0), X => ("b", 0),
        C => ("c", 1), F => ("cs", 1), V => ("d", 1), G => ("ds", 1), B => ("e", 1),
        N => ("f", 1), J => ("fs", 1), M => ("g", 1), K => ("gs", 1), Comma => ("a", 1),
        L => ("as", 1), Period => ("b", 1), Slash => ("c", 2), Quote => ("cs", 2),
        Num1 => ("gs", 1), Q => ("a", 1), Num2 => ("as", 1), W => ("b", 1), E => ("c", 2),
        Num4 => ("cs", 2), R => ("d", 2), Num5 => ("ds", 2), T => ("e", 2), Y => ("f", 2),
        Num7 => ("fs", 2), U => ("g", 2), Num8 => ("gs", 2), I => ("a", 2), Num9 => ("as", 2),
        O => ("b", 2), P => ("c", 3), Minus => ("cs", 3), OpenBracket => ("d", 3),
        Equals => ("ds", 3), CloseBracket => ("e", 3),
        _ => return None,
    })
}

/// Resolve a computer-keyboard key to a piano key index (octave modifiers + transpose).
pub fn key_to_index(keys: &[KeyDef], key: Key, m: Modifiers, transpose: i32) -> Option<usize> {
    let (base, off) = layout(key)?;
    let mut octave = 1 + off;
    if m.shift && m.alt {
        return None;
    } else if m.shift {
        octave += 1;
    } else if m.ctrl || m.command {
        octave -= 1;
    } else if m.alt {
        octave += 2;
    }
    let name = format!("{base}{octave}");
    let idx = keys.iter().position(|k| k.name == name)? as i32 + transpose;
    if idx >= 0 && (idx as usize) < keys.len() { Some(idx as usize) } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn eighty_eight_keys_52_whites() {
        let k = build_keys();
        assert_eq!(k.len(), 88);
        assert_eq!(k.iter().filter(|k| !k.sharp).count(), 52);
        assert_eq!(k[0].name, "a-1");
        assert_eq!(k[87].name, "c7");
    }
    #[test]
    fn spatial_matches_web_lut() {
        let k = build_keys();
        let by = |n: &str| k.iter().find(|k| k.name == n).unwrap().spatial;
        assert_eq!((by("as-1"), by("cs0"), by("ds0"), by("fs0"), by("gs0"), by("as0"), by("cs1")), (0, 2, 3, 5, 6, 7, 9));
        assert_eq!((by("a-1"), by("c0"), by("c7")), (0, 2, 51));
    }
    #[test]
    fn geometry_1080p_matches_canvas_math() {
        let k = build_keys();
        let g = geometry(&k, Rect::from_min_size(pos2(0.0, 0.0), vec2(1920.0, 1080.0)), 1.0, CanvasStyle::Gradient);
        assert_eq!((g.ww, g.wh, g.bw, g.bh, g.km), (35.0, 327.0, 26.0, 182.0, 4.0));
        assert_eq!(g.canvas.min, pos2(58.0, 358.0));
        // the first black key sits half a key-width left of the white-key boundary
        assert_eq!(g.rects[1].min.x, g.boff);
    }
    #[test]
    fn flat_geometry_matches_experimental_renderer() {
        let k = build_keys();
        let g = geometry(&k, Rect::from_min_size(pos2(0.0, 0.0), vec2(1920.0, 1080.0)), 1.0, CanvasStyle::Flat);
        // ww 35 -> blackKeyWidth floor(35*.75)-1 = 25, offset floor(35 - 12.5) = 22
        assert_eq!((g.ww, g.bw, g.boff), (35.0, 25.0, 22.0));
        // white blip: 32 wide, floor(32*.7) = 22 high, y = wh - 22 - 1
        assert_eq!(g.white_blip, (1.0, 304.0, 32.0, 22.0));
        assert_eq!(g.black_blip.2, 23.0);
    }
    #[test]
    fn hit_prefers_black_and_gives_velocity() {
        let k = build_keys();
        let g = geometry(&k, Rect::from_min_size(pos2(0.0, 0.0), vec2(1920.0, 1080.0)), 1.0, CanvasStyle::Gradient);
        let (i, v) = hit(&k, &g, g.pt(g.boff + 5.0, 10.0)).unwrap();
        assert_eq!(k[i].name, "as-1");
        assert!(v > 0.12 && v < 0.2);
        assert!(hit(&k, &g, g.pt(-5.0, 10.0)).is_none());
    }
    #[test]
    fn key_images_have_border_and_gradient() {
        let (w, b) = key_images(35, 327, 26, 182);
        assert_eq!(w.size, [35, 327]);
        assert_eq!(w.pixels[(100 * 35 + 17) as usize].r(), w.pixels[(100 * 35 + 17) as usize].g());
        assert_eq!(w.pixels[(100 * 35) as usize].a(), 255); // black border column
        assert_eq!(w.pixels[(100 * 35) as usize].r(), 0);
        assert_eq!(w.pixels[0].a() < 255, true); // rounded corner
        assert_eq!(b.size, [26, 182]);
    }
    #[test]
    fn keyboard_z_is_a1() {
        let k = build_keys();
        let i = key_to_index(&k, Key::Z, Modifiers::NONE, 0).unwrap();
        assert_eq!(k[i].name, "a1");
    }
}
