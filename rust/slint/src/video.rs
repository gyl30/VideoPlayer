use super::{Player, VideoOverlay, Viewer, video_gl::VideoGl};
use player_core::{Overlay, YuvFrame};
use slint::{
    BorrowedOpenGLTextureBuilder, ComponentHandle, GraphicsAPI, Image, RenderingState,
    SharedPixelBuffer, winit_030::WinitWindowAccessor,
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
    started: Cell<bool>,
    release: Cell<bool>,
    pending: Cell<Option<(YuvFrame, bool)>>,
    paused_image: Cell<Option<(YuvFrame, [u32; 2])>>,
}

impl VideoOutput {
    pub fn rendering_started(&self) -> bool {
        self.started.get()
    }

    pub fn new() -> Rc<Self> {
        Rc::new(Self {
            mode: Cell::new(Mode::Texture),
            started: Cell::new(false),
            release: Cell::new(false),
            pending: Cell::new(None),
            paused_image: Cell::new(None),
        })
    }

    pub fn attach(self: &Rc<Self>, ui: &Viewer) -> Player {
        let video = self.clone();
        let weak = ui.as_weak();
        let mut renderer: Option<VideoGl> = None;
        let result = ui
            .window()
            .set_rendering_notifier(move |state, api| match state {
                RenderingState::RenderingSetup => video.started.set(true),
                RenderingState::BeforeRendering => {
                    if video.release.replace(false)
                        && let Some(gl) = renderer.take()
                    {
                        gl.destroy();
                    }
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
                    match render(&mut renderer, api, &frame, size) {
                        Ok(image) => {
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
        if let Err(error) = result {
            if std::env::var_os("VP_VIDEO_TRACE").is_some() {
                eprintln!("渲染回调不可用，使用软件合成：{error}");
            }
            self.mode.set(Mode::Canvas);
        }
        let weak = ui.as_weak();
        Player::with_wakeup("slint", self.mode.get() == Mode::Texture, move || {
            let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_wake_player());
        })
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
        let layer = if self.mode.get() == Mode::Texture
            && let Some((frame, layer)) = player.take_yuv_frame()
        {
            self.release.set(false);
            let state = player.state();
            let immediate = state.paused || (state.fullscreen && frame.native().is_some());
            self.pending.set(Some((frame, state.paused)));
            // 暂停定位与全屏硬解帧都已就绪，直接通知窗口，省去一次 Slint 刷新等待。
            let window = ui.window();
            if !immediate || window.with_winit_window(|w| w.request_redraw()).is_none() {
                window.request_redraw();
            }
            layer
        } else if let Some(frame) = player.frame() {
            self.release
                .set(!player.state().video || self.mode.get() == Mode::Canvas);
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
