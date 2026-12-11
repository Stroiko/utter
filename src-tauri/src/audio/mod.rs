//! Microphone capture.
//!
//! The mic stream is opened on `start()` and closed on `stop()`/`cancel()`, so Windows only shows
//! its "microphone in use" indicator while the user is actually dictating.

mod resample;
pub mod wav;

pub use resample::{to_mono_16k, Stream16k};

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::Instant;

use anyhow::{anyhow, Context};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};

/// Records audio between `start` and `stop`, returning 16 kHz mono f32.
pub trait Recorder: Send {
    fn start(&mut self) -> anyhow::Result<()>;
    /// Ends the recording and returns its audio: all of it, or what `drain` hasn't handed over yet.
    fn stop(&mut self) -> anyhow::Result<Vec<f32>>;
    fn cancel(&mut self);
    /// Hands over the audio recorded since `start` or the last `drain`, while still recording, so
    /// a long dictation can be transcribed as it goes. A recorder that only has its audio at the
    /// end returns nothing here and everything from `stop`.
    fn drain(&mut self) -> Vec<f32> {
        Vec::new()
    }
}

impl Recorder for Box<dyn Recorder> {
    fn start(&mut self) -> anyhow::Result<()> {
        (**self).start()
    }
    fn stop(&mut self) -> anyhow::Result<Vec<f32>> {
        (**self).stop()
    }
    fn cancel(&mut self) {
        (**self).cancel()
    }
    fn drain(&mut self) -> Vec<f32> {
        (**self).drain()
    }
}

/// Test-only stand-in for the microphone: `stop()` returns the 16 kHz mono WAV at `path`
/// (read at stop, so a script can swap the file between dictations). Never opens a device.
pub struct FileRecorder {
    path: PathBuf,
}

impl FileRecorder {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }
}

impl Recorder for FileRecorder {
    fn start(&mut self) -> anyhow::Result<()> {
        Ok(())
    }

    fn stop(&mut self) -> anyhow::Result<Vec<f32>> {
        wav::read_16k_mono(&self.path)
    }

    fn cancel(&mut self) {}
}

/// Which microphone to open: a Windows device name, or `None` for the Windows default. Asked on
/// every press, so a change in Settings applies to the next dictation.
pub type MicChoice = Box<dyn Fn() -> Option<String> + Send>;

/// How loud the mic has been since it was last read, 0.0 (silence) to 1.0, for the on-screen
/// indicator. The audio callback notes each chunk (about every 10 ms) and the indicator ticker
/// takes the loudest, so a short peak between two readings still shows. Only a number, never audio.
#[derive(Clone, Default)]
pub struct LevelMeter(Arc<AtomicU32>);

impl LevelMeter {
    /// The loudest level noted since the last `take`; reading it starts a new stretch at silence.
    pub fn take(&self) -> f32 {
        f32::from_bits(self.0.swap(0, Ordering::Relaxed))
    }

    /// Notes one chunk's level. Anything not above 0 and at most 1 is dropped: silence changes
    /// nothing, and a NaN from a faulty driver can't stick as the peak.
    fn note(&self, v: f32) {
        // For positive floats, a larger value has larger bits. (-0.0 must stay out: it equals
        // zero but its bits are larger than any positive float's.)
        if v > 0.0 && v <= 1.0 {
            self.0.fetch_max(v.to_bits(), Ordering::Relaxed);
        }
    }

    fn reset(&self) {
        self.0.store(0, Ordering::Relaxed);
    }
}

/// Maps a chunk of samples to 0..1 on a -60..0 dBFS scale (speech sits around 0.4–0.8).
pub fn meter_level(samples: &[f32]) -> f32 {
    meter_level_of(samples.iter().copied())
}

/// Same, over samples as they arrive (no allocation, for the audio callback).
fn meter_level_of(samples: impl Iterator<Item = f32>) -> f32 {
    let (mut sum, mut n) = (0.0f32, 0usize);
    for s in samples {
        sum += s * s;
        n += 1;
    }
    if n == 0 || sum <= 0.0 {
        return 0.0;
    }
    let rms = (sum / n as f32).sqrt();
    ((20.0 * rms.log10() + 60.0) / 60.0).clamp(0.0, 1.0)
}

/// A microphone as Settings shows it. `id` is Windows' endpoint ID (stable across USB ports and
/// renames); `name` is only for display.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MicInfo {
    pub id: String,
    pub name: String,
}

/// Reads a device's ID and name without panicking (cpal's `Display` panics if the device vanishes
/// mid-read).
fn mic_info(d: &cpal::Device) -> Option<MicInfo> {
    let id = d.id().ok()?.to_string();
    let name = d.description().ok().map(|x| x.name().to_owned()).unwrap_or_else(|| "Unnamed microphone".into());
    Some(MicInfo { id, name })
}

