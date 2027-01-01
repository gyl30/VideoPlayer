mod ambient;
use glow::{self as gl, HasContext};
use player_core::YuvFrame;
use std::num::NonZeroU32;

const VERTEX: &str = r#"
out vec2 uv;
void main() {
    uv = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
    gl_Position = vec4(2.0 * uv - 1.0, 0.0, 1.0);
}
"#;

const FRAGMENT: &str = r#"
in vec2 uv;
out vec4 color;
uniform sampler2D luma, chroma, vPlane, ambient;
uniform bool nv12;
uniform vec4 rows[3];
uniform vec4 chromaTransform;
uniform vec2 scale, footprint;
#ifdef WIDE_FILTER

vec2 filtered(sampler2D plane, vec2 p, vec2 span) {
    vec2 extent = span * vec2(textureSize(plane, 0));
    ivec2 taps = ivec2(clamp(ceil(extent * 0.5), 1.0, 8.0));
    vec2 result = vec2(0.);
    for (int y = 0; y < taps.y; ++y)
        for (int x = 0; x < taps.x; ++x) {
            vec2 delta = (vec2(x, y) + 0.5) / vec2(taps) - 0.5;
            result += texture(plane, p + delta * span).rg;
        }
    return result / float(taps.x * taps.y);
}

#else
float lumaSample(vec2 p) {
    vec2 o = step(vec2(2.001), footprint * vec2(textureSize(luma, 0))) * footprint * 0.25;
    if (all(equal(o, vec2(0.)))) return texture(luma, p).r;
    vec2 d = vec2(o.x, -o.y);
    return 0.25 * (texture(luma, p - o).r + texture(luma, p + o).r
                 + texture(luma, p - d).r + texture(luma, p + d).r);
}
#endif

void main() {
    vec2 p = (uv - 0.5) * scale + 0.5;
    if (any(greaterThan(abs(p - 0.5), vec2(0.5)))) {
        color = vec4(texture(ambient, uv).bgr, 1.0);
        return;
    }
    vec2 cp = p * chromaTransform.xy + chromaTransform.zw;
#ifdef WIDE_FILTER
    float y = filtered(luma, p, footprint).r;
    vec2 cs = footprint * chromaTransform.xy;
    vec2 c = filtered(chroma, cp, cs);
    if (!nv12) c.y = filtered(vPlane, cp, cs).r;
#else
    float y = lumaSample(p);
    vec2 c = texture(chroma, cp).rg;
    if (!nv12) c.y = texture(vPlane, cp).r;
#endif
    vec4 yuv = vec4(y, c, 1.0);
    vec3 rgb = vec3(dot(rows[0], yuv), dot(rows[1], yuv), dot(rows[2], yuv));
#ifdef HDR10
    rgb = toneMap(rgb);
#endif
    color = vec4(rgb, 1.0);
}
"#;

fn link(gl: &gl::Context, program: gl::Program, fragment: &str, wide: bool) -> Result<(), String> {
    let filter = if wide { "#define WIDE_FILTER\n" } else { "" };
    let header = if gl.version().is_embedded {
        "#version 300 es\nprecision highp float;\nprecision highp sampler2D;\n"
    } else {
        "#version 330 core\n"
    };
    unsafe {
        for (kind, source) in [(gl::VERTEX_SHADER, VERTEX), (gl::FRAGMENT_SHADER, fragment)] {
            let shader = gl.create_shader(kind)?;
            gl.shader_source(shader, &format!("{header}{filter}{source}"));
            gl.compile_shader(shader);
            if !gl.get_shader_compile_status(shader) {
                let reason = gl.get_shader_info_log(shader);
                gl.delete_shader(shader);
                return Err(reason);
            }
            gl.attach_shader(program, shader);
            gl.delete_shader(shader);
        }
        gl.link_program(program);
        if !gl.get_program_link_status(program) {
            return Err(gl.get_program_info_log(program));
        }
    }
    Ok(())
}

struct Texture {
    name: gl::Texture,
    layout: Option<([i32; 2], u32)>,
}

