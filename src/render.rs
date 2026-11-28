//! WebGL2 renderer: glow-sprite bodies (view-space billboarded quads),
//! screen-space-extruded 3D trail ribbons, a spherical starfield, an ecliptic
//! grid, and a two-pass bloom. All projection math is done with the camera's
//! real perspective matrices - nothing is flattened to 2D.

#![cfg(target_arch = "wasm32")]

use wasm_bindgen::prelude::*;
use web_sys::{
    WebGl2RenderingContext, WebGlBuffer, WebGlFramebuffer, WebGlProgram, WebGlShader,
    WebGlTexture, WebGlUniformLocation, WebGlVertexArrayObject,
};

use crate::camera::OrbitCamera;

const BODY_VS: &str = r#"#version 300 es
in vec2 a_corner;
uniform mat4 u_view;
uniform mat4 u_proj;
uniform vec3 u_pos;
uniform float u_radius;      // world radius (AU)
uniform float u_min_px;      // minimum on-screen radius in pixels
uniform float u_focal;       // 1/tan(fov/2)
uniform float u_res_y;
out vec2 v_uv;
void main() {
    vec4 vp = u_view * vec4(u_pos, 1.0);
    float depth = max(-vp.z, 0.001);
    // billboard in view space; never smaller than u_min_px on screen
    float r = max(u_radius, u_min_px * depth / (u_focal * u_res_y * 0.5));
    vp.xy += a_corner * r;
    gl_Position = u_proj * vp;
    v_uv = a_corner;
}
"#;

const BODY_FS: &str = r#"#version 300 es
precision highp float;
in vec2 v_uv;
uniform vec3 u_color;
uniform float u_glow;
out vec4 fragColor;
void main() {
    float d = length(v_uv);
    if (d > 1.0) discard;
    float core = exp(-d * d * 24.0);
    float halo = exp(-d * 3.2) * u_glow;
    vec3 c = mix(u_color, vec3(1.0), clamp(core * 1.3, 0.0, 0.85)); // hot white core
    fragColor = vec4(c * (core + halo), 1.0);
}
"#;

const TRAIL_VS: &str = r#"#version 300 es
in vec3 a_pos;
in vec3 a_next;
in float a_age;
in float a_side;
uniform mat4 u_view;
uniform mat4 u_proj;
uniform vec2 u_res;
uniform float u_width;
out float v_age;
void main() {
    vec4 vp = u_view * vec4(a_pos, 1.0);
    vec4 c0 = u_proj * vp;
    if (c0.w <= 0.0) { gl_Position = vec4(2.0, 2.0, 2.0, 1.0); v_age = 1.0; return; }
    vec4 c1 = u_proj * (u_view * vec4(a_next, 1.0));
    vec2 s0 = c0.xy / c0.w;
    vec2 s1 = c1.xy / c1.w;
    vec2 dir = (s1 - s0) * u_res;
    float l = length(dir);
    vec2 nrm = l > 1e-6 ? normalize(dir) : vec2(0.0, 1.0);
    nrm = vec2(-nrm.y, nrm.x);
    vec2 off = nrm * (u_width * 0.5) / u_res;
    gl_Position.xy += off * a_side * c0.w;
    v_age = a_age;
}
"#;

const TRAIL_FS: &str = r#"#version 300 es
precision highp float;
in float v_age;
uniform vec3 u_color;
out vec4 fragColor;
void main() {
    float fade = pow(1.0 - v_age, 1.4);
    fragColor = vec4(u_color * fade * 2.2, 1.0);
}
"#;

const STAR_VS: &str = r#"#version 300 es
in vec3 a_dir;
in float a_size;
uniform mat4 u_view_rot; // view matrix with translation removed
uniform mat4 u_proj;
out vec3 v_color;
void main() {
    // place stars at radius 100 so perspective/fov applies, then normalize clip
    vec4 c = u_proj * (u_view_rot * vec4(a_dir * 100.0, 1.0));
    if (c.w <= 0.0) { gl_Position = vec4(2.0, 2.0, 2.0, 1.0); return; }
    gl_Position = c / 100.0;
    float t = fract(dot(a_dir, vec3(12.9898, 78.233, 37.719)));
    v_color = mix(vec3(0.7, 0.75, 0.9), vec3(1.0, 0.9, 0.75), t);
    gl_PointSize = a_size;
}
"#;

