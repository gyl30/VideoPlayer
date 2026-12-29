use super::{Player, VideoOverlay, Viewer, video_gl::VideoGl};
use player_core::{Overlay, YuvFrame};
use slint::{
    BorrowedOpenGLTextureBuilder, ComponentHandle, GraphicsAPI, Image, RenderingState,
    SharedPixelBuffer,
};
use std::{cell::Cell, rc::Rc};

impl From<Overlay> for VideoOverlay {
    fn from(layer: Overlay) -> Self {
        let [w, h] = layer.viewport.map(|n| n as f32);
        Self {
            source: Image::from_rgba8_premultiplied(SharedPixelBuffer::clone_from_slice(
                &layer.premultiplied_rgba,
                layer.width,
                layer.height,
            )),
            left: layer.origin[0] as f32 / w,
            top: layer.origin[1] as f32 / h,
            width: layer.width as f32 / w,
            height: layer.height as f32 / h,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Texture,
    Reset,
    Failed,
    Canvas,
}

pub(super) struct VideoOutput {
    mode: Cell<Mode>,
    pending: Cell<Option<(YuvFrame, bool)>>,
    paused_image: Cell<Option<(YuvFrame, [u32; 2])>>,
    #[cfg(feature = "gl-memory")]
    context: Cell<Option<player_core::GlShare>>,
}

impl VideoOutput {
    pub fn attach(ui: &Viewer) -> (Rc<Self>, Player) {
        let output = Rc::new(Self {
            mode: Cell::new(Mode::Texture),
            pending: Cell::new(None),
            paused_image: Cell::new(None),
            #[cfg(feature = "gl-memory")]
            context: Cell::new(None),
        });
        let video = output.clone();
        let weak = ui.as_weak();
        let mut renderer = None;
        let trace = std::env::var_os("VP_VIDEO_TRACE").is_some();
        let mut previous = None;
        #[cfg(feature = "gl-memory")]
        let mut shared = None;
        let result = ui
            .window()
            .set_rendering_notifier(move |state, api| match state {
                #[cfg(feature = "gl-memory")]
                RenderingState::RenderingSetup
                    if matches!(api, GraphicsAPI::NativeOpenGL { .. }) =>
                {
                    // SAFETY: 此时 Slint 已在当前线程绑定窗口的 GL 上下文。
                    shared = unsafe { player_core::GlShare::current_glx() };
                    video.context.set(shared.clone());
                }
                RenderingState::BeforeRendering => {
                    let (Some((frame, paused)), Some(ui)) = (video.pending.take(), weak.upgrade())
                    else {
                        return;
                    };
                    let scale = ui.window().scale_factor();
                    let size = [ui.get_video_width(), ui.get_video_height()]
                        .map(|v| (v * scale).round().max(1.) as u32);
                    let last = video.paused_image.take();
                    if paused
                        && last
                            .as_ref()
                            .is_some_and(|(prev, dst)| *dst == size && prev.same_image(&frame))
                    {
                        video.paused_image.set(last);
                        return;
                    }
                    #[cfg(feature = "gl-memory")]
                    let textures = shared.as_ref().and_then(|ctx| frame.shared_nv12(ctx));
                    #[cfg(not(feature = "gl-memory"))]
                    let textures = None;
                    match render(&mut renderer, api, &frame, textures, size) {
                        Ok(image) => {
                            if trace && previous != Some(textures.is_some()) {
                                previous = Some(textures.is_some());
                                let format = if textures.is_some() {
                                    "NV12 GLMemory"
                                } else if frame.planes().len() == 2 {
                                    "NV12"
                                } else {
                                    "I420"
                                };
                                eprintln!("YUV texture {format} {:?} -> {size:?}", frame.size());
                            }
                            ui.set_picture(image);
                            if paused {
                                video.paused_image.set(Some((frame, size)));
                            }
                        }
                        Err(error) => {
                            eprintln!("视频纹理不可用，改用软件合成：{error}");
                            video.mode.set(Mode::Failed);
                        }
                    }
                }
                RenderingState::RenderingTeardown => {
                    #[cfg(feature = "gl-memory")]
                    {
                        shared = None;
                        video.context.take();
                    }
                    if video.mode.get() != Mode::Canvas
                        && let Some(ui) = weak.upgrade()
                    {
                        ui.set_picture(Image::default());
                        ui.set_overlay(VideoOverlay::default());
                    }
                    if let Some(gl) = renderer.take() {
                        gl.destroy();
                    }
                    video.pending.take();
                    video.paused_image.take();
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
        #[cfg(feature = "gl-memory")]
        if let Some(context) = self.context.take() {
            player.set_gl_share(Some(context));
        } else if matches!(self.mode.get(), Mode::Reset | Mode::Failed) {
            player.set_gl_share(None);
        }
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
        let layer = if self.mode.get() == Mode::Texture
            && let Some((frame, layer)) = player.take_yuv_frame()
        {
            self.pending.set(Some((frame, player.state().paused)));
            ui.window().request_redraw();
            layer
        } else if let Some(frame) = player.frame() {
            self.pending.take();
            self.paused_image.take();
            ui.set_picture(Image::from_rgba8(SharedPixelBuffer::clone_from_slice(
                &frame.rgba,
                frame.width,
                frame.height,
            )));
            None
        } else {
            return;
        };
        if let Some(layer) = layer {
            ui.set_overlay(layer.into());
        } else if ui.get_overlay().width > 0. {
            ui.set_overlay(VideoOverlay::default());
        }
    }
}

fn render(
    renderer: &mut Option<VideoGl>,
    api: &GraphicsAPI,
    frame: &YuvFrame,
    textures: Option<[std::num::NonZeroU32; 2]>,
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
    let texture = gl.render(frame, textures, size)?;
    // SAFETY: 纹理由本窗口的渲染器持有，销毁上下文前先清除借用的 Image。
    let builder =
        unsafe { BorrowedOpenGLTextureBuilder::new_gl_2d_rgba_texture(texture, size.into()) };
    Ok(builder.build())
}
