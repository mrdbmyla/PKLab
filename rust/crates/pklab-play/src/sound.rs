use crate::locked;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

const TARGET: f64 = 0.060;
const MOST: f64 = 0.200;
const BEND: f64 = 0.008;
const PULL: f64 = 0.012;
const CHECK: Duration = Duration::from_millis(100);
const CHECKS_PER_LOOK: u32 = 10;

type Sample = [i16; 2];

struct Tape {
    samples: VecDeque<Sample>,
    rate: f64,
    at: f64,
    playing: bool,
    muted: bool,
    volume: f32,
    gaps: u64,
    last: [f32; 2],
}

impl Tape {
    fn seconds(&self) -> f64 {
        self.samples.len() as f64 / self.rate
    }

    fn next(&mut self, step: f64) -> Option<[f32; 2]> {
        let end = self.at + step.max(1.0);
        let (first, count) = (self.at as usize, (end - self.at.floor()) as usize);
        let mut sum = [0.0; 2];
        if step <= 1.0 {
            let part = self.at.fract() as f32;
            let (from, to) = (self.samples.get(first)?, self.samples.get(first + 1)?);
            for ((sum, from), to) in sum.iter_mut().zip(from).zip(to) {
                *sum = f32::from(*from) * (1.0 - part) + f32::from(*to) * part;
            }
        } else {
            self.samples.get(first + count - 1)?;
            for sample in self.samples.range(first..first + count) {
                for (sum, value) in sum.iter_mut().zip(sample) {
                    *sum += f32::from(*value) / count as f32;
                }
            }
        }
        self.at += step;
        let used = (self.at as usize).min(self.samples.len());
        self.samples.drain(..used);
        self.at -= used as f64;
        Some(sum.map(|value| value / 32_768.0))
    }
}

pub struct Track(Mutex<Tape>);

impl Default for Track {
    fn default() -> Self {
        Self(Mutex::new(Tape {
            samples: VecDeque::new(),
            rate: 32_768.0,
            at: 0.0,
            playing: false,
            muted: false,
            volume: 1.0,
            gaps: 0,
            last: [0.0; 2],
        }))
    }
}

impl Track {
    pub fn push(&self, samples: &[i16], rate: u32, speed: u32) {
        let mut tape = locked(&self.0);
        let rate = f64::from(rate.max(1)) * f64::from(speed.max(1));
        if rate != tape.rate {
            tape.rate = rate;
            tape.samples.clear();
            tape.at = 0.0;
            tape.playing = false;
        }
        tape.samples.extend(samples.as_chunks::<2>().0);
        if tape.seconds() > MOST {
            let kept = (tape.rate * TARGET) as usize;
            let excess = tape.samples.len().saturating_sub(kept);
            tape.samples.drain(..excess);
        }
    }

    pub fn clear(&self) {
        let mut tape = locked(&self.0);
        tape.samples.clear();
        tape.at = 0.0;
        tape.playing = false;
    }

    pub fn set_muted(&self, muted: bool) {
        locked(&self.0).muted = muted;
    }

    pub fn is_muted(&self) -> bool {
        locked(&self.0).muted
    }

    pub fn set_volume(&self, volume: f32) {
        locked(&self.0).volume = volume.clamp(0.0, 1.0);
    }

    pub fn gaps(&self) -> u64 {
        locked(&self.0).gaps
    }

    pub fn buffered(&self) -> Duration {
        Duration::from_secs_f64(locked(&self.0).seconds())
    }

    pub fn fill(&self, out: &mut [f32], channels: usize, rate: u32) {
        let mut tape = locked(&self.0);
        let filled = tape.seconds();
        if !tape.playing && filled >= TARGET {
            tape.playing = true;
        }
        let bend = ((filled - TARGET) / TARGET * PULL).clamp(-BEND, BEND);
        let step = tape.rate / f64::from(rate.max(1)) * (1.0 + bend);
        let volume = if tape.muted { 0.0 } else { tape.volume };
        for frame in out.chunks_mut(channels.max(1)) {
            let next = if tape.playing { tape.next(step) } else { None };
            if next.is_none() && tape.playing {
                tape.playing = false;
                tape.gaps += 1;
            }
            let value = next.unwrap_or(tape.last.map(|value| value * 0.99));
            tape.last = value;
            let [left, right] = value.map(|value| value * volume);
            match frame {
                [only] => *only = (left + right) / 2.0,
                [first, second, rest @ ..] => {
                    (*first, *second) = (left, right);
                    rest.fill(0.0);
                }
                [] => {}
            }
        }
    }
}

type Playing = Arc<Mutex<Option<Arc<Track>>>>;

fn render(playing: &Mutex<Option<Arc<Track>>>, out: &mut [f32], channels: usize, rate: u32) {
    let track = locked(playing).clone();
    match track {
        Some(track) => track.fill(out, channels, rate),
        None => out.fill(0.0),
    }
}

