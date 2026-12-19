//! Backdrop blur for modal dialogs (NextFrontend). egui has no built-in blur, so a paint callback copies what has been
//! drawn so far (everything below the modal backdrop, since callbacks run in paint order) into a texture, blurs it at
//! half the resolution (one horizontal and one vertical gaussian pass, about 6px radius) and draws it back over the window. If the shaders
//! don't compile or the GLSL version is too old, the backdrop stays unblurred.
use eframe::egui_glow::{self, ShaderVersion};
use eframe::{egui, glow};
use glow::HasContext as _;
use std::sync::{Arc, Mutex};

/// blur strength multiplier (1.0 is roughly a 6px radius)
const STRENGTH: f32 = 1.0;

const VERT: &str = "
out vec2 v_uv;
void main() {
    vec2 pos = vec2(float(gl_VertexID == 1) * 4.0 - 1.0, float(gl_VertexID == 2) * 4.0 - 1.0);
    v_uv = pos * 0.5 + 0.5;
    gl_Position = vec4(pos, 0.0, 1.0);
}";

// 9-tap gaussian using 5 bilinear fetches
const FRAG: &str = "
in vec2 v_uv;
out vec4 o_color;
uniform sampler2D u_tex;
uniform vec2 u_dir;
void main() {
    vec4 c = texture(u_tex, v_uv) * 0.2270270270;
    c += texture(u_tex, v_uv + u_dir * 1.3846153846) * 0.3162162162;
    c += texture(u_tex, v_uv - u_dir * 1.3846153846) * 0.3162162162;
    c += texture(u_tex, v_uv + u_dir * 3.2307692308) * 0.0702702703;
    c += texture(u_tex, v_uv - u_dir * 3.2307692308) * 0.0702702703;
    o_color = vec4(c.rgb, 1.0);
}";

struct Gl {
    prog: glow::Program,
    vao: glow::VertexArray,
    fbo: glow::Framebuffer,
    full: glow::Texture,
    a: glow::Texture,
    b: glow::Texture,
    u_tex: Option<glow::UniformLocation>,
    u_dir: Option<glow::UniformLocation>,
    small: (i32, i32),
}

enum State {
    Uninit,
    Ready(Gl),
    Failed,
}

#[derive(Clone)]
pub struct BlurHandle(Arc<Mutex<State>>);

impl Default for BlurHandle {
    fn default() -> Self {
        BlurHandle(Arc::new(Mutex::new(State::Uninit)))
    }
}

unsafe fn make_tex(gl: &glow::Context) -> Result<glow::Texture, String> {
    unsafe {
        let t = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(t));
        for (p, v) in [
            (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
            (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, p, v as i32);
        }
        Ok(t)
    }
}

unsafe fn init(gl: &glow::Context) -> Result<Gl, String> {
    let header = match ShaderVersion::get(gl) {
        ShaderVersion::Gl140 => "#version 140\n",
        ShaderVersion::Es300 => "#version 300 es\nprecision highp float;\n",
        v => return Err(format!("GLSL {v:?} is too old for the blur shader")),
    };
    unsafe {
        let compile = |ty: u32, body: &str| -> Result<glow::Shader, String> {
            let s = gl.create_shader(ty)?;
            gl.shader_source(s, &format!("{header}{body}"));
            gl.compile_shader(s);
            if gl.get_shader_compile_status(s) {
                Ok(s)
            } else {
                Err(gl.get_shader_info_log(s))
            }
        };
        let vs = compile(glow::VERTEX_SHADER, VERT)?;
        let fs = compile(glow::FRAGMENT_SHADER, FRAG)?;
        let prog = gl.create_program()?;
        gl.attach_shader(prog, vs);
        gl.attach_shader(prog, fs);
        gl.link_program(prog);
        if !gl.get_program_link_status(prog) {
            return Err(gl.get_program_info_log(prog));
        }
        gl.detach_shader(prog, vs);
        gl.detach_shader(prog, fs);
        gl.delete_shader(vs);
        gl.delete_shader(fs);
        Ok(Gl {
            prog,
            vao: gl.create_vertex_array()?,
            fbo: gl.create_framebuffer()?,
            full: make_tex(gl)?,
            a: make_tex(gl)?,
            b: make_tex(gl)?,
            u_tex: gl.get_uniform_location(prog, "u_tex"),
            u_dir: gl.get_uniform_location(prog, "u_dir"),
            small: (0, 0),
        })
    }
}

pub fn shape(ctx: &egui::Context, rect: egui::Rect) -> egui::Shape {
    let handle = ctx.data_mut(|d| d.get_temp_mut_or_insert_with(egui::Id::new("blur_handle"), BlurHandle::default).clone());
    egui::Shape::Callback(egui::PaintCallback {
        rect,
        callback: Arc::new(egui_glow::CallbackFn::new(move |info, painter| paint(&handle, &info, painter))),
    })
}

fn paint(handle: &BlurHandle, info: &egui::PaintCallbackInfo, painter: &egui_glow::Painter) {
    let gl: &glow::Context = painter.gl().as_ref();
    let vp = info.viewport_in_pixels();
    let (w, h) = (vp.width_px, vp.height_px);
    if w < 16 || h < 16 {
        return;
    }
    let Ok(mut st) = handle.0.lock() else { return };
    if matches!(*st, State::Uninit) {
        *st = match unsafe { init(gl) } {
            Ok(g) => State::Ready(g),
            Err(e) => {
                crate::logw!("blur: disabled ({e})");
                State::Failed
            }
        };
    }
    let State::Ready(g) = &mut *st else { return };
    unsafe {
        gl.disable(glow::SCISSOR_TEST);
        gl.disable(glow::BLEND);
        gl.active_texture(glow::TEXTURE0);

        // grab everything drawn so far
        gl.bind_texture(glow::TEXTURE_2D, Some(g.full));
        gl.copy_tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA, vp.left_px, vp.from_bottom_px, w, h, 0);

        let (sw, sh) = ((w / 2).max(1), (h / 2).max(1));
        if g.small != (sw, sh) {
            for t in [g.a, g.b] {
                gl.bind_texture(glow::TEXTURE_2D, Some(t));
                gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA as i32, sw, sh, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
            }
            g.small = (sw, sh);
        }

        gl.use_program(Some(g.prog));
        gl.bind_vertex_array(Some(g.vao));
        gl.uniform_1_i32(g.u_tex.as_ref(), 0);

        let mut pass = |src: glow::Texture, dst: Option<glow::Texture>, dir: (f32, f32), viewport: (i32, i32, i32, i32)| {
            gl.bind_framebuffer(glow::FRAMEBUFFER, if dst.is_some() { Some(g.fbo) } else { painter.intermediate_fbo() });
            if let Some(d) = dst {
                gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(d), 0);
            }
            gl.viewport(viewport.0, viewport.1, viewport.2, viewport.3);
            gl.bind_texture(glow::TEXTURE_2D, Some(src));
            gl.uniform_2_f32(g.u_dir.as_ref(), dir.0, dir.1);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
        };
        // taps are spaced `STRENGTH` half-resolution texels apart: raise it for a stronger blur
        let (fw, sh_f) = (w as f32, sh as f32);
        let small = (0, 0, sw, sh);
        pass(g.full, Some(g.a), (2.0 * STRENGTH / fw, 0.0), small);
        pass(g.a, Some(g.b), (0.0, STRENGTH / sh_f), small);
        pass(g.b, None, (0.0, 0.0), (vp.left_px, vp.from_bottom_px, w, h));

        gl.bind_vertex_array(None);
    }
}
