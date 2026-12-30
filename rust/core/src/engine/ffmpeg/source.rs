//! 只接受当前会话已经打开的读取器，不从 URI 获取路径或打开外部资源。
use anyhow::{Context, Result};
use gst::{glib, prelude::*, subclass::prelude::*};
use player_ffmpeg::playback::{Plane, Playback, Timed, VideoFormat};
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicU64, Ordering},
};

const URI: &str = "vpffmpeg://local";

mod imp {
    use super::*;
    #[derive(Default)]
    pub struct Local;

    #[glib::object_subclass]
    impl ObjectSubclass for Local {
        const NAME: &'static str = "VideoPlayerLocalInput";
        type Type = super::Input;
        type ParentType = gst::Bin;
        type Interfaces = (gst::URIHandler,);
    }
    impl ObjectImpl for Local {}
    impl GstObjectImpl for Local {}
    impl BinImpl for Local {}
    impl ElementImpl for Local {
        fn metadata() -> Option<&'static gst::subclass::ElementMetadata> {
            static META: OnceLock<gst::subclass::ElementMetadata> = OnceLock::new();
            Some(META.get_or_init(|| {
                gst::subclass::ElementMetadata::new(
                    "VideoPlayer FFmpeg input",
                    "Source/Video/Audio",
                    "Decoded local audio and video",
                    "VideoPlayer",
                )
            }))
        }
    }
    impl URIHandlerImpl for Local {
        const URI_TYPE: gst::URIType = gst::URIType::Src;
        fn protocols() -> &'static [&'static str] {
            &["vpffmpeg"]
        }
        fn uri(&self) -> Option<String> {
            Some(URI.into())
        }
        fn set_uri(&self, uri: &str) -> Result<(), glib::Error> {
            if uri == URI {
                Ok(())
            } else {
                Err(glib::Error::new(
                    gst::URIError::BadUri,
                    "无效的本地播放地址",
                ))
            }
        }
    }
}

glib::wrapper! {
    pub struct Input(ObjectSubclass<imp::Local>) @extends gst::Bin, gst::Element, gst::Object, @implements gst::URIHandler;
}

pub(super) fn install(pipeline: &gst::Element, playback: Playback) -> Result<gst_video::VideoInfo> {
    static REGISTERED: OnceLock<Result<(), glib::BoolError>> = OnceLock::new();
    REGISTERED
        .get_or_init(|| {
            gst::Element::register(
                None,
                "vpffmpegsrc",
                gst::Rank::PRIMARY,
                Input::static_type(),
            )
        })
        .clone()?;
    let info = video_info(playback.video.format, playback.video.fps)?;
    let caps = info.to_caps()?;
    let readers = Mutex::new(Some(playback));
    pipeline.connect("source-setup", false, move |args| {
        let source = args[1]
            .get::<gst::Element>()
            .ok()?
            .downcast::<Input>()
            .ok()?;
        let result = readers
            .lock()
            .ok()?
            .take()
            .context("读取器已释放")
            .and_then(|r| source.attach(r, &caps));
        if let Err(err) = result {
            gst::element_error!(source, gst::ResourceError::OpenRead, ["{err}"]);
        }
        None
    });
    pipeline.set_property("uri", URI);
    Ok(info)
}

impl Input {
    fn attach(&self, streams: Playback, caps: &gst::Caps) -> Result<()> {
        let mut video = streams.video;
        self.track("video", caps, streams.duration, move |seek| {
            if let Some(t) = seek {
                video.seek(t)?;
            }
            let Some(mut frame) = video.read()? else {
                return Ok(None);
            };
            // 定位到帧内时，送入的新分段不能使用分段起点以前的 PTS。
            // 保持原来的结束时间，逐帧操作仍可找到下一张画面。
            if let Some(t) = seek
                && frame.pts < t
            {
                frame.duration = frame.duration.saturating_sub(t - frame.pts).max(1);
                frame.pts = t;
            }
            video_buffer(frame).map(Some)
        })?;
        if let Some(mut audio) = streams.audio {
            let caps = gst::Caps::builder("audio/x-raw")
                .field("format", "F32LE")
                .field("layout", "interleaved")
                .field("rate", audio.format.rate as i32)
                .field("channels", audio.format.channels as i32)
                .build();
            self.track("audio", &caps, streams.duration, move |seek| {
                if let Some(t) = seek {
                    audio.seek(t)?;
                }
                Ok(audio.read()?.map(|frame| {
                    let mut buffer = gst::Buffer::from_mut_slice(frame.data);
                    stamp(buffer.make_mut(), frame.pts, frame.duration);
                    buffer
                }))
            })?;
        }
        Ok(())
    }