/// The microphones Windows knows about, and the default one.
pub fn input_devices() -> (Vec<MicInfo>, Option<MicInfo>) {
    let host = cpal::default_host();
    let mics = host.input_devices().map(|ds| ds.filter_map(|d| mic_info(&d)).collect()).unwrap_or_default();
    (mics, host.default_input_device().and_then(|d| mic_info(&d)))
}

struct Session {
    stop_tx: mpsc::Sender<()>,
    thread: JoinHandle<()>,
    buffer: Arc<Mutex<Vec<f32>>>,
    /// When `start` was called, and when the first audio arrived (timing log only).
    started: Instant,
    first_audio: Arc<OnceLock<Instant>>,
    /// Turns what the mic delivers into 16 kHz mono, a stretch at a time.
    convert: Stream16k,
}

/// Records from the chosen (or default) Windows input device via cpal (WASAPI).
pub struct MicRecorder {
    session: Option<Session>,
    choice: MicChoice,
    level: LevelMeter,
}

impl MicRecorder {
    /// The device is looked up on every press, so a mic plugged in later just works.
    pub fn new(choice: MicChoice) -> Self {
        Self { session: None, choice, level: LevelMeter::default() }
    }

    pub fn new_default() -> Self {
        Self::new(Box::new(|| None))
    }

    /// The live level, for the indicator.
    pub fn meter(&self) -> LevelMeter {
        self.level.clone()
    }

    /// Ends the recording. Returns what the mic delivered since the last `drain`, as it came,
    /// and the converter to finish it with (a cancelled recording skips that work).
    fn end_session(&mut self) -> Option<(Vec<f32>, Stream16k)> {
        let s = self.session.take()?;
        match s.first_audio.get() {
            Some(t) => log::info!("mic: first audio {} ms after start", t.duration_since(s.started).as_millis()),
            None => log::info!("mic: no audio arrived"),
        }
        let _ = s.stop_tx.send(());
        let _ = s.thread.join();
        self.level.reset();
        let samples = std::mem::take(&mut *s.buffer.lock().unwrap());
        Some((samples, s.convert))
    }
}

impl Recorder for MicRecorder {
    fn start(&mut self) -> anyhow::Result<()> {
        self.cancel();
        let started = Instant::now();
        let first_audio = Arc::new(OnceLock::new());
        let first = first_audio.clone();
        let buffer = Arc::new(Mutex::new(Vec::<f32>::with_capacity(48_000 * 30)));
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let (ready_tx, ready_rx) = mpsc::channel::<anyhow::Result<(u16, u32)>>();
        let wanted = (self.choice)();
        let level = self.level.clone();
        level.reset();

        // cpal streams aren't Send on every backend, so the stream lives on its own thread.
        let buf = buffer.clone();
        let thread = std::thread::Builder::new()
            .name("utter-mic".into())
            .spawn(move || {
                let stream = match open_stream(wanted.as_deref(), Sink { buffer: buf, first, level }) {
                    Ok((stream, channels, rate)) => {
                        let _ = ready_tx.send(Ok((channels, rate)));
                        stream
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                        return;
                    }
                };
                let _ = stop_rx.recv();
                drop(stream);
            })?;

        let (channels, sample_rate) = ready_rx.recv().context("mic thread died")??;
        log::info!("mic: opened in {} ms", started.elapsed().as_millis());
        self.session = Some(Session { stop_tx, thread, buffer, started, first_audio, convert: Stream16k::new(channels, sample_rate) });
        Ok(())
    }

    fn stop(&mut self) -> anyhow::Result<Vec<f32>> {
        let (samples, mut convert) = self.end_session().ok_or_else(|| anyhow!("not recording"))?;
        let mut audio = convert.push(&samples);
        audio.extend(convert.finish());
        Ok(audio)
    }

    fn drain(&mut self) -> Vec<f32> {
        let Some(s) = self.session.as_mut() else { return Vec::new() };
        // Swap the buffer out so the audio callback is held up only for a moment: the new
        // buffer is made before taking the lock the callback shares.
        let empty = Vec::with_capacity(48_000 * 4);
        let samples = match s.buffer.lock() {
            Ok(mut b) => std::mem::replace(&mut *b, empty),
            Err(_) => return Vec::new(),
        };
        s.convert.push(&samples)
    }

    fn cancel(&mut self) {
        self.end_session();
    }
}

/// Where the audio callback puts things.
#[derive(Clone)]
struct Sink {
    buffer: Arc<Mutex<Vec<f32>>>,
    first: Arc<OnceLock<Instant>>,
    level: LevelMeter,
}