impl Texture {
    fn bind(
        &mut self,
        gl: &gl::Context,
        unit: u32,
        size: [i32; 2],
        format: u32,
        data: Option<(&[u8], usize)>,
    ) -> Result<(), String> {
        let [width, height] = size;
        let (internal, external, kind, pixel_bytes) = match format {
            gl::RED => (gl::R8, gl::RED, gl::UNSIGNED_BYTE, 1),
            gl::R16 => (gl::R16, gl::RED, gl::UNSIGNED_SHORT, 2),
            gl::RG => (gl::RG8, gl::RG, gl::UNSIGNED_BYTE, 2),
            gl::RGBA => (gl::RGBA8, gl::RGBA, gl::UNSIGNED_BYTE, 4),
            _ => unreachable!(),
        };
        unsafe {
            gl.active_texture(gl::TEXTURE0 + unit);
            gl.bind_texture(gl::TEXTURE_2D, Some(self.name));
            if self.layout != Some((size, format)) {
                gl.tex_parameter_i32(gl::TEXTURE_2D, gl::TEXTURE_MIN_FILTER, gl::LINEAR as i32);
                gl.tex_parameter_i32(gl::TEXTURE_2D, gl::TEXTURE_MAG_FILTER, gl::LINEAR as i32);
                gl.tex_parameter_i32(gl::TEXTURE_2D, gl::TEXTURE_WRAP_S, gl::CLAMP_TO_EDGE as i32);
                gl.tex_parameter_i32(gl::TEXTURE_2D, gl::TEXTURE_WRAP_T, gl::CLAMP_TO_EDGE as i32);
                gl.tex_image_2d(
                    gl::TEXTURE_2D,
                    0,
                    internal as i32,
                    width,
                    height,
                    0,
                    external,
                    kind,
                    gl::PixelUnpackData::Slice(None),
                );
                self.layout = Some((size, format));
            }
            if let Some((bytes, stride)) = data {
                let row = width as usize * pixel_bytes;
                if stride < row
                    || stride % pixel_bytes != 0
                    || stride / pixel_bytes > i32::MAX as usize
                    || row > bytes.len()
                    || (height as usize - 1) > (bytes.len() - row) / stride
                {
                    return Err("视频平面长度或步幅无效".into());
                }
                gl.pixel_store_i32(gl::UNPACK_ROW_LENGTH, (stride / pixel_bytes) as i32);
                gl.tex_sub_image_2d(
                    gl::TEXTURE_2D,
                    0,
                    0,
                    0,
                    width,
                    height,
                    external,
                    kind,
                    gl::PixelUnpackData::Slice(Some(bytes)),
                );
            }
        }
        Ok(())
    }
}

// 仅在 Slint 的渲染回调中创建、使用和销毁，期间窗口的 GL 上下文必须保持当前。
pub(super) struct VideoGl {
    gl: gl::Context,
    programs: [[Option<gl::Program>; 2]; 2],
    ambient: Option<gl::Program>,
    vao: Option<gl::VertexArray>,
    framebuffer: Option<gl::Framebuffer>,
    textures: Vec<Texture>,
    upload: player_core::TextureUpload,
    limit: usize,
    trace: bool,
    last_upload: Option<&'static str>,
}

impl VideoGl {
    pub(super) fn new(gl: gl::Context) -> Result<Self, String> {
        let v = gl.version();
        let api = if v.is_embedded { "OpenGL ES" } else { "OpenGL" };
        let trace = std::env::var_os("VP_VIDEO_TRACE").is_some();
        if trace {
            // SAFETY: Slint 已在当前线程激活此窗口的上下文。
            let renderer = unsafe { gl.get_parameter_string(gl::RENDERER) };
            eprintln!(
                "视频上下文 {api} {}.{}，渲染器 {renderer}",
                v.major, v.minor
            );
        }
        if (v.major, v.minor) < (3, if v.is_embedded { 0 } else { 3 }) {
            return Err(format!(
                "当前为 {api} {}.{}，视频纹理需要 OpenGL 3.3 或 OpenGL ES 3.0",
                v.major, v.minor
            ));
        }
        unsafe {
            let mut this = Self {
                trace,
                last_upload: None,
                programs: [[None; 2]; 2],
                ambient: None,
                limit: gl.get_parameter_i32(gl::MAX_TEXTURE_SIZE) as usize,
                gl,
                vao: None,
                framebuffer: None,
                textures: Vec::new(),
                upload: Default::default(),
            };
            if let Err(error) = this.init() {
                this.destroy();
                return Err(error);
            }
            Ok(this)
        }
    }

    fn init(&mut self) -> Result<(), String> {
        let gl = &self.gl;
        unsafe {
            self.vao = Some(gl.create_vertex_array()?);
            self.framebuffer = Some(gl.create_framebuffer()?);
            for _ in 0..7 {
                self.textures.push(Texture {
                    name: gl.create_texture()?,
                    layout: None,
                });
            }
        }
        Ok(())
    }

