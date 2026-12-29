use super::{Picture, Pixels};
use gst_video::{
    VideoChromaSite, VideoColorRange, VideoColorimetry, VideoConverter, VideoFormat, VideoFrame,
    VideoInfo, prelude::*, video_frame::Readable,
};
use std::sync::OnceLock;

pub(super) type Mapped = VideoFrame<Readable>;

pub(super) fn convert(src: &Mapped, format: VideoFormat) -> Option<Mapped> {
    let info = VideoInfo::builder(format, src.width(), src.height())
        .fps(src.info().fps())
        .interlace_mode(src.info().interlace_mode())
        .build()
        .ok()?;
    let converter = VideoConverter::new(src.info(), &info, None).ok()?;
    let buffer = gst::Buffer::with_size(info.size()).ok()?;
    let mut dest = VideoFrame::from_buffer_writable(buffer, &info).ok()?;
    converter.frame(src, &mut dest);
    VideoFrame::from_buffer_readable(dest.into_buffer(), &info).ok()
}

pub(super) fn matrix(color: VideoColorimetry) -> Option<[[f32; 4]; 3]> {
    let (kr, kb) = color.matrix().kr_kb().ok()?;
    let kg = 1. - kr - kb;
    let (y, uv, black) = match color.range() {
        VideoColorRange::Range0_255 => (1., 1., 0.),
        VideoColorRange::Range16_235 => (255. / 219., 255. / 224., 16. / 219.),
        _ => return None,
    };
    let row = |u: f64, v: f64| [y, u, v, -black - (u + v) * 128. / 255.].map(|n| n as f32);
    let r = 2. * (1. - kr) * uv;
    let b = 2. * (1. - kb) * uv;
    Some([row(0., r), row(-kb * b / kg, -kr * r / kg), row(b, 0.)])
}

enum Storage {
    Host(Mapped),
    #[cfg(feature = "gl-memory")]
    Gl(super::gl::Native, OnceLock<Option<Mapped>>),
}

pub(crate) struct Yuv {
    frame: Storage,
    pub matrix: [[f32; 4]; 3],
    rgb: OnceLock<Pixels>,
}

pub struct YuvPlane<'a> {
    pub data: &'a [u8],
    /// 相邻两行开头的字节数，包含填充。
    pub stride: usize,
}

impl Yuv {
    pub(super) fn uploadable(frame: &Mapped) -> bool {
        if frame
            .info()
            .chroma_site()
            .contains(VideoChromaSite::ALT_LINE)
        {
            return false;
        }
        (0..frame.n_planes()).all(|plane| {
            let Ok(stride) = usize::try_from(frame.plane_stride()[plane as usize]) else {
                return false;
            };
            let step = frame.comp_pstride(plane) as usize;
            stride >= frame.comp_width(plane) as usize * step
                && stride.is_multiple_of(step)
                && frame
                    .plane_data(plane)
                    .is_ok_and(|data| data.len() / stride >= frame.comp_height(plane) as usize)
        })
    }

    pub(super) fn new(frame: Mapped, matrix: [[f32; 4]; 3]) -> Self {
        Self {
            frame: Storage::Host(frame),
            matrix,
            rgb: OnceLock::new(),
        }
    }

    #[cfg(feature = "gl-memory")]
    pub(super) fn native(frame: super::gl::Native, matrix: [[f32; 4]; 3]) -> Self {
        Self {
            frame: Storage::Gl(frame, OnceLock::new()),
            matrix,
            rgb: OnceLock::new(),
        }
    }

    #[cfg(feature = "gl-memory")]
    pub(crate) fn shared_nv12(
        &self,
        share: &super::gl::GlShare,
    ) -> Option<[std::num::NonZeroU32; 2]> {
        match &self.frame {
            Storage::Host(_) => None,
            Storage::Gl(frame, _) => frame.texture_ids(share),
        }
    }

    fn info(&self) -> &VideoInfo {
        match &self.frame {
            Storage::Host(frame) => frame.info(),
            #[cfg(feature = "gl-memory")]
            Storage::Gl(frame, _) => &frame.info,
        }
    }

    fn mapped(&self) -> Option<&Mapped> {
        match &self.frame {
            Storage::Host(frame) => Some(frame),
            #[cfg(feature = "gl-memory")]
            Storage::Gl(frame, cpu) => cpu
                .get_or_init(|| {
                    VideoFrame::from_buffer_readable(frame.buffer.clone(), &frame.info)
                        .inspect_err(|_| eprintln!("GL 视频帧无法映射到主存"))
                        .ok()
                })
                .as_ref(),
        }
    }

