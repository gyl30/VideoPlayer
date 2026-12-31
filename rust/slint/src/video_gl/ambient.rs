use super::{Texture, link};
use glow::{self as gl, HasContext};

// 对齐 player_core::ambient 的 32×32 网格、4×4 采样和两轮可分离模糊。
const FRAGMENT: &str = r#"
out vec4 color;
uniform sampler2D luma, chroma, sourceGrid;
uniform vec4 rows[3];
uniform int passIndex;

void main() {
    ivec2 cell = ivec2(gl_FragCoord.xy);
    vec3 sum = vec3(0.0);
    if (passIndex == 0) {
        ivec2 size = textureSize(luma, 0);
        for (int y = 0; y < 4; ++y)
            for (int x = 0; x < 4; ++x) {
                ivec2 p = ((cell * 4 + ivec2(x,y)) * 2 + 1) * size / 256;
                vec4 yuv = vec4(texelFetch(luma, p, 0).r, texelFetch(chroma, p/2, 0).rg, 1.0);
                vec3 bgr = vec3(dot(rows[2], yuv), dot(rows[1], yuv), dot(rows[0], yuv));
                sum += clamp(bgr, 0.0, 1.0);
            }
        color = vec4(sum / 16.0, 1.0);
    } else {
        ivec2 axis = passIndex % 2 == 1 ? ivec2(1,0) : ivec2(0,1);
        for (int i = -3; i <= 3; ++i)
            sum += texelFetch(sourceGrid, clamp(cell + i*axis, ivec2(0), ivec2(31)), 0).rgb;
        color = vec4(sum * ((passIndex == 4 ? 0.6 : 1.0) / 7.0), 1.0);
    }
}
"#;

pub(super) fn render(
    gl: &gl::Context,
    program: &mut Option<gl::Program>,
    textures: &mut [Texture],
    rows: &[[f32; 4]; 3],
) -> Result<(), String> {
    unsafe {
        let shader = match *program {
            Some(p) => p,
            None => {
                let p = gl.create_program()?;
                *program = Some(p);
                link(gl, p, FRAGMENT, false)?;
                p
            }
        };
        for index in [3, 6] {
            textures[index].bind(gl, 3, [32, 32], gl::RGBA, None)?;
        }
        gl.viewport(0, 0, 32, 32);
        gl.use_program(Some(shader));
        let loc = |name| gl.get_uniform_location(shader, name);
        gl.uniform_1_i32(loc("luma").as_ref(), 0);
        gl.uniform_1_i32(loc("chroma").as_ref(), 1);
        gl.uniform_1_i32(loc("sourceGrid").as_ref(), 3);
        gl.uniform_4_f32_slice(loc("rows[0]").as_ref(), rows.as_flattened());
        let pass = loc("passIndex");
        for i in 0..5 {
            let output = textures[if i % 2 == 0 { 3 } else { 6 }].name;
            gl.framebuffer_texture_2d(
                gl::DRAW_FRAMEBUFFER,
                gl::COLOR_ATTACHMENT0,
                gl::TEXTURE_2D,
                Some(output),
                0,
            );
            gl.uniform_1_i32(pass.as_ref(), i);
            gl.draw_arrays(gl::TRIANGLES, 0, 3);
            gl.bind_texture(gl::TEXTURE_2D, Some(output));
        }
    }
    Ok(())
}
