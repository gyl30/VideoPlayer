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
    color = vec4(dot(rows[0], yuv), dot(rows[1], yuv), dot(rows[2], yuv), 1.0);
}
"#;

const AMBIENT: &str = r#"
in vec2 uv;
out vec4 color;
uniform sampler2D luma, chroma, source;
uniform vec4 rows[3];
uniform vec2 axis;
void main() {
    vec3 sum = vec3(0.0);
    if (axis == vec2(0.0)) {
        ivec2 size = textureSize(luma, 0);
        for (int y = 0; y < 4; ++y)
            for (int x = 0; x < 4; ++x) {
                ivec2 p = ivec2((floor(gl_FragCoord.xy)*4.0 + vec2(x,y) + 0.5)*vec2(size)/128.0);
                vec4 yuv = vec4(texelFetch(luma, p, 0).r, texelFetch(chroma, p/2, 0).rg, 1.0);
                sum += clamp(vec3(dot(rows[2], yuv), dot(rows[1], yuv), dot(rows[0], yuv)), 0.0, 1.0);
            }
        color = vec4(sum * (0.6 / 16.0), 1.0);
    } else {
        for (int i = -3; i <= 3; ++i)
            sum += texture(source, uv + axis * float(i)).rgb;
        color = vec4(sum / 7.0, 1.0);
    }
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
        let (internal, channels) = match format {
            gl::RED => (gl::R8, 1),
            gl::RG => (gl::RG8, 2),
            gl::RGBA => (gl::RGBA8, 4),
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
                    format,
                    gl::UNSIGNED_BYTE,
                    gl::PixelUnpackData::Slice(None),
                );
                self.layout = Some((size, format));
            }
            if let Some((bytes, stride)) = data {
                let row = width as usize * channels;
                if stride < row
                    || stride % channels != 0
                    || stride / channels > i32::MAX as usize
                    || row > bytes.len()
                    || (height as usize - 1) > (bytes.len() - row) / stride
                {
                    return Err("视频平面长度或步幅无效".into());
                }
                gl.pixel_store_i32(gl::UNPACK_ROW_LENGTH, (stride / channels) as i32);
                gl.tex_sub_image_2d(
                    gl::TEXTURE_2D,
                    0,
                    0,
                    0,
                    width,
                    height,
                    format,
                    gl::UNSIGNED_BYTE,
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
    program: gl::Program,
    wide: Option<gl::Program>,
    ambient: Option<gl::Program>,
    vao: Option<gl::VertexArray>,
    framebuffer: Option<gl::Framebuffer>,
    textures: Vec<Texture>,
    limit: usize,
    #[cfg(feature = "gl-memory")]
    pending_read: Option<(gl::Fence, YuvFrame)>,
}

impl VideoGl {
    pub(super) fn new(gl: gl::Context) -> Result<Self, String> {
        let v = gl.version();
        if (v.major, v.minor) < (3, if v.is_embedded { 0 } else { 3 }) {
            return Err("视频纹理需要 OpenGL 3.3 或 OpenGL ES 3.0".into());
        }
        unsafe {
            let mut this = Self {
                program: gl.create_program()?,
                wide: None,
                ambient: None,
                #[cfg(feature = "gl-memory")]
                pending_read: None,
                limit: gl.get_parameter_i32(gl::MAX_TEXTURE_SIZE) as usize,
                gl,
                vao: None,
                framebuffer: None,
                textures: Vec::new(),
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
        link(gl, self.program, FRAGMENT, false)?;
        unsafe {
            self.vao = Some(gl.create_vertex_array()?);
            self.framebuffer = Some(gl.create_framebuffer()?);
            for _ in 0..6 {
                self.textures.push(Texture {
                    name: gl.create_texture()?,
                    layout: None,
                });
            }
        }
        Ok(())
    }

    fn background(
        gl: &gl::Context,
        ambient: &mut Option<gl::Program>,
        textures: &mut Vec<Texture>,
        frame: &YuvFrame,
    ) -> Result<(), String> {
        unsafe {
            let program = match *ambient {
                Some(program) => program,
                None => {
                    let program = gl.create_program()?;
                    *ambient = Some(program);
                    link(gl, program, AMBIENT, false)?;
                    textures.push(Texture {
                        name: gl.create_texture()?,
                        layout: None,
                    });
                    program
                }
            };
            gl.use_program(Some(program));
            let loc = |name| gl.get_uniform_location(program, name);
            gl.uniform_1_i32(loc("luma").as_ref(), 0);
            gl.uniform_1_i32(loc("chroma").as_ref(), 1);
            gl.uniform_1_i32(loc("source").as_ref(), 3);
            gl.uniform_4_f32_slice(loc("rows[0]").as_ref(), frame.matrix().as_flattened());
            gl.viewport(0, 0, 32, 32);
            for (i, (dx, dy)) in [(0., 0.), (1., 0.), (0., 1.), (1., 0.), (0., 1.)]
                .into_iter()
                .enumerate()
            {
                let (target, source) = if i % 2 == 0 { (3, 6) } else { (6, 3) };
                textures[target].bind(gl, 3, [32, 32], gl::RGBA, None)?;
                gl.framebuffer_texture_2d(
                    gl::DRAW_FRAMEBUFFER,
                    gl::COLOR_ATTACHMENT0,
                    gl::TEXTURE_2D,
                    Some(textures[target].name),
                    0,
                );
                if gl.check_framebuffer_status(gl::DRAW_FRAMEBUFFER) != gl::FRAMEBUFFER_COMPLETE {
                    return Err("无法创建氛围背景纹理".into());
                }
                gl.bind_texture(gl::TEXTURE_2D, (i != 0).then_some(textures[source].name));
                gl.uniform_2_f32(loc("axis").as_ref(), dx / 32., dy / 32.);
                gl.draw_arrays(gl::TRIANGLES, 0, 3);
            }
            gl.bind_texture(gl::TEXTURE_2D, Some(textures[3].name));
        }
        Ok(())
    }

    pub(super) fn render(
        &mut self,
        frame: &YuvFrame,
        shared: Option<[NonZeroU32; 2]>,
        size: [u32; 2],
    ) -> Result<NonZeroU32, String> {
        #[cfg(feature = "gl-memory")]
        self.release_input();
        let [w, h] = frame.size();
        let [width, height] = size.map(|n| n as usize);
        if [w, h, width, height]
            .into_iter()
            .any(|n| n == 0 || n > self.limit)
        {
            return Err("视频尺寸超出纹理范围".into());
        }
        let planes = if shared.is_some() {
            Vec::new()
        } else {
            frame.planes()
        };
        if shared.is_none() && !matches!(planes.len(), 2 | 3) {
            return Err("不支持的视频平面数量".into());
        }
        let nv12 = shared.is_some() || planes.len() == 2;
        let gl = &self.gl;
        let [x, y] = frame.uv_scale();
        let dx = x / width as f32;
        let dy = y / height as f32;
        let program = if dx * w as f32 > 4.001 || dy * h as f32 > 4.001 {
            if let Some(program) = self.wide {
                program
            } else {
                let program = unsafe { gl.create_program()? };
                self.wide = Some(program);
                link(gl, program, FRAGMENT, true)?;
                program
            }
        } else {
            self.program
        };
        let dst = size.map(|n| n as i32);
        // Slint 仍可能引用前一张图，交替使用两个输出纹理。
        self.textures.swap(4, 5);
        let result = with_saved_state(gl, || unsafe {
            gl.bind_vertex_array(self.vao);
            gl.bind_framebuffer(gl::DRAW_FRAMEBUFFER, self.framebuffer);
            self.textures[4].bind(gl, 0, dst, gl::RGBA, None)?;
            let output = self.textures[4].name;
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
            for (i, plane) in planes.iter().enumerate() {
                let dimensions = if i == 0 {
                    [w, h]
                } else {
                    [w.div_ceil(2), h.div_ceil(2)]
                };
                let format = if nv12 && i == 1 { gl::RG } else { gl::RED };
                self.textures[i].bind(
                    gl,
                    i as u32,
                    dimensions.map(|n| n as i32),
                    format,
                    Some((plane.data, plane.stride)),
                )?;
            }
            if let Some(ids) = shared {
                for (i, id) in ids.into_iter().enumerate() {
                    gl.active_texture(gl::TEXTURE0 + i as u32);
                    gl.bind_texture(gl::TEXTURE_2D, Some(gl::NativeTexture(id)));
                }
                if x > 1. || y > 1. {
                    Self::background(gl, &mut self.ambient, &mut self.textures, frame)?;
                    gl.framebuffer_texture_2d(
                        gl::DRAW_FRAMEBUFFER,
                        gl::COLOR_ATTACHMENT0,
                        gl::TEXTURE_2D,
                        Some(output),
                        0,
                    );
                    gl.viewport(0, 0, dst[0], dst[1]);
                }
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
            gl.use_program(Some(program));
            let loc = |name| gl.get_uniform_location(program, name);
            for (name, unit) in [("luma", 0), ("chroma", 1), ("vPlane", 2), ("ambient", 3)] {
                gl.uniform_1_i32(loc(name).as_ref(), unit);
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
            Ok(output.0)
        });
        #[cfg(feature = "gl-memory")]
        if shared.is_some() {
            // 窗口交换会提交绘制。保留最多一帧，避免解码器在 GPU 读取完成前复用纹理。
            unsafe {
                match gl.fence_sync(gl::SYNC_GPU_COMMANDS_COMPLETE, 0) {
                    Ok(fence) => self.pending_read = Some((fence, frame.clone())),
                    Err(_) => gl.finish(),
                }
            }
        }
        result
    }

    #[cfg(feature = "gl-memory")]
    fn release_input(&mut self) {
        if let Some((fence, _frame)) = self.pending_read.take() {
            unsafe {
                let status = self
                    .gl
                    .client_wait_sync(fence, gl::SYNC_FLUSH_COMMANDS_BIT, 0);
                if !matches!(status, gl::ALREADY_SIGNALED | gl::CONDITION_SATISFIED) {
                    self.gl.finish();
                }
                self.gl.delete_sync(fence);
            }
        }
    }

    // 仅在原 GL 上下文仍为当前上下文时释放。窗口异常销毁时不能在 Drop 中调用 GL。
    pub(super) fn destroy(mut self) {
        #[cfg(feature = "gl-memory")]
        self.release_input();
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
            if let Some(program) = self.wide {
                self.gl.delete_program(program);
            }
            if let Some(program) = self.ambient {
                self.gl.delete_program(program);
            }
            self.gl.delete_program(self.program);
        }
    }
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
