use super::{Reader, Result, Source, Timed};
use ffmpeg_next::{ChannelLayout, Error, error::EAGAIN, filter, frame, media::Type};
use std::{
    path::Path,
    sync::{Arc, atomic::AtomicBool},
};

#[derive(Clone, Copy, Debug)]
pub struct AudioFormat {
    pub rate: u32,
    pub channels: u16,
}

// 过滤器在音频线程内运行。统一输出 48 kHz 双声道浮点，变速时保持音调。
pub struct Audio {
    reader: Reader,
    first: Option<(i64, frame::Audio)>,
    pub format: AudioFormat,
    graph: filter::Graph,
    target: u64,
    speed: f64,
    next: Option<u64>,
    flushed: bool,
}

fn filters(frame: &frame::Audio, speed: f64) -> Result<filter::Graph> {
    let mut graph = filter::Graph::new();
    // SAFETY: 图尚无节点，独占访问。避免每条音轨都分配一个全核线程池。
    unsafe {
        (*graph.as_mut_ptr()).nb_threads = 1;
    }
    let mut layout = frame.channel_layout();
    if layout.bits() == 0 {
        layout = ChannelLayout::default(frame.channels().into());
    }
    let args = format!(
        "time_base=1/1000000000:sample_rate={}:sample_fmt={}:channel_layout=0x{:x}",
        frame.rate(),
        frame.format().name(),
        layout.bits()
    );
    graph.add(
        &filter::find("abuffer").ok_or(Error::FilterNotFound)?,
        "in",
        &args,
    )?;
    graph.add(
        &filter::find("abuffersink").ok_or(Error::FilterNotFound)?,
        "out",
        "",
    )?;
    let mut spec = "aformat=sample_fmts=flt:sample_rates=48000:channel_layouts=stereo".to_string();
    if speed != 1. {
        let step = speed.sqrt();
        spec.push_str(&format!(",atempo={step},atempo={step}"));
    }
    graph.output("in", 0)?.input("out", 0)?.parse(&spec)?;
    graph.validate()?;
    Ok(graph)
}

impl Audio {
    pub fn open(path: &Path, cancelled: Arc<AtomicBool>, index: usize, speed: f64) -> Result<Self> {
        if !(0.25..=4.).contains(&speed) {
            return Err(Error::InvalidData);
        }
        let source = Source::open_track(path, cancelled, Type::Audio, index)?;
        let mut reader = Reader::new(source, 1)?;
        let mut frame = frame::Audio::empty();
        let pts = reader.receive(&mut frame)?.ok_or(Error::InvalidData)?;
        let format = AudioFormat {
            rate: frame.rate(),
            channels: frame.channels(),
        };
        if !(1..=32).contains(&format.channels) || !(8000..=384000).contains(&format.rate) {
            return Err(Error::InvalidData);
        }
        let graph = filters(&frame, speed)?;
        Ok(Self {
            reader,
            first: Some((pts, frame)),
            format,
            graph,
            target: 0,
            speed,
            next: None,
            flushed: false,
        })
    }
    pub fn seek(&mut self, ns: u64) -> Result<()> {
        self.reader.seek(ns.saturating_sub(200_000_000))?;
        let mut frame = frame::Audio::empty();
        let pts = self.reader.receive(&mut frame)?.ok_or(Error::Eof)?;
        self.graph = filters(&frame, self.speed)?;
        self.first = Some((pts, frame));
        self.target = ns;
        self.next = None;
        self.flushed = false;
        Ok(())
    }
    pub fn read(&mut self) -> Result<Option<Timed<Vec<f32>>>> {
        loop {
            let mut output = frame::Audio::empty();
            match self
                .graph
                .get("out")
                .ok_or(Error::FilterNotFound)?
                .sink()
                .frame(&mut output)
            {
                Ok(()) => {
                    let n = output.samples();
                    if output.channels() != 2 || n > 1_048_576 {
                        return Err(Error::InvalidData);
                    }
                    let pts = self.next.unwrap_or(0);
                    let step = self.speed * 1e9 / 48000.;
                    let end = pts.saturating_add((n as f64 * step).round() as u64);
                    self.next = Some(end);
                    let skip = (self.target.saturating_sub(pts) as f64 / step).ceil() as usize;
                    if skip >= n {
                        continue;
                    }
                    let start = pts + (skip as f64 * step).round() as u64;
                    let data = output
                        .data(0)
                        .get(skip * 8..n * 8)
                        .ok_or(Error::InvalidData)?
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|v| f32::from_ne_bytes(*v))
                        .collect();
                    return Ok(Some(Timed {
                        pts: start,
                        duration: end - start,
                        data,
                    }));
                }
                Err(Error::Eof) => return Ok(None),
                Err(Error::Other { errno: EAGAIN }) if !self.flushed => {}
                Err(e) => return Err(e),
            }
            let mut source = self.graph.get("in").ok_or(Error::FilterNotFound)?;
            let (pts, mut input) = if let Some(pair) = self.first.take() {
                pair
            } else {
                let mut frame = frame::Audio::empty();
                let Some(t) = self.reader.receive(&mut frame)? else {
                    source.source().flush()?;
                    self.flushed = true;
                    continue;
                };
                (t, frame)
            };
            self.next.get_or_insert(pts.max(0) as u64);
            if input.channel_layout().bits() == 0 {
                input.set_channel_layout(ChannelLayout::default(input.channels().into()));
            }
            input.set_pts(Some(pts));
            source.source().add(&input)?;
        }
    }
}
