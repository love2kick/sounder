//! Audio recording from an input device into WAV files.
//!
//! The input callback copies the samples into a lock-free ring buffer. A
//! writer thread takes them from the ring buffer and writes 32-bit float WAV
//! files: one for each [`RecordOutput`], with its channels of the input.
//! Thus the callback never waits for the disk, and each track of a
//! multitrack recording gets its own file.
//!
//! The same input stream also feeds the input monitoring of the engine
//! through an [`InputLink`]. A recorder without outputs only feeds the link.
//!
//! The recorder also gives the capture time of the first recorded frame on
//! the clock of the caller (nanoseconds from a start [`Instant`]). With the
//! output latency, the caller can put the recording at the correct position on
//! the timeline.

use std::fs;
use std::io;
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{DeviceId, FromSample, SampleFormat, SizedSample, StreamConfig};
use rtrb::{Consumer, Producer, RingBuffer};
use sounder_core::input::InputLink;

use crate::audio::AudioError;

/// The length of the ring buffer in seconds.
const RING_SECONDS: usize = 10;

/// The sleep time of the writer thread when the ring buffer is empty.
const WRITER_SLEEP: Duration = Duration::from_millis(5);

/// The value of the start time before the first callback.
const NO_TIME: u64 = u64::MAX;

/// A WAV file of a recording with some channels of the input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordOutput {
    /// The file.
    pub path: PathBuf,
    /// The input channels, from 0. Channels that the device does not have are
    /// left out. If no channel is left, the file gets channel 0.
    pub channels: std::ops::Range<usize>,
}

/// The result of a recording.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordingResult {
    /// The WAV files, in the order of the outputs.
    pub paths: Vec<PathBuf>,
    /// The number of recorded frames.
    pub frames: u64,
    /// The number of channels of the input device.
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
    monitor: Option<Arc<InputLink>>,
    stream: Option<cpal::Stream>,
    stop: Arc<AtomicBool>,
    writer: Option<JoinHandle<io::Result<u64>>>,
    start_time: Arc<AtomicU64>,
    dropped: Arc<AtomicU64>,
    paths: Vec<PathBuf>,
    channels: u16,
    sample_rate: u32,
    device_name: String,
}