    #[cfg(feature = "gl-memory")]
    pub(super) fn mapping_failed(&self) -> bool {
        matches!(&self.frame, Storage::Gl(_, cpu) if matches!(cpu.get(), Some(None)))
    }

    pub fn chroma_transform(&self) -> [f32; 4] {
        let site = self.info().chroma_site();
        let [w, h] = self.size();
        let axis = |n: usize, flag| {
            let span = (2 * n.div_ceil(2)) as f32;
            (
                n as f32 / span,
                if site.contains(flag) { 0.5 / span } else { 0. },
            )
        };
        let (sx, dx) = axis(w, VideoChromaSite::H_COSITED);
        let (sy, dy) = axis(h, VideoChromaSite::V_COSITED);
        [sx, sy, dx, dy]
    }

    pub fn size(&self) -> [usize; 2] {
        [self.info().width() as usize, self.info().height() as usize]
    }

    pub fn planes(&self) -> Vec<YuvPlane<'_>> {
        let Some(frame) = self.mapped() else {
            return Vec::new();
        };
        #[cfg(feature = "gl-memory")]
        if matches!(&self.frame, Storage::Gl(..)) && !Self::uploadable(frame) {
            return Vec::new();
        }
        (0..frame.n_planes())
            .map(|i| YuvPlane {
                data: frame.plane_data(i).expect("映射时已检查平面"),
                stride: frame.plane_stride()[i as usize] as usize,
            })
            .collect()
    }

    fn sampler(&self) -> impl Fn(usize, usize) -> [u8; 3] + '_ {
        let planes = self.planes();
        move |x, y| {
            if planes.is_empty() {
                return [0; 3];
            }
            let luma = planes[0].data[y * planes[0].stride + x];
            let (x, y) = (x / 2, y / 2);
            let row = y * planes[1].stride;
            let (cb, cr) = if planes.len() == 2 {
                (planes[1].data[row + 2 * x], planes[1].data[row + 2 * x + 1])
            } else {
                (
                    planes[1].data[row + x],
                    planes[2].data[y * planes[2].stride + x],
                )
            };
            let [r, g, b] = self.matrix.map(|[a, b, c, d]| {
                (a * luma as f32 + b * cb as f32 + c * cr as f32 + d * 255.).round() as u8
            });
            [b, g, r]
        }
    }

    pub fn background(&self) -> Picture {
        let [w, h] = self.size();
        crate::ambient::sampled(w as i32, h as i32, self.sampler())
    }

    pub(super) fn bgra(&self) -> &[u8] {
        self.rgb.get_or_init(|| {
            let Some(frame) = self.mapped() else {
                let [width, height] = self.size();
                return Pixels::Owned([0, 0, 0, 255].repeat(width * height));
            };
            if let Some(rgb) = convert(frame, VideoFormat::Bgra) {
                return Pixels::Mapped(Box::new(rgb));
            }
            let sample = self.sampler();
            let [width, height] = self.size();
            let mut pixels = Vec::with_capacity(width * height * 4);
            for y in 0..height {
                for x in 0..width {
                    let [b, g, r] = sample(x, y);
                    pixels.push([b, g, r, 255]);
                }
            }
            Pixels::Owned(pixels.into_flattened())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bottom_up_nv12_uses_the_converter_without_losing_the_top_row() {
        gst::init().unwrap();
        let format = VideoFormat::Nv12;
        let info = VideoInfo::builder(format, 4, 2).build().unwrap();
        let caps = info.to_caps().unwrap();
        let mut buffer = gst::Buffer::from_mut_slice(vec![
            16, 16, 16, 16, 235, 235, 235, 235, 128, 128, 128, 128,
        ]);
        gst_video::VideoMeta::add_full(
            buffer.get_mut().unwrap(),
            gst_video::VideoFrameFlags::empty(),
            format,
            4,
            2,
            &[4, 8],
            &[-4, 4],
        )
        .unwrap();
        let sample = gst::Sample::builder().caps(&caps).buffer(&buffer).build();
        let (pic, ..) = Picture::from_sample(&sample).unwrap();
        assert!(!matches!(pic.bgra, Pixels::Yuv(_)));
        assert!(pic.bgra[0] > 245 && pic.bgra[16] < 10);
        #[cfg(feature = "gl-memory")]
        {
            let native = super::super::gl::Native { info, buffer };
            let yuv = Yuv::native(native, [[0.; 4]; 3]);
            assert!(yuv.planes().is_empty());
            assert!(!yuv.mapping_failed());
            assert!(yuv.bgra()[0] > 245 && yuv.bgra()[16] < 10);
        }
    }

    #[test]
    fn odd_chroma_planes_align_to_the_declared_sample_centres() {
        gst::init().unwrap();
        for (site, centre) in [(VideoChromaSite::JPEG, 3.), (VideoChromaSite::MPEG2, 2.5)] {
            let info = VideoInfo::builder(VideoFormat::I420, 7, 3)
                .chroma_site(site)
                .build()
                .unwrap();
            let buf = gst::Buffer::with_size(info.size()).unwrap();
            let frame = VideoFrame::from_buffer_readable(buf, &info).unwrap();
            let [sx, sy, dx, dy] = Yuv::new(frame, [[0.; 4]; 3]).chroma_transform();
            assert_eq!(centre / 7. * sx + dx, 1.5 / 4.);
            assert_eq!(1. / 3. * sy + dy, 0.5 / 2.);
        }
    }

    #[test]
    fn hdr_i420_retains_luma_until_tone_mapping() {
        gst::init().unwrap();
        let color = "2:6:14:7".parse().unwrap();
        for (format, shift) in [(VideoFormat::I42010le, 0), (VideoFormat::I42012le, 2)] {
            let info = VideoInfo::builder(format, 4, 2)
                .colorimetry(&color)
                .build()
                .unwrap();
            let caps = info.to_caps().unwrap();
            let levels = [64_u16, 377, 466, 940];
            let bytes = levels
                .into_iter()
                .cycle()
                .take(8)
                .chain([512; 4])
                .flat_map(|v| (v << shift).to_le_bytes())
                .collect::<Vec<_>>();
            let buffer = gst::Buffer::from_mut_slice(bytes);
            let sample = gst::Sample::builder().caps(&caps).buffer(&buffer).build();
            let (pic, ..) = Picture::from_sample(&sample).unwrap();
            assert!(!matches!(pic.bgra, Pixels::Yuv(_)));
            for (pixel, expected) in pic
                .bgra
                .as_chunks::<4>()
                .0
                .iter()
                .zip([0, 89, 148, 255].into_iter().cycle())
            {
                assert!(
                    pixel[..3].iter().all(|c| c.abs_diff(expected) <= 3),
                    "{format:?} {pixel:?} {expected}"
                );
            }
        }
    }

    #[test]
    fn yuv_planes_preserve_color_range_padding_and_orientation() {
        gst::init().unwrap();
        for format in [VideoFormat::I420, VideoFormat::Nv12] {
            for (color, red) in [
                ("bt601", [81, 90, 240]),
                ("bt709", [63, 102, 240]),
                ("1:3:5:1", [54, 99, 255]),
            ] {
                let info = VideoInfo::builder(format, 7, 3)
                    .colorimetry(&color.parse().unwrap())
                    .build()
                    .unwrap();
                let mut data = vec![0; info.size()];
                for (component, value) in red.into_iter().enumerate() {
                    let stride = info.comp_stride(component as u8) as usize;
                    let step = info.comp_pstride(component as u8) as usize;
                    for y in 0..info.comp_height(component as u8) as usize {
                        let row = info.comp_offset(component as u8) + y * stride;
                        for x in 0..info.comp_width(component as u8) as usize {
                            data[row + x * step] = value;
                        }
                    }
                }
                let caps = info.to_caps().unwrap();
                let buffer = gst::Buffer::from_mut_slice(data);
                let sample = gst::Sample::builder().caps(&caps).buffer(&buffer).build();
                let (mut pic, ..) = Picture::from_sample(&sample).unwrap();
                drop((sample, buffer));
                let Pixels::Yuv(yuv) = &pic.bgra else {
                    panic!("没有保留 {format:?} 平面")
                };
                let [b, g, r] = yuv.sampler()(6, 2);
                assert!(r >= 250 && g < 4 && b < 4, "{color} {format:?} {r} {g} {b}");
                pic.orient(gst_video::VideoOrientationMethod::_90r);
                assert_eq!((pic.width, pic.height), (3, 7));
                for &[b, g, r, _] in pic.bgra.as_chunks::<4>().0 {
                    assert!(
                        r >= 245 && g < 10 && b < 10,
                        "{color} {format:?} {r} {g} {b}"
                    );
                }
            }
        }
    }
}