    fn track(
        &self,
        name: &str,
        caps: &gst::Caps,
        duration: u64,
        mut pull: impl FnMut(Option<u64>) -> Result<Option<gst::Buffer>> + Send + 'static,
    ) -> Result<()> {
        let target = Arc::new(AtomicU64::new(u64::MAX));
        let pending = target.clone();
        let mut started = false;
        let callbacks = gst_app::AppSrcCallbacks::builder()
            .seek_data(move |_, t| {
                target.store(t, Ordering::Release);
                true
            })
            .need_data(move |src, _| {
                // seek_data 仅发布目标。解码器只在对应的流线程上访问，不在窗口线程等待文件 I/O。
                let request = pending.swap(u64::MAX, Ordering::AcqRel);
                let seek = (request != u64::MAX && (started || request != 0)).then_some(request);
                started = true;
                match pull(seek) {
                    Ok(Some(buffer)) => {
                        if let Err(e) = src.push_buffer(buffer)
                            && e != gst::FlowError::Flushing
                        {
                            gst::element_error!(src, gst::StreamError::Failed, ["{e}"]);
                        }
                    }
                    Ok(None) => {
                        let _ = src.end_of_stream();
                    }
                    Err(e) => {
                        gst::element_error!(src, gst::StreamError::Decode, ["{e}"]);
                        let _ = src.end_of_stream();
                    }
                }
            })
            .build();
        let src = gst_app::AppSrc::builder()
            .format(gst::Format::Time)
            .stream_type(gst_app::AppStreamType::Seekable)
            .duration(duration)
            .caps(caps)
            .max_buffers(1)
            .callbacks(callbacks)
            .build();
        self.add(&src)?;
        let target = src.static_pad("src").context("缺少输出端口")?;
        // uridecodebin 在 READY 前查询每个输出。此时 appsrc 尚未协商，默认会
        // 回答 ANY，导致它只连接第一路。两路的解码格式在探测时已经确定。
        let caps = caps.clone();
        let pad = gst::GhostPad::builder_with_target(&target)?
            .name(name)
            .query_function(move |pad, parent, query| {
                if let gst::QueryViewMut::Caps(q) = query.view_mut() {
                    let result = q
                        .filter()
                        .map_or_else(|| caps.clone(), |filter| caps.intersect(filter));
                    q.set_result(&result);
                    true
                } else {
                    gst::Pad::query_default(pad, parent, query)
                }
            })
            .build();
        self.add_pad(&pad)?;
        Ok(())
    }
}

fn video_info(format: VideoFormat, fps: (i32, i32)) -> Result<gst_video::VideoInfo> {
    use gst_video::*;
    let range = if format.full_range {
        VideoColorRange::Range0_255
    } else {
        VideoColorRange::Range16_235
    };
    let color = if format.bt709 {
        VideoColorimetry::new(
            range,
            VideoColorMatrix::Bt709,
            VideoTransferFunction::Bt709,
            VideoColorPrimaries::Bt709,
        )
    } else {
        VideoColorimetry::new(
            range,
            VideoColorMatrix::Bt601,
            VideoTransferFunction::Bt601,
            VideoColorPrimaries::Smpte170m,
        )
    };
    let site = if format.centered {
        VideoChromaSite::JPEG
    } else {
        VideoChromaSite::MPEG2
    };
    Ok(
        VideoInfo::builder(gst_video::VideoFormat::I420, format.width, format.height)
            .fps(fps)
            .chroma_site(site)
            .colorimetry(&color)
            .build()?,
    )
}

fn stamp(buffer: &mut gst::BufferRef, pts: u64, duration: u64) {
    buffer.set_pts(gst::ClockTime::from_nseconds(pts));
    buffer.set_duration(gst::ClockTime::from_nseconds(duration));
}

fn video_buffer(frame: Timed<[Plane; 3]>) -> Result<gst::Buffer> {
    let mut buffer = gst::Buffer::new();
    let data = buffer.make_mut();
    stamp(data, frame.pts, frame.duration);
    let mut offsets = [0; 3];
    let mut strides = [0; 3];
    let [width, height] = frame.data[0].dimensions();
    for (index, plane) in frame.data.into_iter().enumerate() {
        offsets[index] = data.size();
        strides[index] = plane.stride() as i32;
        data.append_memory(gst::Memory::from_slice(plane));
    }
    gst_video::VideoMeta::add_full(
        data,
        gst_video::VideoFrameFlags::empty(),
        gst_video::VideoFormat::I420,
        width,
        height,
        &offsets,
        &strides,
    )?;
    Ok(buffer)
}