    pub(super) fn render(
        &mut self,
        frame: &YuvFrame,
        size: [u32; 2],
    ) -> Result<NonZeroU32, String> {
        let [w, h] = frame.size();
        let [width, height] = size.map(|n| n as usize);
        if [w, h, width, height]
            .into_iter()
            .any(|n| n == 0 || n > self.limit)
        {
            return Err("视频尺寸超出纹理范围".into());
        }
        let gl = &self.gl;
        let [x, y] = frame.uv_scale();
        let dx = x / width as f32;
        let dy = y / height as f32;
        let wide = dx * w as f32 > 4.001 || dy * h as f32 > 4.001;
        let hdr = frame.hdr10();
        let slot = &mut self.programs[hdr.is_some() as usize][wide as usize];
        let program = if let Some(program) = *slot {
            program
        } else {
            let source = if hdr.is_some() {
                concat!("#define HDR10\n", include_str!("video_gl/hdr.glsl")).to_owned() + FRAGMENT
            } else {
                FRAGMENT.to_owned()
            };
            let program = unsafe { gl.create_program()? };
            if let Err(error) = link(gl, program, &source, wide) {
                unsafe { gl.delete_program(program) };
                return Err(error);
            }
            *slot = Some(program);
            program
        };
        let dst = size.map(|n| n as i32);
        // Slint 仍可能引用前一张图，交替使用两个输出纹理。
        self.textures.swap(4, 5);
        with_saved_state(gl, || unsafe {
            gl.bind_vertex_array(self.vao);
            gl.bind_framebuffer(gl::DRAW_FRAMEBUFFER, self.framebuffer);
            self.textures[4].bind(gl, 0, dst, gl::RGBA, None)?;
            let output = self.textures[4].name;
            let nv12 = upload_planes(gl, &mut self.textures, &mut self.upload, frame)?;
            let native = frame.native().is_some();
            if native && (x > 1. || y > 1.) {
                ambient::render(gl, &mut self.ambient, &mut self.textures, &frame.matrix())?;
            } else if let Some(bg) = frame.background() {
                let size = bg.size();
                self.textures[3].bind(
                    gl,
                    3,
                    size.map(|n| n as i32),
                    gl::RGBA,
                    Some((bg.as_ref(), size[0] * 4)),
                )?;
            }
            gl.framebuffer_texture_2d(
                gl::DRAW_FRAMEBUFFER,
                gl::COLOR_ATTACHMENT0,
                gl::TEXTURE_2D,
                Some(output),
                0,
            );
            if gl.check_framebuffer_status(gl::DRAW_FRAMEBUFFER) != gl::FRAMEBUFFER_COMPLETE {
                return Err("无法创建视频渲染目标".into());
            }
            gl.viewport(0, 0, dst[0], dst[1]);
            gl.use_program(Some(program));
            let loc = |name| gl.get_uniform_location(program, name);
            for (name, unit) in [("luma", 0), ("chroma", 1), ("vPlane", 2), ("ambient", 3)] {
                gl.uniform_1_i32(loc(name).as_ref(), unit);
            }
            if let Some((hlg, peak)) = hdr {
                gl.uniform_1_f32(loc("peak").as_ref(), peak);
                gl.uniform_1_i32(loc("hlg").as_ref(), hlg as i32);
            }
            gl.uniform_1_i32(loc("nv12").as_ref(), nv12 as i32);
            gl.uniform_4_f32_slice(loc("rows[0]").as_ref(), frame.matrix().as_flattened());
            gl.uniform_2_f32(loc("scale").as_ref(), x, y);
            gl.uniform_2_f32(loc("footprint").as_ref(), dx, dy);
            gl.uniform_4_f32_slice(loc("chromaTransform").as_ref(), &frame.chroma_transform());
            gl.draw_arrays(gl::TRIANGLES, 0, 3);
            let error = gl.get_error();
            if error != gl::NO_ERROR {
                return Err(format!("视频渲染错误 {error:#x}"));
            }
            if self.trace {
                let upload = if native {
                    "NV12 (CUDA)"
                } else if hdr.is_some() {
                    "YUV420P10 (HDR)"
                } else if nv12 {
                    "NV12 (主存)"
                } else {
                    "I420 (主存)"
                };
                if self.last_upload != Some(upload) {
                    eprintln!("YUV texture {upload} {w}×{h} -> {size:?}");
                    self.last_upload = Some(upload);
                }
            }
            Ok(output.0)
        })
    }

    // 仅在原 GL 上下文仍为当前上下文时释放。窗口异常销毁时不能在 Drop 中调用 GL。
    pub(super) fn destroy(mut self) {
        self.upload.clear();
        unsafe {
            for texture in self.textures.drain(..) {
                self.gl.delete_texture(texture.name);
            }
            if let Some(fbo) = self.framebuffer {
                self.gl.delete_framebuffer(fbo);
            }
            if let Some(vao) = self.vao {
                self.gl.delete_vertex_array(vao);
            }
            for program in self
                .programs
                .into_iter()
                .flatten()
                .flatten()
                .chain(self.ambient)
            {
                self.gl.delete_program(program);
            }
        }
    }
}

