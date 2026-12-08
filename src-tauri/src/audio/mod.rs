//! Microphone capture.
//!
//! The mic stream is opened on `start()` and closed on `stop()`/`cancel()`, so Windows only shows
//! its "microphone in use" indicator while the user is actually dictating.

mod resample;
pub mod wav;

pub use resample::to_mono_16k;

use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;
use std::thread::JoinHandle;

use anyhow::{anyhow, Context};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};

/// Records audio between `start` and `stop`, returning 16 kHz mono f32.
pub trait Recorder: Send {
    fn start(&mut self) -> anyhow::Result<()>;
    fn stop(&mut self) -> anyhow::Result<Vec<f32>>;
    fn cancel(&mut self);
}

struct Session {
    stop_tx: mpsc::Sender<()>,
    thread: JoinHandle<()>,
    buffer: Arc<Mutex<Vec<f32>>>,
    /// When `start` was called, and when the first audio arrived (timing log only).
    started: Instant,
    first_audio: Arc<OnceLock<Instant>>,
    channels: u16,
    sample_rate: u32,
}

/// Records from the default Windows input device via cpal (WASAPI).
pub struct MicRecorder {
    session: Option<Session>,
}

impl MicRecorder {
    /// The device is looked up on every , so a mic plugged in later just works.
    pub fn new_default() -> Self {
        Self { session: None }
    }

    fn end_session(&mut self) -> Option<(Vec<f32>, u16, u32)> {
        let s = self.session.take()?;
        match s.first_audio.get() {
            Some(t) => log::info!("mic: first audio {} ms after start", t.duration_since(s.started).as_millis()),
            None => log::info!("mic: no audio arrived"),
        }
        let _ = s.stop_tx.send(());
        let _ = s.thread.join();
        let samples = std::mem::take(&mut *s.buffer.lock().unwrap());
        Some((samples, s.channels, s.sample_rate))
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

        // cpal streams aren't Send on every backend, so the stream lives on its own thread.
        let buf = buffer.clone();
        let thread = std::thread::Builder::new()
            .name("utter-mic".into())
            .spawn(move || {
                let stream = match open_stream(buf, first) {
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
        self.session = Some(Session { stop_tx, thread, buffer, started, first_audio, channels, sample_rate });
        Ok(())
    }

    fn stop(&mut self) -> anyhow::Result<Vec<f32>> {
        let (samples, channels, rate) = self.end_session().ok_or_else(|| anyhow!("not recording"))?;
        Ok(to_mono_16k(&samples, channels, rate))
    }

    fn cancel(&mut self) {
        self.end_session();
    }
}

fn open_stream(buffer: Arc<Mutex<Vec<f32>>>, first: Arc<OnceLock<Instant>>) -> anyhow::Result<(cpal::Stream, u16, u32)> {
    let device = cpal::default_host()
        .default_input_device()
        .ok_or_else(|| anyhow!("no microphone found"))?;
    let config = device.default_input_config().context("reading mic config")?;
    let channels = config.channels();
    let rate = config.sample_rate() as u32;
    let stream = match config.sample_format() {
        SampleFormat::F32 => build::<f32>(&device, config.into(), buffer, first)?,
        SampleFormat::I16 => build::<i16>(&device, config.into(), buffer, first)?,
        SampleFormat::I32 => build::<i32>(&device, config.into(), buffer, first)?,
        SampleFormat::U16 => build::<u16>(&device, config.into(), buffer, first)?,
        other => return Err(anyhow!("unsupported mic sample format {other}")),
    };
    stream.play().context("starting mic stream")?;
    Ok((stream, channels, rate))
}

fn build<T>(device: &cpal::Device, config: cpal::StreamConfig, buffer: Arc<Mutex<Vec<f32>>>, first: Arc<OnceLock<Instant>>) -> anyhow::Result<cpal::Stream>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    Ok(device.build_input_stream(
        config,
        move |data: &[T], _: &_| {
            first.get_or_init(Instant::now);
            if let Ok(mut b) = buffer.lock() {
                b.extend(data.iter().map(|s| s.to_sample::<f32>()));
            }
        },
        |err| log::warn!("mic stream error: {err}"),
        None,
    )?)
}
