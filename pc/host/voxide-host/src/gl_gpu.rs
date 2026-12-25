//! PC-exclusive modern OpenGL renderer for the native port.
//!
//! The game still shares its renderer with the PS1 build (it emits the PS1
//! GPU command stream through `psx-io`), but in PC mode the host records those
//! primitives as float vertices and draws them with OpenGL 3.3 at the actual
//! window resolution. Texture pages and CLUTs are read straight out of PS1
//! VRAM in the fragment shader, so block/texture art is identical while the
//! rasterization model is the modern GPU one: floating-point vertices,
//! homogeneous perspective-correct UV interpolation, a high-resolution
//! framebuffer, and optional bilinear filtering. The faithful PS1 software
//! rasterizer remains available as the "PS1" renderer option.

use glow::HasContext;
use std::os::raw::c_void;
use voxide_ps1_gpu::pc::{PcDraw, PcState, PcVertex};

const VRAM_W: i32 = 1024;
const VRAM_H: i32 = 512;
const NATIVE_H: f32 = 240.0;

#[repr(C)]
#[derive(Clone, Copy)]
struct GlVertex {
    pos: [f32; 2],
    uv: [f32; 2],
    col: [f32; 3],
    w: f32,
}

struct Fbo {
    fb: glow::Framebuffer,
    tex: glow::Texture,
}

struct DrawUniforms {
    native: glow::UniformLocation,
    vram: glow::UniformLocation,
    tex: glow::UniformLocation,
    depth: glow::UniformLocation,
    page: glow::UniformLocation,
    clut: glow::UniformLocation,
    mask: glow::UniformLocation,
    off: glow::UniformLocation,
    raw: glow::UniformLocation,
    filter: glow::UniformLocation,
    pass: glow::UniformLocation,
}

struct PresentUniforms {
    tex: glow::UniformLocation,
    swizzle: glow::UniformLocation,
    flip: glow::UniformLocation,
    cutout: glow::UniformLocation,
}

pub struct PcGl {
    gl: glow::Context,
    vram_tex: glow::Texture,
    vram_uploaded: bool,
    draw_prog: glow::Program,
    draw_u: DrawUniforms,
    present_prog: glow::Program,
    present_u: PresentUniforms,
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    present_vao: glow::VertexArray,
    present_vbo: glow::Buffer,
    cursor_tex: glow::Texture,
    argb_tex: glow::Texture,
    argb_w: i32,
    argb_h: i32,
    fbos: [Option<Fbo>; 2],
    fbo_w: i32,
    fbo_h: i32,
    verts: Vec<GlVertex>,
}

const DRAW_VS: &str = r#"#version 330 core
layout(location=0) in vec2 a_pos;
layout(location=1) in vec2 a_uv;
layout(location=2) in vec3 a_color;
layout(location=3) in float a_w;
uniform vec2 u_native;
out vec2 v_uv;
out vec3 v_color;
void main() {
    vec2 ndc = vec2(a_pos.x / u_native.x * 2.0 - 1.0,
                    1.0 - a_pos.y / u_native.y * 2.0);
    gl_Position = vec4(ndc * a_w, 0.0, a_w);
    v_uv = a_uv;
    v_color = a_color;
}
"#;

const DRAW_FS: &str = r#"#version 330 core
in vec2 v_uv;
in vec3 v_color;
out vec4 FragColor;
uniform usampler2D u_vram;
uniform int u_tex;
uniform int u_depth;
uniform ivec2 u_page;
uniform ivec2 u_clut;
uniform ivec2 u_mask;
uniform ivec2 u_off;
uniform int u_raw;
uniform int u_filter;
uniform int u_pass;

uint vram_at(ivec2 p) {
    p &= ivec2(1023, 511);
    return texelFetch(u_vram, p, 0).r;
}

