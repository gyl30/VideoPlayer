use super::decoder::Decode;
use gst_gl::{
    GLContext, GLDisplay, GLDisplayType, GLFormat, GLPlatform, GLSyncMeta, GLTextureTarget,
    GLVideoFrameRef, prelude::*,
};
use gst_video::{VideoFormat, VideoInfo};
use std::num::NonZeroU32;

#[derive(Clone)]
pub struct GlShare {
    display: GLDisplay,
    context: GLContext,
}

impl GlShare {
    /// # Safety
    /// 只能在窗口 OpenGL 或 OpenGL ES 上下文已绑定的线程中调用。
    pub unsafe fn current_glx() -> Option<Self> {
        if std::env::var_os("GST_GL_PLATFORM").as_deref() != Some(std::ffi::OsStr::new("glx")) {
            return None;
        }
        gst::init().ok()?;
        let display = GLDisplay::with_type(GLDisplayType::X11)?;
        let handle = GLContext::current_gl_context(GLPlatform::GLX);
        if handle == 0 {
            return None;
        }
        // SAFETY: 窗口上下文仅在本次回调内借用。传给播放管线的是独立的共享上下文。
        let window = unsafe {
            GLContext::new_wrapped(
                &display,
                handle,
                GLPlatform::GLX,
                GLContext::current_gl_api(GLPlatform::GLX).0,
            )?
        };
        window.activate(true).ok()?;
        let created = window
            .fill_info()
            .ok()
            .and_then(|_| GLDisplay::create_context(&display.object_lock(), Some(&window)).ok());
        window.activate(false).ok()?;
        let context = created?;
        Some(Self { display, context })
    }

    pub(super) fn configure(&self, pipeline: &gst::Element) {
        let display = gst::Context::new(gst_gl::GL_DISPLAY_CONTEXT_TYPE, true);
        display.set_gl_display(&self.display);
        pipeline.set_context(&display);
        let mut app = gst::Context::new("gst.gl.app_context", true);
        app.make_mut().structure_mut().set("context", &self.context);
        pipeline.set_context(&app);
    }
}

pub(super) fn nv12_caps() -> gst::Caps {
    let mut gl = gst::Caps::builder("video/x-raw")
        .features(["memory:GLMemory"])
        .field("format", "NV12")
        .field("texture-target", "2D")
        .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
        .build();
    gl.make_mut().append(super::video_caps(true, true));
    gl
}

impl crate::Player {
    pub(crate) fn recover_gl_mapping(&mut self) {
        if self.opts.gl.is_some()
            && let Some(picture) = self
                .session
                .as_ref()
                .and_then(|session| session.picture.as_ref())
            && let super::Pixels::Yuv(yuv) = &picture.bgra
            && yuv.mapping_failed()
        {
            self.set_gl_share(None);
        }
    }

    pub fn set_gl_share(&mut self, share: Option<GlShare>) {
        if let Some(session) = &mut self.session
            && session.decode == Decode::PreferHardware
            && self.opts.yuv
        {
            let caps = match &share {
                Some(share) => {
                    share.configure(&session.pipeline);
                    nv12_caps()
                }
                None => super::video_caps(true, true),
            };
            if !session.audio_only
                && let Err(error) = super::apply_video_caps(&session.sink, &caps)
            {
                eprintln!("切换 GL 纹理共享失败：{error}");
                self.opts.gl = None;
                return;
            }
            session.display_caps = caps;
        }
        self.opts.gl = share;
    }
}

pub(super) struct Native {
    pub info: VideoInfo,
    pub buffer: gst::Buffer,
}

impl Native {
    pub(super) fn from_sample(sample: &gst::Sample, info: &VideoInfo) -> Option<Self> {
        if info.format() != VideoFormat::Nv12
            || !sample.caps()?.features(0)?.contains("memory:GLMemory")
        {
            return None;
        }
        Some(Self {
            info: info.clone(),
            buffer: sample.buffer_owned()?,
        })
    }

    pub(super) fn texture_ids(&self, share: &GlShare) -> Option<[NonZeroU32; 2]> {
        let mapped = GLVideoFrameRef::from_buffer_ref_readable(&self.buffer, &self.info).ok()?;
        let y = mapped.memory(0).ok()?;
        let uv = mapped.memory(1).ok()?;
        let producer = y.context();
        if !matches!(y.texture_format(), GLFormat::Red | GLFormat::R8)
            || !matches!(uv.texture_format(), GLFormat::Rg | GLFormat::Rg8)
        {
            return None;
        }
        if !share.context.can_share(producer) || producer != uv.context() {
            return None;
        }
        for (i, plane) in [y, uv].iter().enumerate() {
            if plane.texture_target() != GLTextureTarget::_2d
                || plane.texture_width() != self.info.comp_width(i as u8) as i32
                || plane.texture_height() != self.info.comp_height(i as u8) as i32
            {
                return None;
            }
        }
        if let Some(sync) = self.buffer.meta::<GLSyncMeta>() {
            sync.wait_cpu(producer);
        } else {
            // NVDEC 1.20 不会附带同步元数据。让生产端提交栅栏，再等待其完成。
            let mut fence = gst::Buffer::new();
            let meta = GLSyncMeta::add(fence.make_mut(), producer);
            meta.set_sync_point(producer);
            meta.wait_cpu(producer);
        }
        Some([
            NonZeroU32::new(y.texture_id())?,
            NonZeroU32::new(uv.texture_id())?,
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_textures_preserve_all_host_formats() {
        gst::init().unwrap();
        let caps = nv12_caps();
        assert!(super::super::video_caps(true, true).is_subset(&caps));
        assert!(caps.features(0).unwrap().contains("memory:GLMemory"));
        for (format, supported) in [("NV12", true), ("I420", false)] {
            let gl = gst::Caps::builder("video/x-raw")
                .features(["memory:GLMemory"])
                .field("format", format)
                .field("texture-target", "2D")
                .build();
            assert_eq!(caps.can_intersect(&gl), supported);
        }
    }

    #[test]
    fn rejected_gl_to_host_switch_preserves_the_active_caps() {
        gst::init().unwrap();
        let previous = nv12_caps();
        let sink = gst_app::AppSink::builder().caps(&previous).build();
        let pad = sink.static_pad("sink").unwrap();
        pad.set_active(true).unwrap();
        let active = gst::Caps::builder("video/x-raw")
            .features(["memory:GLMemory"])
            .field("format", "NV12")
            .field("texture-target", "2D")
            .build();
        pad.store_sticky_event(&gst::event::Caps::new(&active))
            .unwrap();
        let host = super::super::video_caps(true, true);
        assert!(super::super::apply_video_caps(&sink, &host).is_err());
        assert_eq!(sink.caps().unwrap(), previous);
        pad.set_active(false).unwrap();
    }

    #[test]
    fn host_nv12_is_never_treated_as_a_gl_texture() {
        gst::init().unwrap();
        let info = VideoInfo::builder(VideoFormat::Nv12, 64, 32)
            .build()
            .unwrap();
        let caps = info.to_caps().unwrap();
        let buffer = gst::Buffer::with_size(info.size()).unwrap();
        let sample = gst::Sample::builder().caps(&caps).buffer(&buffer).build();
        assert!(Native::from_sample(&sample, &info).is_none());
    }
}