const STAR_FS: &str = r#"#version 300 es
precision highp float;
in vec3 v_color;
out vec4 fragColor;
void main() {
    vec2 p = gl_PointCoord * 2.0 - 1.0;
    float a = clamp(1.0 - length(p), 0.0, 1.0);
    fragColor = vec4(v_color * a * 0.8, 1.0);
}
"#;

const LINE_VS: &str = r#"#version 300 es
in vec3 a_pos;
uniform mat4 u_view;
uniform mat4 u_proj;
void main() { gl_Position = u_proj * u_view * vec4(a_pos, 1.0); }
"#;

const LINE_FS: &str = r#"#version 300 es
precision highp float;
uniform vec4 u_color;
out vec4 fragColor;
void main() { fragColor = vec4(u_color.rgb * u_color.a, 1.0); }
"#;

const QUAD_VS: &str = r#"#version 300 es
in vec2 a_uv;
out vec2 v_uv;
void main() { v_uv = a_uv * 0.5 + 0.5; gl_Position = vec4(a_uv, 0.0, 1.0); }
"#;

const BRIGHT_FS: &str = r#"#version 300 es
precision highp float;
in vec2 v_uv;
uniform sampler2D u_tex;
uniform float u_thresh;
out vec4 fragColor;
void main() {
    vec3 c = texture(u_tex, v_uv).rgb;
    float l = max(c.r, max(c.g, c.b));
    fragColor = vec4(c * smoothstep(u_thresh, u_thresh + 0.6, l), 1.0);
}
"#;

const BLUR_FS: &str = r#"#version 300 es
precision highp float;
in vec2 v_uv;
uniform sampler2D u_tex;
uniform vec2 u_dir; // texel-sized direction
out vec4 fragColor;
void main() {
    vec3 c = texture(u_tex, v_uv).rgb * 0.163;
    float w[5] = float[](0.15, 0.122, 0.088, 0.051, 0.024);
    for (int i = 0; i < 5; i++) {
        vec2 o = u_dir * float(i + 1) * 1.4;
        c += texture(u_tex, v_uv + o).rgb * w[i];
        c += texture(u_tex, v_uv - o).rgb * w[i];
    }
    fragColor = vec4(c, 1.0);
}
"#;

const COMPOSITE_FS: &str = r#"#version 300 es
precision highp float;
in vec2 v_uv;
uniform sampler2D u_scene;
uniform sampler2D u_bloom;
uniform float u_intensity;
out vec4 fragColor;
vec3 aces(vec3 x) {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), 0.0, 1.0);
}
void main() {
    vec3 s = texture(u_scene, v_uv).rgb;
    vec3 b = texture(u_bloom, v_uv).rgb;
    vec3 c = aces(s + b * u_intensity);
    float v = length(v_uv - 0.5);
    c *= mix(1.0, 0.72, pow(v * 1.45, 2.0)); // vignette
    fragColor = vec4(pow(c, vec3(1.0 / 2.2)), 1.0);
}
"#;

fn compile(gl: &WebGl2RenderingContext, kind: u32, src: &str) -> Result<WebGlShader, String> {
    let sh = gl.create_shader(kind).ok_or("create_shader")?;
    gl.shader_source(&sh, src);
    gl.compile_shader(&sh);
    if !gl.get_shader_parameter(&sh, WebGl2RenderingContext::COMPILE_STATUS)
        .as_bool()
        .unwrap_or(false)
    {
        return Err(gl.get_shader_info_log(&sh).unwrap_or_default());
    }
    Ok(sh)
}

fn link(gl: &WebGl2RenderingContext, vs_src: &str, fs_src: &str) -> Result<WebGlProgram, String> {
    let vs = compile(gl, WebGl2RenderingContext::VERTEX_SHADER, vs_src)?;
    let fs = compile(gl, WebGl2RenderingContext::FRAGMENT_SHADER, fs_src)?;
    let p = gl.create_program().ok_or("create_program")?;
    gl.attach_shader(&p, &vs);
    gl.attach_shader(&p, &fs);
    gl.link_program(&p);
    if !gl.get_program_parameter(&p, WebGl2RenderingContext::LINK_STATUS)
        .as_bool()
        .unwrap_or(false)
    {
        return Err(gl.get_program_info_log(&p).unwrap_or_default());
    }
    Ok(p)
}