fn upload_planes(
    gl: &gl::Context,
    textures: &mut [Texture],
    upload: &mut player_core::TextureUpload,
    frame: &YuvFrame,
) -> Result<bool, String> {
    let [w, h] = frame.size();
    let full = [w as i32, h as i32];
    let half = [w.div_ceil(2) as i32, h.div_ceil(2) as i32];
    if let Some(native) = frame.native() {
        if textures[0].layout != Some((full, gl::RED)) || textures[1].layout != Some((half, gl::RG))
        {
            upload.clear();
        }
        textures[0].bind(gl, 0, full, gl::RED, None)?;
        textures[1].bind(gl, 1, half, gl::RG, None)?;
        let ids = [textures[0].name.0.get(), textures[1].name.0.get()];
        // SAFETY: 本上下文独占这两张纹理。切换布局和销毁纹理前先注销。
        unsafe {
            if gl.get_error() != gl::NO_ERROR {
                return Err("分配视频纹理失败".into());
            }
            if upload.upload(native, ids) {
                return Ok(true);
            }
        }
    }
    upload.clear();
    let planes = frame.planes();
    if !matches!(planes.len(), 2 | 3) {
        return Err("不支持的视频平面数量".into());
    }
    let nv12 = planes.len() == 2;
    for (i, plane) in planes.iter().enumerate() {
        let dimensions = if i == 0 { full } else { half };
        let format = if frame.hdr10().is_some() {
            gl::R16
        } else if nv12 && i == 1 {
            gl::RG
        } else {
            gl::RED
        };
        textures[i].bind(
            gl,
            i as u32,
            dimensions,
            format,
            Some((plane.data, plane.stride)),
        )?;
    }
    Ok(nv12)
}

fn with_saved_state<T>(gl: &gl::Context, draw: impl FnOnce() -> T) -> T {
    unsafe {
        let program = gl.get_parameter_program(gl::CURRENT_PROGRAM);
        let vao = gl.get_parameter_vertex_array(gl::VERTEX_ARRAY_BINDING);
        let fbo = gl.get_parameter_framebuffer(gl::DRAW_FRAMEBUFFER_BINDING);
        let mut viewport = [0; 4];
        gl.get_parameter_i32_slice(gl::VIEWPORT, &mut viewport);
        let [r, g, b, a] = gl.get_parameter_bool_array::<4>(gl::COLOR_WRITEMASK);
        let flags = [
            gl::BLEND,
            gl::SCISSOR_TEST,
            gl::CULL_FACE,
            gl::DEPTH_TEST,
            gl::STENCIL_TEST,
            gl::RASTERIZER_DISCARD,
        ]
        .map(|cap| (cap, gl.is_enabled(cap)));
        let unpack = [
            gl::UNPACK_ALIGNMENT,
            gl::UNPACK_ROW_LENGTH,
            gl::UNPACK_SKIP_PIXELS,
            gl::UNPACK_SKIP_ROWS,
        ]
        .map(|key| (key, gl.get_parameter_i32(key)));
        let pbo = gl.get_parameter_buffer(gl::PIXEL_UNPACK_BUFFER_BINDING);
        let active = gl.get_parameter_i32(gl::ACTIVE_TEXTURE);
        let units = [0, 1, 2, 3].map(|i| {
            gl.active_texture(gl::TEXTURE0 + i);
            let texture = gl.get_parameter_texture(gl::TEXTURE_BINDING_2D);
            let sampler = gl.get_parameter_sampler(gl::SAMPLER_BINDING);
            gl.bind_sampler(i, None);
            gl.bind_texture(gl::TEXTURE_2D, None);
            (i, texture, sampler)
        });
        gl.color_mask(true, true, true, true);
        for (cap, on) in flags {
            if on {
                gl.disable(cap);
            }
        }
        gl.bind_buffer(gl::PIXEL_UNPACK_BUFFER, None);
        gl.pixel_store_i32(gl::UNPACK_ALIGNMENT, 1);
        gl.pixel_store_i32(gl::UNPACK_SKIP_ROWS, 0);
        gl.pixel_store_i32(gl::UNPACK_SKIP_PIXELS, 0);
        let result = draw();
        for (i, texture, sampler) in units {
            gl.active_texture(gl::TEXTURE0 + i);
            gl.bind_texture(gl::TEXTURE_2D, texture);
            gl.bind_sampler(i, sampler);
        }
        gl.active_texture(active as u32);
        gl.bind_buffer(gl::PIXEL_UNPACK_BUFFER, pbo);
        for (key, value) in unpack {
            gl.pixel_store_i32(key, value);
        }
        for (cap, on) in flags {
            if on {
                gl.enable(cap);
            }
        }
        gl.color_mask(r, g, b, a);
        gl.viewport(viewport[0], viewport[1], viewport[2], viewport[3]);
        gl.bind_framebuffer(gl::DRAW_FRAMEBUFFER, fbo);
        gl.bind_vertex_array(vao);
        gl.use_program(program);
        result
    }
}
