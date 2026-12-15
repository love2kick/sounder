//! Audio recording from an input device into a WAV file.
//!
//! The input callback copies the samples into a lock-free ring buffer. A
//! writer thread takes them from the ring buffer and writes a 32-bit float
//! WAV file. Thus the callback never waits for the disk.
//!
//! The recorder also gives the capture time of the first recorded frame on
//! the clock of the caller (nanoseconds from a start [`Instant`]). With the
//! output latency, the caller can put the recording at the correct position on
//! the timeline.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{DeviceId, FromSample, SampleFormat, SizedSample, StreamConfig};
use rtrb::{Consumer, Producer, RingBuffer};

use crate::audio::AudioError;

/// The length of the ring buffer in seconds.
const RING_SECONDS: usize = 10;

/// The sleep time of the writer thread when the ring buffer is empty.
const WRITER_SLEEP: Duration = Duration::from_millis(5);

/// The value of the start time before the first callback.
const NO_TIME: u64 = u64::MAX;

/// The result of a recording.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordingResult {
    /// The WAV file.
    pub path: PathBuf,
    /// The number of recorded frames.
    pub frames: u64,
    /// The number of channels.
    pub channels: u16,
    /// The sample rate of the input device in Hz.
    pub sample_rate: u32,
    /// The capture time of the first frame in nanoseconds from the start
    /// [`Instant`] of [`AudioRecorder::start`], or `None` if no audio came.
    pub start_time: Option<u64>,
    /// The number of frames that the callback dropped because the ring buffer was full.
    pub dropped: u64,
}

/// A running recording. Call [`AudioRecorder::finish`] to stop it.
pub struct AudioRecorder {
    stream: Option<cpal::Stream>,
    stop: Arc<AtomicBool>,
    writer: Option<JoinHandle<io::Result<u64>>>,
    start_time: Arc<AtomicU64>,
    dropped: Arc<AtomicU64>,
    path: PathBuf,
    channels: u16,
    sample_rate: u32,
    device_name: String,
}

impl AudioRecorder {
    /// Open an input device and start to record into a new WAV file at `path`.
    ///
    /// `device_id` `None` uses the default input device. The capture times
    /// are in nanoseconds from `origin`.
    ///
    /// # Errors
    ///
    /// Gives an error if there is no input device, if the device cannot start
    /// a stream, or if the file cannot be made.
    pub fn start(
        device_id: Option<&str>,
        path: &Path,
        origin: Instant,
    ) -> Result<Self, AudioError> {
        let host = cpal::default_host();
        let device = match device_id {
            Some(id) => host
                .device_by_id(&DeviceId::from_str(id)?)
                .ok_or_else(|| AudioError::DeviceNotFound(id.to_owned()))?,
            None => host
                .default_input_device()
                .ok_or(AudioError::NoDefaultInput)?,
        };
        let supported = device.default_input_config()?;
        let config: StreamConfig = supported.config();
        let channels = config.channels.max(1);
        let sample_rate = config.sample_rate;

        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder).map_err(|e| AudioError::Io(e.to_string()))?;
        }
        let spec = hound::WavSpec {
            channels,
            sample_rate,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let file =
            hound::WavWriter::create(path, spec).map_err(|e| AudioError::Io(e.to_string()))?;

        let capacity = sample_rate as usize * usize::from(channels) * RING_SECONDS;
        let (producer, consumer) = RingBuffer::new(capacity);
        let stop = Arc::new(AtomicBool::new(false));
        let start_time = Arc::new(AtomicU64::new(NO_TIME));
        let dropped = Arc::new(AtomicU64::new(0));
        let input = InputState {
            producer,
            channels: usize::from(channels),
            start_time: Arc::clone(&start_time),
            dropped: Arc::clone(&dropped),
            origin,
        };
        let stream = match supported.sample_format() {
            SampleFormat::F32 => build_input::<f32>(&device, config, input),
            SampleFormat::I16 => build_input::<i16>(&device, config, input),
            SampleFormat::I24 => build_input::<cpal::I24>(&device, config, input),
            SampleFormat::I32 => build_input::<i32>(&device, config, input),
            SampleFormat::U8 => build_input::<u8>(&device, config, input),
            SampleFormat::U16 => build_input::<u16>(&device, config, input),
            SampleFormat::F64 => build_input::<f64>(&device, config, input),
            other => return Err(AudioError::UnsupportedFormat(other)),
        }?;
        stream.play()?;

        let writer_stop = Arc::clone(&stop);
        let writer = thread::Builder::new()
            .name("sounder-recorder".into())
            .spawn(move || write_file(file, consumer, &writer_stop, channels))
            .map_err(|e| AudioError::Io(e.to_string()))?;

        Ok(Self {
            stream: Some(stream),
            stop,
            writer: Some(writer),
            start_time,
            dropped,
            path: path.to_owned(),
            channels,
            sample_rate,
            device_name: device.to_string(),
        })
    }

    /// The name of the input device.
    pub fn device_name(&self) -> &str {
        &self.device_name
    }

    /// The sample rate of the input device in Hz.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Stop the recording, write the rest of the audio and close the file.
    ///
    /// The call waits for the writer thread. It writes at most the audio of
    /// the ring buffer, so the wait is short.
    ///
    /// # Errors
    ///
    /// Gives an error if the file cannot be written.
    pub fn finish(mut self) -> io::Result<RecordingResult> {
        // Stop the callbacks first: then the ring buffer gets no more audio.
        drop(self.stream.take());
        self.stop.store(true, Ordering::Release);
        let samples = match self.writer.take().map(JoinHandle::join) {
            Some(Ok(result)) => result?,
            Some(Err(_)) => return Err(io::Error::other("the recorder thread stopped")),
            None => 0,
        };
        let start_time = self.start_time.load(Ordering::Acquire);
        Ok(RecordingResult {
            path: self.path.clone(),
            frames: samples / u64::from(self.channels),
            channels: self.channels,
            sample_rate: self.sample_rate,
            start_time: (start_time != NO_TIME).then_some(start_time),
            dropped: self.dropped.load(Ordering::Relaxed),
        })
    }
}