struct Prog {
    program: WebGlProgram,
}

impl Prog {
    fn loc(&self, gl: &WebGl2RenderingContext, name: &str) -> Option<WebGlUniformLocation> {
        gl.get_uniform_location(&self.program, name)
    }
}

struct Rtv {
    fbo: WebGlFramebuffer,
    tex: WebGlTexture,
    width: i32,
    height: i32,
}

pub struct Renderer {
    gl: WebGl2RenderingContext,
    body: Prog,
    trail: Prog,
    star: Prog,
    line: Prog,
    bright: Prog,
    blur: Prog,
    composite: Prog,
    corner_vao: WebGlVertexArrayObject, // unit quad for billboards
    quad_vao: WebGlVertexArrayObject,   // fullscreen triangle
    star_vao: WebGlVertexArrayObject,
    grid_vao: WebGlVertexArrayObject,
    grid_count: i32,
    trail_vbo: WebGlBuffer,
    trail_vao: WebGlVertexArrayObject,
    scene: Option<Rtv>,
    bloom_a: Option<Rtv>,
    bloom_b: Option<Rtv>,
    hdr: bool,
}

impl Renderer {
    pub fn new(canvas: &web_sys::HtmlCanvasElement) -> Result<Renderer, String> {
        let opts = js_sys::Object::new();
        js_sys::Reflect::set(&opts, &JsValue::from_str("antialias"), &JsValue::FALSE).map_err(|e| format!("gl ctx: {:?}", e))?;
        js_sys::Reflect::set(&opts, &JsValue::from_str("alpha"), &JsValue::FALSE).map_err(|e| format!("gl ctx: {:?}", e))?;
        let opts_js = JsValue::from(opts);
        let gl = canvas
            .get_context_with_context_options("webgl2", &opts_js)
            .map_err(|e| format!("{:?}", e))?
            .ok_or("no WebGL2 context")?
            .dyn_into::<WebGl2RenderingContext>()
            .map_err(|_| "no WebGL2".to_string())?;

        let body = Prog {
            program: link(&gl, BODY_VS, BODY_FS)?,
        };
        let trail = Prog {
            program: link(&gl, TRAIL_VS, TRAIL_FS)?,
        };
        let star = Prog {
            program: link(&gl, STAR_VS, STAR_FS)?,
        };
        let line = Prog {
            program: link(&gl, LINE_VS, LINE_FS)?,
        };
        let bright = Prog {
            program: link(&gl, QUAD_VS, BRIGHT_FS)?,
        };
        let blur = Prog {
            program: link(&gl, QUAD_VS, BLUR_FS)?,
        };
        let composite = Prog {
            program: link(&gl, QUAD_VS, COMPOSITE_FS)?,
        };

        // unit quad corners for billboards
        let corner_vao = gl.create_vertex_array().ok_or("vao")?;
        gl.bind_vertex_array(Some(&corner_vao));
        let cb = gl.create_buffer().ok_or("buf")?;
        gl.bind_buffer(WebGl2RenderingContext::ARRAY_BUFFER, Some(&cb));
        let corners = [-1f32, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0];
        gl.buffer_data_with_u8_array(
            WebGl2RenderingContext::ARRAY_BUFFER,
            &f32_bytes(&corners),
            WebGl2RenderingContext::STATIC_DRAW,
        );
        gl.enable_vertex_attrib_array(0);
        gl.vertex_attrib_pointer_with_i32(0, 2, WebGl2RenderingContext::FLOAT, false, 0, 0);

        // fullscreen triangle
        let quad_vao = gl.create_vertex_array().ok_or("vao")?;
        gl.bind_vertex_array(Some(&quad_vao));
        let qb = gl.create_buffer().ok_or("buf")?;
        gl.bind_buffer(WebGl2RenderingContext::ARRAY_BUFFER, Some(&qb));
        let q = [-1f32, -1.0, 3.0, -1.0, -1.0, 3.0];
        gl.buffer_data_with_u8_array(
            WebGl2RenderingContext::ARRAY_BUFFER,
            &f32_bytes(&q),
            WebGl2RenderingContext::STATIC_DRAW,
        );
        gl.enable_vertex_attrib_array(0);
        gl.vertex_attrib_pointer_with_i32(0, 2, WebGl2RenderingContext::FLOAT, false, 0, 0);

        // starfield: random directions on a sphere
        let star_vao = gl.create_vertex_array().ok_or("vao")?;
        gl.bind_vertex_array(Some(&star_vao));
        let sb = gl.create_buffer().ok_or("buf")?;
        gl.bind_buffer(WebGl2RenderingContext::ARRAY_BUFFER, Some(&sb));
        let mut stars: Vec<f32> = Vec::with_capacity(1800 * 4);
        let mut seed: u64 = 0x9e3779b97f4a7c15;
        let mut rnd = move || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) as f32) / (1u32 << 31) as f32
        };
        for _ in 0..1800 {
            let z = rnd() * 2.0 - 1.0;
            let phi = rnd() * std::f64::consts::PI as f32 * 2.0;
            let r = (1.0 - z * z).sqrt();
            stars.push(r * phi.cos());
            stars.push(r * phi.sin());
            stars.push(z);
            stars.push(0.8 + rnd() * rnd() * 2.2); // size px, mostly small
        }
        gl.buffer_data_with_u8_array(
            WebGl2RenderingContext::ARRAY_BUFFER,
            &f32_bytes(&stars),
            WebGl2RenderingContext::STATIC_DRAW,
        );
        gl.enable_vertex_attrib_array(0);
        gl.vertex_attrib_pointer_with_i32(0, 3, WebGl2RenderingContext::FLOAT, false, 16, 0);
        gl.enable_vertex_attrib_array(1);
        gl.vertex_attrib_pointer_with_i32(1, 1, WebGl2RenderingContext::FLOAT, false, 16, 12);

        // ecliptic grid, 1 AU spacing to +-30 AU
        let grid_vao = gl.create_vertex_array().ok_or("vao")?;
        gl.bind_vertex_array(Some(&grid_vao));
        let gb = gl.create_buffer().ok_or("buf")?;
        gl.bind_buffer(WebGl2RenderingContext::ARRAY_BUFFER, Some(&gb));
        let mut grid: Vec<f32> = Vec::new();
        for i in -30i32..=30 {
            let c = i as f32;
            grid.extend_from_slice(&[c, -30.0, 0.0, c, 30.0, 0.0]);
            grid.extend_from_slice(&[-30.0, c, 0.0, 30.0, c, 0.0]);
        }
        gl.buffer_data_with_u8_array(
            WebGl2RenderingContext::ARRAY_BUFFER,
            &f32_bytes(&grid),
            WebGl2RenderingContext::STATIC_DRAW,
        );
        gl.enable_vertex_attrib_array(0);
        gl.vertex_attrib_pointer_with_i32(0, 3, WebGl2RenderingContext::FLOAT, false, 0, 0);
        let grid_count = grid.len() as i32 / 3;

        // trail geometry (dynamic)
        let trail_vao = gl.create_vertex_array().ok_or("vao")?;
        let trail_vbo = gl.create_buffer().ok_or("buf")?;
        gl.bind_vertex_array(Some(&trail_vao));
        gl.bind_buffer(WebGl2RenderingContext::ARRAY_BUFFER, Some(&trail_vbo));
        const STRIDE: i32 = 8 * 4; // pos3 next3 age1 side1
        gl.enable_vertex_attrib_array(0);
        gl.vertex_attrib_pointer_with_i32(0, 3, WebGl2RenderingContext::FLOAT, false, STRIDE, 0);
        gl.enable_vertex_attrib_array(1);
        gl.vertex_attrib_pointer_with_i32(1, 3, WebGl2RenderingContext::FLOAT, false, STRIDE, 12);
        gl.enable_vertex_attrib_array(2);
        gl.vertex_attrib_pointer_with_i32(2, 1, WebGl2RenderingContext::FLOAT, false, STRIDE, 24);
        gl.enable_vertex_attrib_array(3);
        gl.vertex_attrib_pointer_with_i32(3, 1, WebGl2RenderingContext::FLOAT, false, STRIDE, 28);
        gl.bind_vertex_array(None);

        let hdr = gl
            .get_extension("EXT_color_buffer_float").ok().is_some();

        Ok(Renderer {
            gl,
            body,
            trail,
            star,
            line,
            bright,
            blur,
            composite,
            corner_vao,
            quad_vao,
            star_vao,
            grid_vao,
            grid_count,
            trail_vbo,
            trail_vao,
            scene: None,
            bloom_a: None,
            bloom_b: None,
            hdr,
        })
    }

    fn make_rtv(gl: &WebGl2RenderingContext, w: i32, h: i32, hdr: bool) -> Result<Rtv, String> {
        let tex = gl.create_texture().ok_or("tex")?;
        gl.bind_texture(WebGl2RenderingContext::TEXTURE_2D, Some(&tex));
        if hdr {
            gl.tex_storage_2d(WebGl2RenderingContext::TEXTURE_2D, 0, WebGl2RenderingContext::RGBA16F, w, h);
        } else {
            gl.tex_storage_2d(WebGl2RenderingContext::TEXTURE_2D, 0, WebGl2RenderingContext::RGBA8, w, h);
        }
        gl.tex_parameteri(WebGl2RenderingContext::TEXTURE_2D, WebGl2RenderingContext::TEXTURE_MIN_FILTER, WebGl2RenderingContext::LINEAR as i32);
        gl.tex_parameteri(WebGl2RenderingContext::TEXTURE_2D, WebGl2RenderingContext::TEXTURE_MAG_FILTER, WebGl2RenderingContext::LINEAR as i32);
        gl.tex_parameteri(WebGl2RenderingContext::TEXTURE_2D, WebGl2RenderingContext::TEXTURE_WRAP_S, WebGl2RenderingContext::CLAMP_TO_EDGE as i32);
        gl.tex_parameteri(WebGl2RenderingContext::TEXTURE_2D, WebGl2RenderingContext::TEXTURE_WRAP_T, WebGl2RenderingContext::CLAMP_TO_EDGE as i32);
        let fbo = gl.create_framebuffer().ok_or("fbo")?;
        gl.bind_framebuffer(WebGl2RenderingContext::FRAMEBUFFER, Some(&fbo));
        gl.framebuffer_texture_2d(
            WebGl2RenderingContext::FRAMEBUFFER,
            WebGl2RenderingContext::COLOR_ATTACHMENT0,
            WebGl2RenderingContext::TEXTURE_2D,
            Some(&tex),
            0,
        );
        let ok = gl.check_framebuffer_status(WebGl2RenderingContext::FRAMEBUFFER) == WebGl2RenderingContext::FRAMEBUFFER_COMPLETE;
        gl.bind_framebuffer(WebGl2RenderingContext::FRAMEBUFFER, None);
        if !ok && hdr {
            return Err("RGBA16F framebuffer incomplete".into());
        }
        Ok(Rtv { fbo, tex, width: w, height: h })
    }

    pub fn resize(&mut self, w: i32, h: i32) -> Result<(), String> {
        if w < 8 || h < 8 {
            return Ok(());
        }
        let gl = &self.gl;
        self.scene = match Self::make_rtv(gl, w, h, self.hdr) {
            Ok(r) => Some(r),
            Err(_) => {
                self.hdr = false;
                Some(Self::make_rtv(gl, w, h, false)?)
            }
        };
        let (bw, bh) = ((w + 1) / 2, (h + 1) / 2);
        self.bloom_a = Some(Self::make_rtv(gl, bw, bh, false)?);
        self.bloom_b = Some(Self::make_rtv(gl, bw, bh, false)?);
        gl.viewport(0, 0, w, h);
        Ok(())
    }

    fn set_mat4(&self, p: &Prog, name: &str, m: &[f32; 16]) {
        if let Some(l) = p.loc(&self.gl, name) {
            self.gl.uniform_matrix4fv_with_f32_array(Some(&l), false, m);
        }
    }

    fn set_f32(&self, p: &Prog, name: &str, v: f32) {
        if let Some(l) = p.loc(&self.gl, name) {
            self.gl.uniform1f(Some(&l), v);
        }
    }

    fn set_vec3(&self, p: &Prog, name: &str, v: [f32; 3]) {
        if let Some(l) = p.loc(&self.gl, name) {
            self.gl.uniform3f(Some(&l), v[0], v[1], v[2]);
        }
    }

    fn draw_quad(&self) {
        let gl = &self.gl;
        gl.bind_vertex_array(Some(&self.quad_vao));
        gl.draw_arrays(WebGl2RenderingContext::TRIANGLES, 0, 3);
    }

    /// One frame. `trail_data` is concatenated per-body ribbon vertices:
    /// pos(3) next(3) age(1) side(1), already interleaved, chronological order.
    /// `trail_draws` holds (vertex_count, color) per body.
    pub fn draw(
        &mut self,
        cam: &OrbitCamera,
        aspect: f64,
        bodies: &[(Vec3, [f32; 3], f64, f64)], // pos, color, world radius, glow
        trail_data: &[f32],
        trail_draws: &[(i32, [f32; 3])],
        show_grid: bool,
        trail_width_px: f32,
        body_min_px: f32,
    ) -> Result<(), String> {
        let gl = &self.gl;
        let view = cam.view();
        let proj = cam.proj(aspect);
        let focal = (cam.fov_deg.to_radians() / 2.0).tan().recip();

        // ---- scene FBO
        let scene = self.scene.as_ref().ok_or("not resized")?;
        gl.bind_framebuffer(WebGl2RenderingContext::FRAMEBUFFER, Some(&scene.fbo));
        gl.viewport(0, 0, scene.width, scene.height);
        gl.disable(WebGl2RenderingContext::DEPTH_TEST);
        gl.enable(WebGl2RenderingContext::BLEND);
        gl.blend_func(WebGl2RenderingContext::ONE, WebGl2RenderingContext::ONE); // additive
        gl.clear_color(0.0, 0.0, 0.02, 1.0);
        gl.clear(WebGl2RenderingContext::COLOR_BUFFER_BIT);

        // starfield (rotation only)
        let mut rot = view.clone();
        rot[12] = 0.0;
        rot[13] = 0.0;
        rot[14] = 0.0;
        gl.use_program(Some(&self.star.program));
        self.set_mat4(&self.star, "u_view_rot", &rot);
        self.set_mat4(&self.star, "u_proj", &proj);
        gl.bind_vertex_array(Some(&self.star_vao));
        gl.draw_arrays(WebGl2RenderingContext::POINTS, 0, 1800);

        // grid
        if show_grid {
            gl.use_program(Some(&self.line.program));
            self.set_mat4(&self.line, "u_view", &view);
            self.set_mat4(&self.line, "u_proj", &proj);
            if let Some(l) = self.line.loc(gl, "u_color") {
                gl.uniform4f(Some(&l), 0.35, 0.45, 0.75, 0.10);
            }
            gl.bind_vertex_array(Some(&self.grid_vao));
            gl.draw_arrays(WebGl2RenderingContext::LINES, 0, self.grid_count);
        }

        // trails
        if !trail_data.is_empty() {
            gl.use_program(Some(&self.trail.program));
            self.set_mat4(&self.trail, "u_view", &view);
            self.set_mat4(&self.trail, "u_proj", &proj);
            if let Some(l) = self.trail.loc(gl, "u_res") {
                gl.uniform2f(Some(&l), scene.width as f32, scene.height as f32);
            }
            self.set_f32(&self.trail, "u_width", trail_width_px);
            gl.bind_vertex_array(Some(&self.trail_vao));
            gl.bind_buffer(WebGl2RenderingContext::ARRAY_BUFFER, Some(&self.trail_vbo));
            gl.buffer_data_with_u8_array(
                WebGl2RenderingContext::ARRAY_BUFFER,
                &f32_bytes(trail_data),
                WebGl2RenderingContext::STATIC_DRAW,
            );
            let mut first = 0i32;
            for &(count, color) in trail_draws {
                if count < 6 {
                    continue;
                }
                self.set_vec3(&self.trail, "u_color", color);
                // vertices come in side=-1/+1 pairs: a proper ribbon needs TRIANGLE_STRIP
                gl.draw_arrays(WebGl2RenderingContext::TRIANGLE_STRIP, first, count);
                first += count;
            }
        }

        // bodies
        gl.use_program(Some(&self.body.program));
        self.set_mat4(&self.body, "u_view", &view);
        self.set_mat4(&self.body, "u_proj", &proj);
        self.set_f32(&self.body, "u_min_px", body_min_px);
        self.set_f32(&self.body, "u_focal", focal as f32);
        self.set_f32(&self.body, "u_res_y", scene.height as f32);
        gl.bind_vertex_array(Some(&self.corner_vao));
        for (pos, color, radius, glow) in bodies {
            if let Some(l) = self.body.loc(gl, "u_pos") {
                gl.uniform3f(Some(&l), pos.x as f32, pos.y as f32, pos.z as f32);
            }
            self.set_f32(&self.body, "u_radius", *radius as f32);
            self.set_f32(&self.body, "u_glow", *glow as f32);
            self.set_vec3(&self.body, "u_color", *color);
            gl.draw_arrays(WebGl2RenderingContext::TRIANGLE_STRIP, 0, 4);
        }

        // ---- bloom: bright pass -> half res
        let ba = self.bloom_a.as_ref().unwrap();
        let bb = self.bloom_b.as_ref().unwrap();
        gl.bind_framebuffer(WebGl2RenderingContext::FRAMEBUFFER, Some(&ba.fbo));
        gl.viewport(0, 0, ba.width, ba.height);
        gl.disable(WebGl2RenderingContext::BLEND);
        gl.use_program(Some(&self.bright.program));
        if let Some(l) = self.bright.loc(gl, "u_tex") {
            gl.active_texture(WebGl2RenderingContext::TEXTURE0);
            gl.bind_texture(WebGl2RenderingContext::TEXTURE_2D, Some(&scene.tex));
            gl.uniform1i(Some(&l), 0);
        }
        self.set_f32(&self.bright, "u_thresh", if self.hdr { 1.0 } else { 0.55 });
        self.draw_quad();

        // blur H then V
        let tw = ba.width as f32;
        let th = ba.height as f32;
        gl.use_program(Some(&self.blur.program));
        if let Some(l) = self.blur.loc(gl, "u_tex") {
            gl.uniform1i(Some(&l), 0);
        }
        gl.bind_framebuffer(WebGl2RenderingContext::FRAMEBUFFER, Some(&bb.fbo));
        gl.viewport(0, 0, bb.width, bb.height);
        if let Some(l) = self.blur.loc(gl, "u_dir") {
            gl.uniform2f(Some(&l), 1.5 / tw, 0.0);
        }
        gl.active_texture(WebGl2RenderingContext::TEXTURE0);
        gl.bind_texture(WebGl2RenderingContext::TEXTURE_2D, Some(&ba.tex));
        self.draw_quad();

        gl.bind_framebuffer(WebGl2RenderingContext::FRAMEBUFFER, Some(&ba.fbo));
        gl.viewport(0, 0, ba.width, ba.height);
        if let Some(l) = self.blur.loc(gl, "u_dir") {
            gl.uniform2f(Some(&l), 0.0, 1.5 / th);
        }
        gl.bind_texture(WebGl2RenderingContext::TEXTURE_2D, Some(&bb.tex));
        self.draw_quad();

        // ---- composite to screen
        gl.bind_framebuffer(WebGl2RenderingContext::FRAMEBUFFER, None);
        gl.viewport(0, 0, scene.width, scene.height);
        gl.use_program(Some(&self.composite.program));
        if let Some(l) = self.composite.loc(gl, "u_scene") {
            gl.active_texture(WebGl2RenderingContext::TEXTURE0);
            gl.bind_texture(WebGl2RenderingContext::TEXTURE_2D, Some(&scene.tex));
            gl.uniform1i(Some(&l), 0);
        }
        if let Some(l) = self.composite.loc(gl, "u_bloom") {
            gl.active_texture(WebGl2RenderingContext::TEXTURE1);
            gl.bind_texture(WebGl2RenderingContext::TEXTURE_2D, Some(&ba.tex));
            gl.uniform1i(Some(&l), 1);
        }
        self.set_f32(&self.composite, "u_intensity", 0.9);
        self.draw_quad();

        Ok(())
    }
}

fn f32_bytes(v: &[f32]) -> Vec<u8> {
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * size_of::<f32>()).to_vec() }
}

use crate::physics::Vec3;