uint texel_color(int u, int v) {
    int uu = u & 255;
    int vv = v & 255;
    uu = (uu & ~u_mask.x) | (u_off.x & u_mask.x);
    vv = (vv & ~u_mask.y) | (u_off.y & u_mask.y);
    if (u_page.y >= 512) return 0u;
    int tpy = (u_page.y + vv) & 511;
    if (u_depth == 0) {
        int col = (u_page.x + (uu >> 2)) & 1023;
        uint w = vram_at(ivec2(col, tpy));
        uint idx = (w >> ((uu & 3) * 4)) & 15u;
        return vram_at(ivec2((u_clut.x + int(idx)) & 1023, u_clut.y & 511));
    } else if (u_depth == 1) {
        int col = (u_page.x + (uu >> 1)) & 1023;
        uint w = vram_at(ivec2(col, tpy));
        uint idx = (w >> ((uu & 1) * 8)) & 255u;
        return vram_at(ivec2((u_clut.x + int(idx)) & 1023, u_clut.y & 511));
    } else {
        int col = (u_page.x + uu) & 1023;
        return vram_at(ivec2(col, tpy));
    }
}

vec3 decode_color(uint c) {
    return vec3(float(c & 31u), float((c >> 5) & 31u), float((c >> 10) & 31u)) / 31.0;
}

void main() {
    vec3 rgb;
    bool stp = false;
    if (u_tex == 0) {
        rgb = v_color / 255.0;
    } else {
        if (u_filter != 0) {
            vec2 p = v_uv - vec2(0.5);
            vec2 base = floor(p);
            vec2 f = p - base;
            int bx = int(base.x);
            int by = int(base.y);
            vec3 sum = vec3(0.0);
            float sw = 0.0;
            float sstp = 0.0;
            for (int j = 0; j < 2; j++) {
                for (int i = 0; i < 2; i++) {
                    float wgt = (i == 0 ? 1.0 - f.x : f.x) * (j == 0 ? 1.0 - f.y : f.y);
                    if (wgt <= 0.0) continue;
                    uint c = texel_color(bx + i, by + j);
                    if (c != 0u) {
                        sum += decode_color(c) * wgt;
                        if ((c & 0x8000u) != 0u) sstp += wgt;
                        sw += wgt;
                    }
                }
            }
            if (sw <= 0.0) discard;
            rgb = sum / sw;
            stp = (sstp / sw) >= 0.5;
        } else {
            int iu = int(floor(v_uv.x));
            int iv = int(floor(v_uv.y));
            uint c = texel_color(iu, iv);
            if (c == 0u) discard;
            rgb = decode_color(c);
            stp = (c & 0x8000u) != 0u;
        }
        if (u_pass == 1 && stp) discard;
        if (u_pass == 2 && !stp) discard;
        vec3 tint = (u_raw != 0) ? vec3(1.0) : v_color / 128.0;
        rgb = clamp(rgb * tint, 0.0, 1.0);
    }
    FragColor = vec4(rgb, 1.0);
}
"#;

const PRESENT_VS: &str = r#"#version 330 core
layout(location=0) in vec2 a_pos;
layout(location=1) in vec2 a_uv;
out vec2 v_uv;
void main() {
    gl_Position = vec4(a_pos, 0.0, 1.0);
    v_uv = a_uv;
}
"#;

const PRESENT_FS: &str = r#"#version 330 core
in vec2 v_uv;
out vec4 FragColor;
uniform sampler2D u_tex;
uniform int u_swizzle;
uniform int u_flip;
uniform int u_cutout;
void main() {
    vec2 uv = v_uv;
    if (u_flip != 0) uv.y = 1.0 - uv.y;
    vec4 c = texture(u_tex, uv);
    if (u_cutout != 0) {
        if (c.a < 0.5) discard;
        FragColor = vec4(c.rgb, 1.0);
        return;
    }
    if (u_swizzle != 0) {
        FragColor = vec4(c.b, c.g, c.r, 1.0);
    } else {
        FragColor = vec4(c.r, c.g, c.b, 1.0);
    }
}
"#;