pub struct Speakers {
    playing: Playing,
    stop: Arc<AtomicBool>,
    connected: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

struct Output {
    device: cpal::DeviceId,
    _stream: cpal::Stream,
}

fn connect(playing: &Playing, broken: &Arc<AtomicBool>) -> Result<Output, cpal::Error> {
    let host = cpal::default_host();
    let absent = || cpal::Error::from(cpal::ErrorKind::DeviceNotAvailable);
    let device = host.default_output_device().ok_or_else(absent)?;
    let config: cpal::StreamConfig = device.default_output_config()?.into();
    let (channels, rate) = (usize::from(config.channels), config.sample_rate);
    let (playing, broken) = (Arc::clone(playing), Arc::clone(broken));
    let stream = device.build_output_stream(
        config,
        move |out: &mut [f32], _: &_| render(&playing, out, channels, rate),
        move |error: cpal::Error| {
            let harmless = matches!(
                error.kind(),
                cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied
            );
            if !harmless {
                broken.store(true, Ordering::Relaxed);
            }
        },
        None,
    )?;
    stream.play()?;
    Ok(Output {
        device: device.id()?,
        _stream: stream,
    })
}

fn default_device() -> Option<cpal::DeviceId> {
    cpal::default_host().default_output_device()?.id().ok()
}

impl Speakers {
    pub fn open() -> Result<Self, String> {
        Self::run(|playing, stop, connected| {
            let broken = Arc::new(AtomicBool::new(false));
            let mut output = None;
            let mut turn = 0;
            while !stop.load(Ordering::Relaxed) {
                if turn == 0 {
                    let current = output.as_ref().map(|output: &Output| &output.device);
                    if broken.swap(false, Ordering::Relaxed)
                        || current.is_none()
                        || current != default_device().as_ref()
                    {
                        drop(output.take());
                        output = connect(playing, &broken).ok();
                        connected.store(output.is_some(), Ordering::Relaxed);
                    }
                }
                turn = (turn + 1) % CHECKS_PER_LOOK;
                std::thread::sleep(CHECK);
            }
        })
    }

    pub fn silent() -> Result<Self, String> {
        Self::run(|playing, stop, connected| {
            const RATE: u32 = 48_000;
            let start = std::time::Instant::now();
            let mut done = 0;
            let mut out = vec![];
            connected.store(true, Ordering::Relaxed);
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(10));
                let wanted = (start.elapsed().as_secs_f64() * f64::from(RATE)) as usize;
                out.resize((wanted - done) * 2, 0.0);
                render(playing, &mut out, 2, RATE);
                done = wanted;
            }
        })
    }

    fn run(
        work: impl FnOnce(&Playing, &AtomicBool, &AtomicBool) + Send + 'static,
    ) -> Result<Self, String> {
        let playing = Playing::default();
        let stop = Arc::new(AtomicBool::new(false));
        let connected = Arc::new(AtomicBool::new(false));
        let (shared, stopped, state) = (
            Arc::clone(&playing),
            Arc::clone(&stop),
            Arc::clone(&connected),
        );
        let thread = std::thread::Builder::new().name("pklab-sound".into());
        let thread = thread
            .spawn(move || work(&shared, &stopped, &state))
            .map_err(|error| error.to_string())?;
        Ok(Self {
            playing,
            stop,
            connected,
            thread: Some(thread),
        })
    }

    pub fn play(&self, track: Option<Arc<Track>>) {
        *locked(&self.playing) = track;
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }
}

impl Drop for Speakers {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 32_768;

    fn tone(frames: usize, from: usize) -> Vec<i16> {
        (from..from + frames)
            .flat_map(|i| [((i as f64 * 0.05).sin() * 8000.0) as i16; 2])
            .collect()
    }

    fn play(skew: f64, speed: u32, seconds: usize) -> (u64, f64, f32) {
        let track = Track::default();
        let (mut made, mut owed, mut peak) = (0, 0.0, 0.0_f32);
        let mut out = vec![0.0; 480 * 2];
        for _ in 0..seconds * 100 {
            owed += f64::from(RATE * speed) * skew / 100.0;
            let count = owed as usize;
            owed -= count as f64;
            track.push(&tone(count, made), RATE, speed);
            made += count;
            track.fill(&mut out, 2, 48_000);
            peak = out.iter().fold(peak, |peak, value| peak.max(value.abs()));
        }
        (track.gaps(), track.buffered().as_secs_f64(), peak)
    }

    #[test]
    fn a_small_clock_difference_never_empties_nor_floods_the_buffer() {
        for skew in [0.997, 1.0, 1.003] {
            for speed in [1, 2, 5] {
                let (gaps, left, peak) = play(skew, speed, 25);
                assert_eq!(gaps, 0, "{skew} x{speed}");
                assert!((0.02..0.12).contains(&left), "{skew} x{speed} : {left}");
                assert!(peak > 0.1 && peak < 0.3, "{peak}");
            }
        }
    }

    #[test]
    fn a_muted_track_is_only_zeros() {
        let track = Track::default();
        track.set_muted(true);
        track.push(&tone(4000, 0), RATE, 1);
        let mut out = vec![1.0; 960];
        track.fill(&mut out, 2, 48_000);
        assert!(out.iter().all(|value| *value == 0.0));
    }

    #[test]
    fn an_empty_track_fades_out_and_an_ignored_one_stays_small() {
        let track = Track::default();
        track.push(&tone(3000, 0), RATE, 1);
        let mut out = vec![0.0; 48_000 * 2];
        track.fill(&mut out, 2, 48_000);
        assert_eq!(track.gaps(), 1);
        assert!(out[out.len() - 100..]
            .iter()
            .all(|value| value.abs() < 1e-6));
        for _ in 0..1000 {
            track.push(&tone(550, 0), RATE, 1);
        }
        assert!(track.buffered() <= Duration::from_millis(201));
    }

    #[test]
    fn every_channel_layout_is_filled() {
        for channels in [1, 2, 6] {
            let track = Track::default();
            track.push(&tone(4000, 0), RATE, 1);
            let mut out = vec![9.0; 100 * channels];
            track.fill(&mut out, channels, 44_100);
            assert!(out.iter().all(|value| value.abs() < 1.0));
        }
    }

    #[test]
    fn the_silent_output_consumes_like_a_device() {
        let speakers = Speakers::silent().unwrap();
        let track = Arc::new(Track::default());
        speakers.play(Some(Arc::clone(&track)));
        track.push(&tone(6000, 0), RATE, 1);
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(track.gaps(), 1);
        assert!(track.buffered() < Duration::from_millis(5));
    }
}