/// The chosen device by ID (IDs are cheap to read, so this doesn't slow the mic start), else the
/// Windows default.
fn open_device(wanted: Option<&str>) -> anyhow::Result<cpal::Device> {
    let host = cpal::default_host();
    if let Some(wanted) = wanted {
        match wanted.parse::<cpal::DeviceId>().ok().and_then(|id| host.device_by_id(&id)) {
            Some(device) => return Ok(device),
            None => log::warn!("mic: the chosen microphone isn't connected; using the Windows default"),
        }
    }
    host.default_input_device().ok_or_else(|| anyhow!("no microphone found"))
}

fn open_stream(wanted: Option<&str>, sink: Sink) -> anyhow::Result<(cpal::Stream, u16, u32)> {
    let device = open_device(wanted)?;
    let config = device.default_input_config().context("reading mic config")?;
    let channels = config.channels();
    let rate = config.sample_rate() as u32;
    let stream = match config.sample_format() {
        SampleFormat::F32 => build::<f32>(&device, config.into(), sink)?,
        SampleFormat::I16 => build::<i16>(&device, config.into(), sink)?,
        SampleFormat::I32 => build::<i32>(&device, config.into(), sink)?,
        SampleFormat::U16 => build::<u16>(&device, config.into(), sink)?,
        other => return Err(anyhow!("unsupported mic sample format {other}")),
    };
    stream.play().context("starting mic stream")?;
    Ok((stream, channels, rate))
}

fn build<T>(device: &cpal::Device, config: cpal::StreamConfig, sink: Sink) -> anyhow::Result<cpal::Stream>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    Ok(device.build_input_stream(
        config,
        move |data: &[T], _: &_| {
            sink.first.get_or_init(Instant::now);
            sink.level.note(meter_level_of(data.iter().map(|s| s.to_sample::<f32>())));
            if let Ok(mut b) = sink.buffer.lock() {
                b.extend(data.iter().map(|s| s.to_sample::<f32>()));
            }
        },
        |err| log::warn!("mic stream error: {err}"),
        None,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meter_level_maps_loudness_to_0_1() {
        assert_eq!(meter_level(&[]), 0.0);
        assert_eq!(meter_level(&[0.0; 64]), 0.0);
        assert!((meter_level(&[1.0, -1.0]) - 1.0).abs() < 1e-6, "full scale");
        let speech = meter_level(&[0.05, -0.05]); // about -26 dBFS
        assert!(speech > 0.5 && speech < 0.6, "{speech}");
        assert_eq!(meter_level(&[0.0001; 8]), 0.0, "below -60 dBFS is silence");
    }

    #[test]
    fn file_recorder_returns_the_wav_on_stop() {
        let dir = std::env::temp_dir().join(format!("utter-file-rec-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("said.wav");
        wav::write_16k_mono(&path, &vec![0.1; 16_000]).unwrap();
        let mut rec = FileRecorder::new(path.clone());
        rec.start().unwrap();
        assert_eq!(rec.stop().unwrap().len(), 16_000);

        // Read at stop, so a script can swap the file between dictations.
        wav::write_16k_mono(&path, &vec![0.1; 8_000]).unwrap();
        rec.start().unwrap();
        assert_eq!(rec.stop().unwrap().len(), 8_000);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn file_recorder_missing_file_is_an_error() {
        let mut rec = FileRecorder::new(std::env::temp_dir().join(format!("utter-missing-{}.wav", std::process::id())));
        rec.start().unwrap();
        assert!(rec.stop().is_err());
    }

    #[test]
    fn level_meter_keeps_the_peak_until_read() {
        let m = LevelMeter::default();
        let reader = m.clone();
        m.note(0.3);
        m.note(0.7);
        m.note(0.5);
        assert_eq!(reader.take(), 0.7);
        assert_eq!(reader.take(), 0.0, "reading clears it");
        m.note(0.4);
        m.reset();
        assert_eq!(reader.take(), 0.0);
    }

    #[test]
    fn level_meter_ignores_readings_that_are_not_numbers() {
        let m = LevelMeter::default();
        m.note(0.2);
        m.note(f32::NAN);
        m.note(f32::INFINITY);
        m.note(-1.0);
        assert_eq!(m.take(), 0.2);
    }

    #[test]
    fn level_meter_is_not_fooled_by_negative_zero() {
        // -0.0 counts as "in 0..=1" but its bits are larger than any positive float's.
        let m = LevelMeter::default();
        m.note(0.8);
        m.note(-0.0);
        m.note(0.9);
        assert_eq!(m.take().to_bits(), 0.9f32.to_bits());
        m.note(-0.0);
        assert_eq!(m.take().to_bits(), 0.0f32.to_bits(), "silence stays plain zero");
    }
}