impl Drop for AudioRecorder {
    fn drop(&mut self) {
        drop(self.stream.take());
        self.stop.store(true, Ordering::Release);
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }
}

/// The state of the input callback.
struct InputState {
    producer: Producer<f32>,
    channels: usize,
    start_time: Arc<AtomicU64>,
    dropped: Arc<AtomicU64>,
    origin: Instant,
}

impl InputState {
    /// Copy one callback buffer into the ring buffer. Real-time safe.
    fn push<T>(&mut self, data: &[T], info: &cpal::InputCallbackInfo)
    where
        T: SizedSample,
        f32: FromSample<T>,
    {
        if self.start_time.load(Ordering::Relaxed) == NO_TIME {
            let time = info.timestamp();
            let latency = time.callback.duration_since(time.capture).as_nanos() as u64;
            let now = self.origin.elapsed().as_nanos() as u64;
            self.start_time
                .store(now.saturating_sub(latency), Ordering::Release);
        }
        // Push full frames only. A full ring buffer drops the full buffer.
        let Ok(mut chunk) = self.producer.write_chunk(data.len()) else {
            self.dropped
                .fetch_add((data.len() / self.channels) as u64, Ordering::Relaxed);
            return;
        };
        let (first, second) = chunk.as_mut_slices();
        for (target, sample) in first.iter_mut().chain(second.iter_mut()).zip(data) {
            *target = sample.to_sample::<f32>();
        }
        chunk.commit_all();
    }
}

/// Build the input stream for the sample type `T`.
fn build_input<T>(
    device: &cpal::Device,
    config: StreamConfig,
    mut state: InputState,
) -> Result<cpal::Stream, cpal::Error>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    device.build_input_stream(
        config,
        move |data: &[T], info: &cpal::InputCallbackInfo| state.push(data, info),
        |error| tracing::warn!(%error, "Audio input stream error"),
        None,
    )
}

/// Write the samples of the ring buffer into the file until `stop`. Give the number of samples.
fn write_file(
    mut file: hound::WavWriter<io::BufWriter<fs::File>>,
    mut consumer: Consumer<f32>,
    stop: &AtomicBool,
    channels: u16,
) -> io::Result<u64> {
    let mut written = 0_u64;
    loop {
        // Read the stop flag first: then the slots below include all audio before the stop.
        let stopping = stop.load(Ordering::Acquire);
        let available = consumer.slots();
        if available > 0 {
            let chunk = consumer
                .read_chunk(available)
                .map_err(|e| io::Error::other(e.to_string()))?;
            let (first, second) = chunk.as_slices();
            for &sample in first.iter().chain(second) {
                file.write_sample(sample).map_err(io::Error::other)?;
            }
            written += available as u64;
            chunk.commit_all();
        } else if stopping {
            break;
        } else {
            thread::sleep(WRITER_SLEEP);
        }
    }
    // A partial frame cannot come from the callback, but keep the file valid in any case.
    let partial = written % u64::from(channels);
    for _ in 0..(u64::from(channels) - partial) % u64::from(channels) {
        file.write_sample(0.0_f32).map_err(io::Error::other)?;
        written += 1;
    }
    file.finalize().map_err(io::Error::other)?;
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writer_writes_ring_content_and_stops() {
        let dir = std::env::temp_dir().join(format!("sounder-test-record-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("take.wav");
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let file = hound::WavWriter::create(&path, spec).unwrap();
        let (mut producer, consumer) = RingBuffer::new(1_000);
        for n in 0..200 {
            producer.push(n as f32 / 200.0).unwrap();
        }
        let stop = Arc::new(AtomicBool::new(true));
        let written = write_file(file, consumer, &stop, 2).unwrap();
        assert_eq!(written, 200);

        let reader = hound::WavReader::open(&path).unwrap();
        assert_eq!(reader.spec().channels, 2);
        assert_eq!(reader.duration(), 100);
        let samples: Vec<f32> = reader.into_samples().map(Result::unwrap).collect();
        assert_eq!(samples[199], 199.0 / 200.0);
    }
}
