use super::{Player, Viewer, video_gl::VideoGl};
use player_core::YuvFrame;
use slint::{
    BorrowedOpenGLTextureBuilder, ComponentHandle, GraphicsAPI, Image, RenderingState,
    SharedPixelBuffer,
};
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Texture,
    Reset,
    Failed,
    Canvas,
}

pub(super) struct VideoOutput {
    mode: Cell<Mode>,
    pending: Cell<Option<YuvFrame>>,
}

impl VideoOutput {
    pub fn attach(ui: &Viewer) -> (Rc<Self>, Player) {
        let output = Rc::new(Self {
            mode: Cell::new(Mode::Texture),
            pending: Cell::new(None),
        });
        let video = output.clone();
        let weak = ui.as_weak();
        let mut renderer = None;
        let mut trace = std::env::var_os("VP_VIDEO_TRACE").is_some();
        let result = ui
            .window()
            .set_rendering_notifier(move |state, api| match state {
                RenderingState::BeforeRendering => {
                    let (Some(frame), Some(ui)) = (video.pending.take(), weak.upgrade()) else {
                        return;
                    };
                    let scale = ui.window().scale_factor();
                    let size = [ui.get_video_width(), ui.get_video_height()]
                        .map(|v| (v * scale).round().max(1.) as u32);
                    match render(&mut renderer, api, &frame, size) {
                        Ok(image) => {
                            if std::mem::take(&mut trace) {
                                let format = if frame.planes().len() == 2 {
                                    "NV12"
                                } else {
                                    "I420"
                                };
                                eprintln!("YUV texture {format} {:?} -> {size:?}", frame.size());
                            }
                            ui.set_picture(image);
                        }
                        Err(error) => {
                            eprintln!("视频纹理不可用，改用软件合成：{error}");
                            video.mode.set(Mode::Failed);
                        }
                    }
                }
                RenderingState::RenderingTeardown => {
                    if video.mode.get() != Mode::Canvas
                        && let Some(ui) = weak.upgrade()
                    {
                        ui.set_picture(Image::default());
                    }
                    if let Some(gl) = renderer.take() {
                        gl.destroy();
                    }
                    video.pending.take();
                    if video.mode.get() == Mode::Texture {
                        video.mode.set(Mode::Reset);
                    }
                }
                _ => {}
            });
        let player = if result.is_ok() {
            Player::new_with_yuv("slint")
        } else {
            output.mode.set(Mode::Canvas);
            Player::new("slint")
        };
        (output, player)
    }

    pub fn update(&self, ui: &Viewer, player: &mut Player) {
        match self.mode.get() {
            Mode::Reset => {
                player.invalidate_frame();
                self.mode.set(Mode::Texture);
            }
            Mode::Failed => {
                player.disable_yuv();
                self.mode.set(Mode::Canvas);
            }
            _ => {}
        }
        if self.mode.get() == Mode::Texture
            && let Some(frame) = player.take_yuv_frame()
        {
            self.pending.set(Some(frame));
            ui.window().request_redraw();
        } else if let Some(frame) = player.frame() {
            self.pending.take();
            ui.set_picture(Image::from_rgba8(SharedPixelBuffer::clone_from_slice(
                &frame.rgba,
                frame.width,
                frame.height,
            )));
        }
    }
}

fn render(
    renderer: &mut Option<VideoGl>,
    api: &GraphicsAPI,
    frame: &YuvFrame,
    size: [u32; 2],
) -> Result<Image, String> {
    let gl = match renderer {
        Some(gl) => gl,
        None => {
            let GraphicsAPI::NativeOpenGL { get_proc_address } = api else {
                return Err("当前窗口没有 OpenGL 上下文".into());
            };
            // SAFETY: Slint 在此窗口的当前上下文中调用 BeforeRendering。
            let context = unsafe { glow::Context::from_loader_function_cstr(get_proc_address) };
            renderer.insert(VideoGl::new(context)?)
        }
    };
    let texture = gl.render(frame, size)?;
    // SAFETY: 纹理由本窗口的渲染器持有，销毁上下文前先清除借用的 Image。
    let builder =
        unsafe { BorrowedOpenGLTextureBuilder::new_gl_2d_rgba_texture(texture, size.into()) };
    Ok(builder.build())
}
