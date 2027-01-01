use super::worker::Cancel;
use crate::native::*;
use player_ffmpeg::playback::{Audio, Timed};
use std::{
    path::Path,
    sync::{
        OnceLock,
        mpsc::{self, Receiver},
    },
    time::{Duration, Instant},
};

const FIRST_BLOCK_WAIT: Duration = Duration::from_millis(100);

struct Device(u32);
impl Device {
    fn open() -> Option<Self> {
        if cfg!(test) {
            return None;
        }
        static INIT: OnceLock<bool> = OnceLock::new();
        // SAFETY: SDL 音频子系统只初始化一次，队列模式无回调或跨线程借用。
        unsafe {
            if !*INIT.get_or_init(|| SDL_InitSubSystem(SDL_INIT_AUDIO) == 0) {
                return None;
            }
            let spec = SDL_AudioSpec {
                freq: 48000,
                format: AUDIO_F32SYS as u16,
                channels: 2,
                samples: 512,
                ..std::mem::zeroed()
            };
            let id = SDL_OpenAudioDevice(std::ptr::null(), 0, &spec, std::ptr::null_mut(), 0);
            if id == 0 {
                eprintln!(
                    "无法打开音频设备 {:?}",
                    std::ffi::CStr::from_ptr(SDL_GetError())
                );
                return None;
            }
            Some(Self(id))
        }
    }
    fn pause(&self, paused: bool) {
        // SAFETY: 生命周期由 Device 独占，销毁前设备有效。
        unsafe { SDL_PauseAudioDevice(self.0, paused.into()) }
    }
    fn queued(&self) -> f64 {
        unsafe { SDL_GetQueuedAudioSize(self.0) as f64 / (48000. * 8.) }
    }
    fn push(&self, samples: &[f32]) -> Result<(), String> {
        // SAFETY: SDL 在返回前复制切片，块长度由解码器限制。
        unsafe {
            if SDL_QueueAudio(
                self.0,
                samples.as_ptr().cast(),
                std::mem::size_of_val(samples) as u32,
            ) != 0
            {
                return Err(std::ffi::CStr::from_ptr(SDL_GetError())
                    .to_string_lossy()
                    .into_owned());
            }
        }
        Ok(())
    }
}
impl Drop for Device {
    fn drop(&mut self) {
        unsafe { SDL_CloseAudioDevice(self.0) }
    }
}

#[derive(Default)]
pub(super) struct Output {
    device: Option<Device>,
    trace_first: bool,
    cancel: Cancel,
    frames: Option<Receiver<Result<Timed<Vec<f32>>, String>>>,
    first_block_deadline: Option<Instant>,
    thread: super::worker::Thread,
    next: Option<Timed<Vec<f32>>>,
    pub volume: u32,
    pub delay: i32,
}
impl Output {
    pub fn waiting_for_first_block(&self, now: Instant) -> bool {
        self.frames.is_some() && self.first_block_deadline.is_some_and(|until| now < until)
    }