fn compile_program(gl: &glow::Context, vs: &str, fs: &str) -> Result<glow::Program, String> {
    unsafe {
        let prog = gl.create_program()?;
        let mut shaders = Vec::new();
        for (ty, src) in [(glow::VERTEX_SHADER, vs), (glow::FRAGMENT_SHADER, fs)] {
            let sh = gl.create_shader(ty)?;
            gl.shader_source(sh, src);
            gl.compile_shader(sh);
            if !gl.get_shader_compile_status(sh) {
                let log = gl.get_shader_info_log(sh);
                return Err(format!("GL shader compile failed: {log}"));
            }
            gl.attach_shader(prog, sh);
            shaders.push(sh);
        }
        gl.link_program(prog);
        if !gl.get_program_link_status(prog) {
            let log = gl.get_program_info_log(prog);
            return Err(format!("GL program link failed: {log}"));
        }
        for sh in shaders {
            gl.detach_shader(prog, sh);
            gl.delete_shader(sh);
        }
        Ok(prog)
    }
}

fn uniform(gl: &glow::Context, prog: glow::Program, name: &str) -> Result<glow::UniformLocation, String> {
    unsafe {
        gl.get_uniform_location(prog, name)
            .ok_or_else(|| format!("missing GL uniform {name}"))
    }
}