impl AudioRecorder {
    /// Open an input device and start to record into new WAV files: one for each output.
    ///
    /// `device_id` `None` uses the default input device. The capture times
    /// are in nanoseconds from `origin`. With `monitor`, the stream also feeds
    /// the input monitoring of the engine. `outputs` can be empty: then the
    /// stream only feeds `monitor`.
    ///
    /// # Errors
    ///
    /// Gives an error if there is no input device, if the device cannot start
    /// a stream, or if a file cannot be made.
    pub fn start(
        device_id: Option<&str>,
        outputs: &[RecordOutput],
        origin: Instant,
        monitor: Option<Arc<InputLink>>,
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

        let files = create_files(outputs, channels, sample_rate)?;

        let capacity = sample_rate as usize * usize::from(channels) * RING_SECONDS;
        let (producer, consumer) = RingBuffer::new(capacity);
        let stop = Arc::new(AtomicBool::new(false));
        let start_time = Arc::new(AtomicU64::new(NO_TIME));
        let dropped = Arc::new(AtomicU64::new(0));
        if let Some(link) = &monitor {
            link.set_format(usize::from(channels), sample_rate);
        }
        let input = InputState {
            producer,
            monitor: monitor.clone(),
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
            .spawn(move || write_files(files, &mut { consumer }, &writer_stop, channels))
            .map_err(|e| AudioError::Io(e.to_string()))?;

        Ok(Self {
            monitor,
            stream: Some(stream),
            stop,
            writer: Some(writer),
            start_time,
            dropped,
            paths: outputs.iter().map(|o| o.path.clone()).collect(),
            channels,
            sample_rate,
            device_name: device.to_string(),
        })
    }

    /// Stop the input stream and tell the monitor link that no stream writes.
    fn stop_stream(&mut self) {
        drop(self.stream.take());
        if let Some(link) = self.monitor.take() {
            link.set_format(0, 0);
        }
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
        self.stop_stream();
        self.stop.store(true, Ordering::Release);
        let samples = match self.writer.take().map(JoinHandle::join) {
            Some(Ok(result)) => result?,
            Some(Err(_)) => return Err(io::Error::other("the recorder thread stopped")),
            None => 0,
        };
        let start_time = self.start_time.load(Ordering::Acquire);
        Ok(RecordingResult {
            paths: self.paths.clone(),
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
        self.stop_stream();
        self.stop.store(true, Ordering::Release);
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }
}

/// A recording from a queue that another thread fills: the resample queue
/// of the engine. Call [`QueueRecorder::finish`] to stop it.
pub struct QueueRecorder {
    stop: Arc<AtomicBool>,
    writer: Option<JoinHandle<(io::Result<u64>, Consumer<f32>)>>,
    paths: Vec<PathBuf>,
    channels: u16,
    sample_rate: u32,
}

impl QueueRecorder {
    /// Start a writer thread that writes the interleaved frames of
    /// `consumer` (`channels` channels at `sample_rate` Hz) into one WAV file
    /// for each output. The samples that are in the queue before the start
    /// are dropped.
    ///
    /// # Errors
    ///
    /// Gives an error if a file cannot be made or the thread cannot start.
    pub fn start(
        mut consumer: Consumer<f32>,
        channels: u16,
        sample_rate: u32,
        outputs: &[RecordOutput],
    ) -> Result<Self, AudioError> {
        let channels = channels.max(1);
        let files = create_files(outputs, channels, sample_rate)?;
        if let Ok(old) = consumer.read_chunk(consumer.slots()) {
            old.commit_all();
        }
        let stop = Arc::new(AtomicBool::new(false));
        let writer_stop = Arc::clone(&stop);
        let writer = thread::Builder::new()
            .name("sounder-resample".into())
            .spawn(move || {
                let written = write_files(files, &mut consumer, &writer_stop, channels);
                (written, consumer)
            })
            .map_err(|e| AudioError::Io(e.to_string()))?;
        Ok(Self {
            stop,
            writer: Some(writer),
            paths: outputs.iter().map(|o| o.path.clone()).collect(),
            channels,
            sample_rate,
        })
    }

    /// Stop the recording and close the files. Gives the result and the
    /// queue back. The start time of the result is `None`: the caller knows
    /// the position of the first frame.
    ///
    /// # Errors
    ///
    /// Gives an error in the result if a file cannot be written.
    pub fn finish(mut self) -> (io::Result<RecordingResult>, Option<Consumer<f32>>) {
        self.stop.store(true, Ordering::Release);
        let Some(Ok((written, consumer))) = self.writer.take().map(JoinHandle::join) else {
            return (Err(io::Error::other("the resample thread stopped")), None);
        };
        let result = written.map(|samples| RecordingResult {
            paths: self.paths.clone(),
            frames: samples / u64::from(self.channels),
            channels: self.channels,
            sample_rate: self.sample_rate,
            start_time: None,
            dropped: 0,
        });
        (result, Some(consumer))
    }
}

impl Drop for QueueRecorder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }
}

/// Make one WAV file for each output with its channels of an input with `channels` channels.
fn create_files(
    outputs: &[RecordOutput],
    channels: u16,
    sample_rate: u32,
) -> Result<Vec<OutputFile>, AudioError> {
    let mut files = Vec::with_capacity(outputs.len());
    for output in outputs {
        if let Some(folder) = output.path.parent() {
            fs::create_dir_all(folder).map_err(|e| AudioError::Io(e.to_string()))?;
        }
        let picked = picked_channels(&output.channels, usize::from(channels));
        let spec = hound::WavSpec {
            channels: picked.len() as u16,
            sample_rate,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let file = hound::WavWriter::create(&output.path, spec)
            .map_err(|e| AudioError::Io(e.to_string()))?;
        files.push((file, picked));
    }
    Ok(files)
}

/// The state of the input callback.
struct InputState {
    producer: Producer<f32>,
    monitor: Option<Arc<InputLink>>,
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
        if let Some(link) = &self.monitor {
            // A full monitor ring loses the buffer: the engine repeats a frame.
            link.push(data.len(), |i| data[i].to_sample::<f32>());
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

/// Give the channels of `wanted` that a device with `available` channels has, or channel 0.
fn picked_channels(wanted: &std::ops::Range<usize>, available: usize) -> Vec<usize> {
    let picked: Vec<usize> = wanted.clone().filter(|&c| c < available).collect();
    if picked.is_empty() { vec![0] } else { picked }
}

/// A WAV file of the writer thread and the input channels that go into it.
type OutputFile = (hound::WavWriter<io::BufWriter<fs::File>>, Vec<usize>);

/// Write the frames of the ring buffer into the files until `stop`. Give the
/// number of samples that came from the ring buffer.
fn write_files(
    mut files: Vec<OutputFile>,
    consumer: &mut Consumer<f32>,
    stop: &AtomicBool,
    channels: u16,
) -> io::Result<u64> {
    let channels = usize::from(channels);
    let mut written = 0_u64;
    // A frame can end between two reads: keep its first samples.
    let mut frame: Vec<f32> = Vec::with_capacity(channels);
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
                frame.push(sample);
                if frame.len() == channels {
                    write_frame(&mut files, &frame)?;
                    frame.clear();
                }
            }
            written += available as u64;
            chunk.commit_all();
        } else if stopping {
            break;
        } else {
            thread::sleep(WRITER_SLEEP);
        }
    }
    // A partial frame cannot come from the callback, but keep the files valid in any case.
    if !frame.is_empty() {
        written += (channels - frame.len()) as u64;
        frame.resize(channels, 0.0);
        write_frame(&mut files, &frame)?;
    }
    for (file, _) in files {
        file.finalize().map_err(io::Error::other)?;
    }
    Ok(written)
}

/// Write the channels of one input frame into each file.
fn write_frame(files: &mut [OutputFile], frame: &[f32]) -> io::Result<()> {
    for (file, picked) in files.iter_mut() {
        for &channel in picked.iter() {
            file.write_sample(frame[channel])
                .map_err(io::Error::other)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn writer_writes_channels_of_each_output_and_stops() {
        let dir = std::env::temp_dir().join(format!("sounder-test-record-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let spec = |channels| hound::WavSpec {
            channels,
            sample_rate: 48_000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let stereo = dir.join("stereo.wav");
        let mono = dir.join("mono.wav");
        let files = vec![
            (
                hound::WavWriter::create(&stereo, spec(2)).unwrap(),
                picked_channels(&(0..2), 3),
            ),
            (
                hound::WavWriter::create(&mono, spec(1)).unwrap(),
                picked_channels(&(2..3), 3),
            ),
        ];
        // 100 frames of 3 channels: the channel number plus the frame number / 1000.
        let (mut producer, consumer) = RingBuffer::new(1_000);
        for n in 0..100 {
            for c in 0..3 {
                producer.push(c as f32 + n as f32 / 1_000.0).unwrap();
            }
        }
        let stop = Arc::new(AtomicBool::new(true));
        let written = write_files(files, &mut { consumer }, &stop, 3).unwrap();
        assert_eq!(written, 300);

        let samples = |path: &Path| -> Vec<f32> {
            hound::WavReader::open(path)
                .unwrap()
                .into_samples()
                .map(Result::unwrap)
                .collect()
        };
        let left_right = samples(&stereo);
        assert_eq!(left_right.len(), 200);
        assert_eq!(left_right[198], 0.099);
        assert_eq!(left_right[199], 1.099);
        let third = samples(&mono);
        assert_eq!(third.len(), 100);
        assert_eq!(third[99], 2.099);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn queue_recorder_writes_the_queue_and_gives_it_back() {
        let dir = std::env::temp_dir().join(format!("sounder-test-queue-{}", std::process::id()));
        let path = dir.join("resample.wav");
        let (mut producer, consumer) = RingBuffer::new(1_000);
        producer.push(9.0).unwrap();
        let outputs = [RecordOutput {
            path: path.clone(),
            channels: 2..4,
        }];
        let recorder = QueueRecorder::start(consumer, 4, 48_000, &outputs).unwrap();
        for n in 0..50 {
            for c in 0..4 {
                producer.push((c * 100 + n) as f32).unwrap();
            }
        }
        thread::sleep(Duration::from_millis(50));
        let (result, consumer) = recorder.finish();
        let result = result.unwrap();
        assert!(consumer.is_some());
        assert_eq!(result.frames, 50);
        let samples: Vec<f32> = hound::WavReader::open(&path)
            .unwrap()
            .into_samples()
            .map(Result::unwrap)
            .collect();
        assert_eq!(samples.len(), 100);
        assert_eq!(&samples[..2], &[200.0, 300.0], "the old sample is gone");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_channels_fall_back_to_the_first() {
        assert_eq!(picked_channels(&(0..2), 1), vec![0]);
        assert_eq!(picked_channels(&(4..6), 2), vec![0]);
        assert_eq!(picked_channels(&(1..3), 4), vec![1, 2]);
    }
}