    pub fn pause(&self, paused: bool) {
        if let Some(d) = &self.device {
            d.pause(paused);
        }
    }
    pub fn reset(&mut self, path: &Path, index: i32, position: f64, speed: f64) {
        self.trace_first = std::env::var_os("VP_VIDEO_TRACE").is_some();
        self.cancel = Cancel::default();
        self.frames = None;
        self.first_block_deadline = None;
        self.next = None;
        if let Some(d) = &self.device {
            d.pause(true);
            unsafe {
                SDL_ClearQueuedAudio(d.0);
            }
        }
        if index < 0 {
            return;
        }
        let path = path.to_owned();
        let start = (position - self.delay as f64 / 1000. * speed).max(0.);
        let stop = self.cancel.0.clone();
        let (tx, rx) = mpsc::sync_channel(8);
        self.frames = Some(rx);
        self.first_block_deadline = Some(Instant::now() + FIRST_BLOCK_WAIT);
        self.thread = super::worker::Thread::spawn(move || {
            let result = (|| {
                let mut audio = Audio::open(&path, stop, index as usize, speed)?;
                if start > 0. {
                    audio.seek((start * 1e9) as u64)?;
                }
                while let Some(frame) = audio.read()? {
                    if tx.send(Ok(frame)).is_err() {
                        break;
                    }
                }
                Ok::<_, player_ffmpeg::Error>(())
            })();
            if let Err(e) = result {
                let _ = tx.send(Err(e.to_string()));
            }
        });
    }
    pub fn tick(&mut self, position: f64, speed: f64, paused: bool) -> Result<(), String> {
        let Some(rx) = &self.frames else {
            return Ok(());
        };
        if !paused && self.device.is_none() && !cfg!(test) {
            self.device = Device::open();
            if self.device.is_none() {
                self.frames = None;
                return Ok(());
            }
        }
        for _ in 0..16 {
            let queued = self.device.as_ref().map_or(0., Device::queued);
            if queued >= 0.065 {
                break;
            }
            if self.next.is_none() {
                match rx.try_recv() {
                    Ok(frame) => {
                        self.first_block_deadline = None;
                        self.next = Some(frame?);
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.frames = None;
                        break;
                    }
                    Err(_) => break,
                }
            }
            if paused {
                break;
            }
            let frame = self.next.as_ref().unwrap();
            let gap =
                (frame.pts as f64 / 1e9 - position) / speed + self.delay as f64 / 1000. - queued;
            if gap > 0.012 {
                break;
            }
            let mut frame = self.next.take().unwrap();
            let skip = if gap < -0.035 {
                (-gap * 48000.) as usize * 2
            } else {
                0
            };
            if skip >= frame.data.len() {
                continue;
            }
            let samples = &mut frame.data[skip..];
            let level = gain(self.volume);
            for v in &mut *samples {
                *v = amplify(*v, level);
            }
            if let Some(d) = &self.device {
                d.push(samples)?;
                if std::mem::take(&mut self.trace_first) {
                    eprintln!("SDL audio queued {}", frame.pts);
                }
            }
        }
        if !paused {
            self.pause(false);
        }
        Ok(())
    }
    pub fn drained(&self) -> bool {
        self.frames.is_none() && self.device.as_ref().is_none_or(|d| d.queued() == 0.)
    }
    pub fn queued_ms(&self) -> u32 {
        self.device
            .as_ref()
            .map_or(0, |d| (d.queued() * 1000.) as u32)
    }
}
pub(super) fn gain(percent: u32) -> f32 {
    if percent == 0 {
        return 0.;
    }
    (percent as f32 / 100.).powi(3).max(1. / 128.)
}

fn amplify(sample: f32, gain: f32) -> f32 {
    let level = sample.clamp(-1., 1.) * gain;
    if gain <= 1. || level.abs() <= 0.8 {
        return level;
    }
    (0.8 + 0.2 * ((level.abs() - 0.8) / 0.2).tanh()).copysign(level)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_waits_only_for_the_first_decoded_block() {
        let now = Instant::now();
        let (tx, rx) = mpsc::channel();
        let mut output = Output {
            frames: Some(rx),
            first_block_deadline: Some(now + FIRST_BLOCK_WAIT),
            ..Output::default()
        };
        output.tick(0., 1., false).unwrap();
        assert!(output.waiting_for_first_block(now));
        assert!(!output.waiting_for_first_block(now + FIRST_BLOCK_WAIT));

        tx.send(Ok(Timed {
            pts: 1_000_000_000,
            duration: 10_000_000,
            data: vec![0.; 960],
        }))
        .unwrap();
        output.tick(0., 1., true).unwrap();
        assert!(!output.waiting_for_first_block(now));
        output.tick(1., 1., false).unwrap();
        assert!(output.next.is_none());
        assert!(!output.waiting_for_first_block(now));
    }

    #[test]
    fn missing_audio_does_not_hold_the_clock() {
        for error in [None, Some("decode error")] {
            let (tx, rx) = mpsc::channel();
            let now = Instant::now();
            let mut output = Output {
                frames: Some(rx),
                first_block_deadline: Some(now + FIRST_BLOCK_WAIT),
                ..Output::default()
            };
            if let Some(message) = error {
                tx.send(Err(message.into())).unwrap();
            }
            drop(tx);
            assert_eq!(output.tick(0., 1., false).is_err(), error.is_some());
            assert!(!output.waiting_for_first_block(now));
        }
    }

    #[test]
    fn gain_is_symmetric_monotone_and_limited() {
        assert_eq!(gain(0), 0.);
        assert_eq!(gain(1), 1. / 128.);
        assert_eq!(gain(80), 0.8f32.powi(3));
        for volume in 0..=150 {
            let factor = gain(volume);
            let mut prev = 0.;
            for n in 0..=1024 {
                let x = n as f32 / 1024.;
                let y = amplify(x, factor);
                assert_eq!(y, -amplify(-x, factor));
                assert!((prev..=1.).contains(&y));
                prev = y;
            }
        }
    }
}