impl PcGl {
    pub fn new() -> Result<Self, String> {
        let gl = unsafe {
            glow::Context::from_loader_function(|name| {
                crate::sdl::Sdl::gl_proc_address(name) as *const c_void
            })
        };
        unsafe {
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::CULL_FACE);
        }
        let draw_prog = compile_program(&gl, DRAW_VS, DRAW_FS)?;
        let present_prog = compile_program(&gl, PRESENT_VS, PRESENT_FS)?;
        let draw_u = DrawUniforms {
            native: uniform(&gl, draw_prog, "u_native")?,
            vram: uniform(&gl, draw_prog, "u_vram")?,
            tex: uniform(&gl, draw_prog, "u_tex")?,
            depth: uniform(&gl, draw_prog, "u_depth")?,
            page: uniform(&gl, draw_prog, "u_page")?,
            clut: uniform(&gl, draw_prog, "u_clut")?,
            mask: uniform(&gl, draw_prog, "u_mask")?,
            off: uniform(&gl, draw_prog, "u_off")?,
            raw: uniform(&gl, draw_prog, "u_raw")?,
            filter: uniform(&gl, draw_prog, "u_filter")?,
            pass: uniform(&gl, draw_prog, "u_pass")?,
        };
        let present_u = PresentUniforms {
            tex: uniform(&gl, present_prog, "u_tex")?,
            swizzle: uniform(&gl, present_prog, "u_swizzle")?,
            flip: uniform(&gl, present_prog, "u_flip")?,
            cutout: uniform(&gl, present_prog, "u_cutout")?,
        };
        unsafe {
            // VRAM integer texture.
            let vram_tex = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(vram_tex));
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::R16UI as i32,
                VRAM_W,
                VRAM_H,
                0,
                glow::RED_INTEGER,
                glow::UNSIGNED_SHORT,
                glow::PixelUnpackData::Slice(None),
            );

            // Main primitive VAO/VBO.
            let vao = gl.create_vertex_array()?;
            let vbo = gl.create_buffer()?;
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            let stride = std::mem::size_of::<GlVertex>() as i32;
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, stride, 0);
            gl.enable_vertex_attrib_array(1);
            gl.vertex_attrib_pointer_f32(1, 2, glow::FLOAT, false, stride, 8);
            gl.enable_vertex_attrib_array(2);
            gl.vertex_attrib_pointer_f32(2, 3, glow::FLOAT, false, stride, 16);
            gl.enable_vertex_attrib_array(3);
            gl.vertex_attrib_pointer_f32(3, 1, glow::FLOAT, false, stride, 28);

            // Fullscreen quad for presenting textures.
            let present_vao = gl.create_vertex_array()?;
            let present_vbo = gl.create_buffer()?;
            gl.bind_vertex_array(Some(present_vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(present_vbo));
            let quad: [f32; 16] = [
                -1.0, 1.0, 0.0, 0.0,
                1.0, 1.0, 1.0, 0.0,
                -1.0, -1.0, 0.0, 1.0,
                1.0, -1.0, 1.0, 1.0,
            ];
            let qbytes = std::slice::from_raw_parts(quad.as_ptr() as *const u8, quad.len() * 4);
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, qbytes, glow::STATIC_DRAW);
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 16, 0);
            gl.enable_vertex_attrib_array(1);
            gl.vertex_attrib_pointer_f32(1, 2, glow::FLOAT, false, 16, 8);
            gl.bind_vertex_array(None);

            // Cursor texture.
            let cursor_tex = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(cursor_tex));
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
            let mut cursor = [0u8; 13 * 19 * 4];
            const ARROW: [&str; 19] = [
                "X............",
                "XX...........",
                "X#X..........",
                "X##X.........",
                "X###X........",
                "X####X.......",
                "X#####X......",
                "X######X.....",
                "X#######X....",
                "X########X...",
                "X#########X..",
                "X##########X.",
                "X#####XXXXXX.",
                "X##X##X......",
                "X#X.X##X.....",
                "XX...X##X....",
                "X.....X##X...",
                ".......XX....",
                ".............",
            ];
            for (y, line) in ARROW.iter().enumerate() {
                for (x, ch) in line.bytes().enumerate() {
                    let at = (y * 13 + x) * 4;
                    match ch {
                        b'X' => {
                            cursor[at] = 0;
                            cursor[at + 1] = 0;
                            cursor[at + 2] = 0;
                            cursor[at + 3] = 255;
                        }
                        b'#' => {
                            cursor[at] = 255;
                            cursor[at + 1] = 255;
                            cursor[at + 2] = 255;
                            cursor[at + 3] = 255;
                        }
                        _ => {}
                    }
                }
            }
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                13,
                19,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(&cursor)),
            );

            // Streaming ARGB texture for software/PS1 frames and the F2 menu.
            let argb_tex = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(argb_tex));
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
            gl.bind_texture(glow::TEXTURE_2D, None);
            Ok(Self {
                gl,
                vram_tex,
                vram_uploaded: false,
                draw_prog,
                draw_u,
                present_prog,
                present_u,
                vao,
                vbo,
                present_vao,
                present_vbo,
                cursor_tex,
                argb_tex,
                argb_w: 0,
                argb_h: 0,
                fbos: [None, None],
                fbo_w: 0,
                fbo_h: 0,
                verts: Vec::with_capacity(8192),
            })
        }
    }

    unsafe fn ensure_fbos(&mut self, w: i32, h: i32) {
        if self.fbo_w == w && self.fbo_h == h && self.fbos[0].is_some() {
            return;
        }
        for slot in self.fbos.iter_mut() {
            if let Some(f) = slot.take() {
                self.gl.delete_framebuffer(f.fb);
                self.gl.delete_texture(f.tex);
            }
        }
        for i in 0..2 {
            let tex = match self.gl.create_texture() {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("voxide-host: GL texture create failed: {e}");
                    return;
                }
            };
            self.gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            self.gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
            self.gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
            self.gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            self.gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
            self.gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                w,
                h,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            let fb = match self.gl.create_framebuffer() {
                Ok(f) => f,
                Err(e) => {
                    eprintln!("voxide-host: GL framebuffer create failed: {e}");
                    return;
                }
            };
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fb));
            self.gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(tex),
                0,
            );
            let status = self.gl.check_framebuffer_status(glow::FRAMEBUFFER);
            if status != glow::FRAMEBUFFER_COMPLETE {
                eprintln!("voxide-host: GL framebuffer incomplete (0x{status:x})");
            }
            self.gl.viewport(0, 0, w, h);
            self.gl.disable(glow::SCISSOR_TEST);
            self.gl.clear_color(0.0, 0.0, 0.0, 1.0);
            self.gl.clear(glow::COLOR_BUFFER_BIT);
            self.fbos[i] = Some(Fbo { fb, tex });
        }
        self.gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        self.gl.bind_texture(glow::TEXTURE_2D, None);
        self.fbo_w = w;
        self.fbo_h = h;
    }

    unsafe fn upload_vram(&mut self, vram: &[u16]) {
        if vram.len() < (VRAM_W * VRAM_H) as usize {
            return;
        }
        self.gl.bind_texture(glow::TEXTURE_2D, Some(self.vram_tex));
        let bytes = std::slice::from_raw_parts(
            vram.as_ptr() as *const u8,
            (VRAM_W * VRAM_H) as usize * 2,
        );
        if !self.vram_uploaded {
            self.gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::R16UI as i32,
                VRAM_W,
                VRAM_H,
                0,
                glow::RED_INTEGER,
                glow::UNSIGNED_SHORT,
                glow::PixelUnpackData::Slice(Some(bytes)),
            );
            self.vram_uploaded = true;
        } else {
            self.gl.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                0,
                0,
                VRAM_W,
                VRAM_H,
                glow::RED_INTEGER,
                glow::UNSIGNED_SHORT,
                glow::PixelUnpackData::Slice(Some(bytes)),
            );
        }
        self.gl.bind_texture(glow::TEXTURE_2D, None);
    }

    unsafe fn set_scissor(&self, clip: [i16; 4], native_w: f32, out_w: i32, out_h: i32) {
        let sx = out_w as f32 / native_w.max(1.0);
        let sy = out_h as f32 / NATIVE_H;
        let x0 = (clip[0] as f32 * sx).floor() as i32;
        let x1 = ((clip[2] as f32 + 1.0) * sx).ceil() as i32;
        let yt = (clip[1] as f32 * sy).floor() as i32;
        let yb = ((clip[3] as f32 + 1.0) * sy).ceil() as i32;
        let x0 = x0.clamp(0, out_w);
        let x1 = x1.clamp(0, out_w);
        let yt = yt.clamp(0, out_h);
        let yb = yb.clamp(0, out_h);
        let w = (x1 - x0).max(0);
        let h = (yb - yt).max(0);
        self.gl.scissor(x0, out_h - yb, w, h);
    }

    unsafe fn apply_blend(&self, blend: u8) {
        if blend == 0 {
            self.gl.disable(glow::BLEND);
            return;
        }
        self.gl.enable(glow::BLEND);
        match blend {
            1 => {
                self.gl.blend_color(0.0, 0.0, 0.0, 0.5);
                self.gl.blend_equation(glow::FUNC_ADD);
                self.gl.blend_func(glow::CONSTANT_ALPHA, glow::ONE_MINUS_CONSTANT_ALPHA);
            }
            2 => {
                self.gl.blend_equation(glow::FUNC_ADD);
                self.gl.blend_func(glow::ONE, glow::ONE);
            }
            3 => {
                self.gl.blend_equation(glow::FUNC_REVERSE_SUBTRACT);
                self.gl.blend_func(glow::ONE, glow::ONE);
            }
            _ => {
                self.gl.blend_color(0.0, 0.0, 0.0, 0.25);
                self.gl.blend_equation(glow::FUNC_ADD);
                self.gl.blend_func(glow::CONSTANT_ALPHA, glow::ONE);
            }
        }
    }

    unsafe fn flush_batch(&mut self, state: &PcState, native_w: f32, native_h: f32, out_w: i32, out_h: i32) {
        if self.verts.is_empty() {
            return;
        }
        self.gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vbo));
        let bytes = std::slice::from_raw_parts(
            self.verts.as_ptr() as *const u8,
            self.verts.len() * std::mem::size_of::<GlVertex>(),
        );
        self.gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes, glow::STREAM_DRAW);
        self.gl.bind_vertex_array(Some(self.vao));
        self.gl.use_program(Some(self.draw_prog));
        self.gl.uniform_2_f32(Some(&self.draw_u.native), native_w, native_h);
        self.gl.uniform_1_i32(Some(&self.draw_u.vram), 0);
        self.gl.uniform_1_i32(Some(&self.draw_u.tex), if state.tex { 1 } else { 0 });
        self.gl.uniform_1_i32(Some(&self.draw_u.depth), state.depth as i32);
        self.gl.uniform_2_i32(Some(&self.draw_u.page), state.page_x as i32, state.page_y as i32);
        self.gl.uniform_2_i32(Some(&self.draw_u.clut), state.clut_x as i32, state.clut_y as i32);
        self.gl.uniform_2_i32(Some(&self.draw_u.mask), state.mask_x as i32, state.mask_y as i32);
        self.gl.uniform_2_i32(Some(&self.draw_u.off), state.off_x as i32, state.off_y as i32);
        self.gl.uniform_1_i32(Some(&self.draw_u.raw), state.raw as i32);
        self.gl.uniform_1_i32(Some(&self.draw_u.filter), state.filter as i32);
        self.set_scissor(state.clip, native_w, out_w, out_h);
        self.gl.active_texture(glow::TEXTURE0);
        self.gl.bind_texture(glow::TEXTURE_2D, Some(self.vram_tex));
        let count = self.verts.len() as i32;
        if state.tex && state.semi {
            // Pass 1: opaque texels (bit15 clear) overwrite.
            self.gl.uniform_1_i32(Some(&self.draw_u.pass), 1);
            self.apply_blend(0);
            self.gl.draw_arrays(glow::TRIANGLES, 0, count);
            // Pass 2: semi-transparent texels (bit15 set) blend per mode.
            self.gl.uniform_1_i32(Some(&self.draw_u.pass), 2);
            self.apply_blend(state.blend);
            self.gl.draw_arrays(glow::TRIANGLES, 0, count);
        } else {
            self.gl.uniform_1_i32(Some(&self.draw_u.pass), 0);
            self.apply_blend(if state.tex { 0 } else { state.blend });
            self.gl.draw_arrays(glow::TRIANGLES, 0, count);
        }
        self.gl.bind_vertex_array(None);
        self.verts.clear();
    }

    unsafe fn push_draw(&mut self, d: &PcDraw) {
        let v = &d.verts;
        if d.count == 3 {
            for p in &v[..3] {
                self.push_vertex(*p);
            }
        } else {
            // Preserve the PS1 quad split/order: (v1,v3,v2), (v0,v1,v2).
            for i in [1usize, 3, 2, 0, 1, 2] {
                self.push_vertex(v[i]);
            }
        }
    }

    #[inline]
    fn push_vertex(&mut self, p: PcVertex) {
        self.verts.push(GlVertex {
            pos: [p.x, p.y],
            uv: [p.u, p.v],
            col: [p.r, p.g, p.b],
            w: p.w.max(1e-4),
        });
    }

    unsafe fn draw_present(&self, tex: glow::Texture, swizzle: bool, flip: bool, cutout: bool) {
        self.gl.use_program(Some(self.present_prog));
        self.gl.active_texture(glow::TEXTURE0);
        self.gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        self.gl.uniform_1_i32(Some(&self.present_u.tex), 0);
        self.gl.uniform_1_i32(Some(&self.present_u.swizzle), swizzle as i32);
        self.gl.uniform_1_i32(Some(&self.present_u.flip), flip as i32);
        self.gl.uniform_1_i32(Some(&self.present_u.cutout), cutout as i32);
        self.gl.bind_vertex_array(Some(self.present_vao));
        self.gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        self.gl.bind_vertex_array(None);
    }

    /// Render one PC frame. `display_y` picks the front buffer (0 or 240).
    /// When `readback` is true the displayed FBO is returned as ARGB pixels
    /// (headless capture); otherwise it is blitted to the window backbuffer
    /// with the optional cursor overlay.
    pub fn render_frame(
        &mut self,
        draws: &[PcDraw],
        vram: &[u16],
        out_w: usize,
        out_h: usize,
        native_w: u16,
        display_y: u16,
        cursor: Option<(f32, f32)>,
        readback: bool,
    ) -> Option<(Vec<u32>, usize, usize)> {
        let out_w = out_w.max(1);
        let out_h = out_h.max(1);
        let ow = out_w as i32;
        let oh = out_h as i32;
        let nw = native_w.max(1) as f32;
        unsafe {
            self.ensure_fbos(ow, oh);
            self.upload_vram(vram);
            self.gl.disable(glow::BLEND);
            self.gl.disable(glow::SCISSOR_TEST);
            self.gl.enable(glow::SCISSOR_TEST);
            self.gl.viewport(0, 0, ow, oh);
            self.verts.clear();
            let mut cur_state: Option<PcState> = None;
            let mut cur_target: i32 = -1;
            for d in draws {
                let target = d.state.target as i32;
                if cur_state != Some(d.state) || cur_target != target {
                    if let Some(st) = cur_state {
                        self.flush_batch(&st, nw, NATIVE_H, ow, oh);
                    }
                    if cur_target != target {
                        if let Some(f) = self.fbos[target.clamp(0, 1) as usize].as_ref() {
                            self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(f.fb));
                        }
                        cur_target = target;
                    }
                    cur_state = Some(d.state);
                }
                self.push_draw(d);
            }
            if let Some(st) = cur_state {
                self.flush_batch(&st, nw, NATIVE_H, ow, oh);
            }
            self.gl.disable(glow::SCISSOR_TEST);
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            let disp = if display_y >= 120 { 1 } else { 0 };
            let disp_tex = self.fbos[disp].as_ref().map(|f| f.tex)?;
            if readback {
                let mut rgba = vec![0u8; out_w * out_h * 4];
                self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbos[disp].as_ref()?.fb));
                self.gl.read_pixels(
                    0,
                    0,
                    ow,
                    oh,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelPackData::Slice(Some(&mut rgba)),
                );
                self.gl.bind_framebuffer(glow::FRAMEBUFFER, None);
                let mut argb = vec![0u32; out_w * out_h];
                for y in 0..out_h {
                    let src_y = out_h - 1 - y;
                    for x in 0..out_w {
                        let i = (src_y * out_w + x) * 4;
                        argb[y * out_w + x] = ((rgba[i] as u32) << 16)
                            | ((rgba[i + 1] as u32) << 8)
                            | (rgba[i + 2] as u32);
                    }
                }
                Some((argb, out_w, out_h))
            } else {
                let rect = crate::sdl::fit_aspect_rect(ow, oh, native_w as usize, 240);
                let gl_y = oh - (rect.1 + rect.3);
                self.gl.viewport(rect.0, gl_y, rect.2, rect.3);
                self.gl.clear_color(0.0, 0.0, 0.0, 1.0);
                self.gl.clear(glow::COLOR_BUFFER_BIT);
                self.gl.disable(glow::BLEND);
                self.draw_present(disp_tex, false, true, false);
                if let Some((gx, gy)) = cursor {
                    let sx = rect.2 as f32 / nw;
                    let sy = rect.3 as f32 / NATIVE_H;
                    let cw = (13.0 * sx).round().max(1.0) as i32;
                    let ch = (19.0 * sy).round().max(1.0) as i32;
                    let cx = rect.0 + (gx * sx).round() as i32;
                    let cy_top = rect.1 + (gy * sy).round() as i32;
                    let cy = oh - (cy_top + ch);
                    self.gl.viewport(cx, cy, cw, ch);
                    self.draw_present(self.cursor_tex, false, false, true);
                }
                self.gl.viewport(0, 0, ow, oh);
                None
            }
        }
    }

    /// Present a software-rendered ARGB frame (PS1 renderer / F2 overlay)
    /// through the GL window, preserving `aspect_w:aspect_h`.
    pub fn present_argb(
        &mut self,
        argb: &[u32],
        w: usize,
        h: usize,
        aspect_w: usize,
        aspect_h: usize,
        out_w: usize,
        out_h: usize,
        linear: bool,
    ) {
        if w == 0 || h == 0 || argb.len() < w * h || out_w == 0 || out_h == 0 {
            return;
        }
        unsafe {
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            self.gl.bind_texture(glow::TEXTURE_2D, Some(self.argb_tex));
            let filter = if linear { glow::LINEAR } else { glow::NEAREST };
            self.gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, filter as i32);
            self.gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, filter as i32);
            let bytes = std::slice::from_raw_parts(argb.as_ptr() as *const u8, w * h * 4);
            if self.argb_w != w as i32 || self.argb_h != h as i32 {
                self.gl.tex_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    glow::RGBA8 as i32,
                    w as i32,
                    h as i32,
                    0,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(Some(bytes)),
                );
                self.argb_w = w as i32;
                self.argb_h = h as i32;
            } else {
                self.gl.tex_sub_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    0,
                    0,
                    w as i32,
                    h as i32,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(Some(bytes)),
                );
            }
            self.gl.viewport(0, 0, out_w as i32, out_h as i32);
            self.gl.disable(glow::SCISSOR_TEST);
            self.gl.disable(glow::BLEND);
            self.gl.clear_color(0.0, 0.0, 0.0, 1.0);
            self.gl.clear(glow::COLOR_BUFFER_BIT);
            let rect = crate::sdl::fit_aspect_rect(
                out_w as i32,
                out_h as i32,
                aspect_w.max(1),
                aspect_h.max(1),
            );
            let gl_y = out_h as i32 - (rect.1 + rect.3);
            self.gl.viewport(rect.0, gl_y, rect.2, rect.3);
            self.draw_present(self.argb_tex, true, false, false);
            self.gl.viewport(0, 0, out_w as i32, out_h as i32);
        }
    }

    /// Read the current display FBO back as ARGB (used when opening the F2
    /// overlay over a frozen PC-mode frame).
    pub fn read_display_argb(&mut self, display_y: u16) -> Option<(Vec<u32>, usize, usize)> {
        let (w, h) = (self.fbo_w, self.fbo_h);
        if w <= 0 || h <= 0 {
            return None;
        }
        let disp = if display_y >= 120 { 1 } else { 0 };
        let fbo = self.fbos[disp].as_ref()?;
        unsafe {
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo.fb));
            self.gl.read_pixels(
                0,
                0,
                w,
                h,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelPackData::Slice(Some(&mut rgba)),
            );
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            let wu = w as usize;
            let hu = h as usize;
            let mut argb = vec![0u32; wu * hu];
            for y in 0..hu {
                let src_y = hu - 1 - y;
                for x in 0..wu {
                    let i = (src_y * wu + x) * 4;
                    argb[y * wu + x] = ((rgba[i] as u32) << 16)
                        | ((rgba[i + 1] as u32) << 8)
                        | (rgba[i + 2] as u32);
                }
            }
            Some((argb, wu, hu))
        }
    }
}

impl Drop for PcGl {
    fn drop(&mut self) {
        unsafe {
            for slot in self.fbos.iter_mut() {
                if let Some(f) = slot.take() {
                    self.gl.delete_framebuffer(f.fb);
                    self.gl.delete_texture(f.tex);
                }
            }
            self.gl.delete_texture(self.vram_tex);
            self.gl.delete_texture(self.cursor_tex);
            self.gl.delete_texture(self.argb_tex);
            self.gl.delete_program(self.draw_prog);
            self.gl.delete_program(self.present_prog);
            self.gl.delete_buffer(self.vbo);
            self.gl.delete_buffer(self.present_vbo);
            self.gl.delete_vertex_array(self.vao);
            self.gl.delete_vertex_array(self.present_vao);
        }
    }
}
