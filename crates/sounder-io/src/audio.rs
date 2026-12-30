//! Audio output through the system audio driver (`cpal`).
//!
//! The steps to start the output:
//!
//! 1. [`OutputDevice::open`] finds the device and selects the stream format.
//! 2. The caller makes the engine for [`OutputDevice::sample_rate`].
//! 3. [`OutputDevice::start`] starts the stream with a render callback.
//! 4. The caller reads stream events with [`AudioOutput::poll_event`]. After
//!    [`StreamEvent::Lost`], the caller drops the output and opens it again.

use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use assert_no_alloc::assert_no_alloc;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    BufferSize, DeviceId, ErrorKind, FromSample, SampleFormat, SizedSample, StreamConfig,
    SupportedBufferSize, SupportedStreamConfig,
};
use rtrb::{Producer, RingBuffer};

use crate::realtime::OwnPriority;

/// The highest number of frames for one call of the render callback.
///
/// The driver can ask for more frames in one block. Then the callback runs
/// more than one time for that block.
const MAX_RENDER_FRAMES: usize = 4096;

/// The number of stream errors that the error queue holds.
const ERROR_QUEUE_CAPACITY: usize = 64;

/// An error of the audio output.
#[derive(Debug, thiserror::Error)]
pub enum AudioError {
    /// The system has no default output device.
    #[error("no default output device")]
    NoDefaultDevice,
    /// The system has no default input device.
    #[error("no default input device")]
    NoDefaultInput,
    /// No audio device has the requested ID.
    #[error("audio device \"{0}\" not found")]
    DeviceNotFound(String),
    /// A file operation for a recording failed.
    #[error("file error: {0}")]
    Io(String),
    /// The requested block size is not in the range of the device.
    #[error("block size {requested} is out of the device range {min}..={max}")]
    BlockSizeOutOfRange {
        /// The requested block size in frames.
        requested: u32,
        /// The smallest block size of the device in frames.
        min: u32,
        /// The largest block size of the device in frames.
        max: u32,
    },
    /// Sounder cannot write this sample format.
    #[error("sample format {0} is not supported")]
    UnsupportedFormat(SampleFormat),
    /// The audio driver returned an error.
    #[error(transparent)]
    Driver(#[from] cpal::Error),
}

/// The data of one output device for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    /// The stable ID, for example `alsa:default`. Use it with [`OutputRequest::device_id`].
    pub id: String,
    /// The name for people.
    pub name: String,
    /// Tells if this is the default output device of the system.
    pub is_default: bool,
}

/// The output device, block size and sample rate that the user requests.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutputRequest {
    /// The device ID from [`DeviceInfo::id`]. `None` means the default device.
    pub device_id: Option<String>,
    /// The block size in frames. `None` means the default of the driver.
    pub block_size: Option<u32>,
    /// The sample rate in Hz. `None` means the default rate of the device.
    /// A rate that the device does not support gives the default rate.
    pub sample_rate: Option<u32>,
}

/// An event of a running output stream.
#[derive(Debug, Clone, PartialEq)]
pub enum StreamEvent {
    /// A buffer underrun. The output has a short gap.
    Xrun,
    /// The driver moved the stream to a different device. The stream continues.
    Rerouted,
    /// The stream stopped. Drop the output and open it again.
    Lost(cpal::Error),
    /// An error that does not stop the stream.
    Warning(cpal::Error),
}

impl From<cpal::Error> for StreamEvent {
    fn from(error: cpal::Error) -> Self {
        match error.kind() {
            ErrorKind::Xrun => Self::Xrun,
            ErrorKind::DeviceChanged => Self::Rerouted,
            ErrorKind::DeviceNotAvailable
            | ErrorKind::StreamInvalidated
            | ErrorKind::HostUnavailable => Self::Lost(error),
            _ => Self::Warning(error),
        }
    }
}

/// Give all output devices of the default host.
///
/// # Errors
///
/// Gives an error if the driver cannot list the devices.
pub fn output_devices() -> Result<Vec<DeviceInfo>, AudioError> {
    let host = cpal::default_host();
    let default_id = host.default_output_device().and_then(|d| d.id().ok());
    let devices = host
        .output_devices()?
        .filter_map(|device| {
            let id = device.id().ok()?;
            Some(DeviceInfo {
                name: device_name(&device),
                is_default: default_id.as_ref() == Some(&id),
                id: id.to_string(),
            })
        })
        .collect();
    Ok(devices)
}

/// Give all input devices of the default host, for audio recordings.
///
/// # Errors
///
/// Gives an error if the driver cannot list the devices.
pub fn input_devices() -> Result<Vec<DeviceInfo>, AudioError> {
    let host = cpal::default_host();
    let default_id = host.default_input_device().and_then(|d| d.id().ok());
    let devices = host
        .input_devices()?
        .filter_map(|device| {
            let id = device.id().ok()?;
            Some(DeviceInfo {
                name: device_name(&device),
                is_default: default_id.as_ref() == Some(&id),
                id: id.to_string(),
            })
        })
        .collect();
    Ok(devices)
}

/// Give the ID of the default output device, or `None` if there is no default device.
pub fn default_output_device_id() -> Option<String> {
    let device = cpal::default_host().default_output_device()?;
    device.id().ok().map(|id| id.to_string())
}

/// An output device with a selected stream format. The stream is not started.
pub struct OutputDevice {
    device: cpal::Device,
    id: String,
    name: String,
    config: StreamConfig,
    sample_format: SampleFormat,
}

impl OutputDevice {
    /// Find the requested device and select the stream format.
    ///
    /// The format is the default format of the device. If the device also
    /// supports 32-bit float at the same rate, the format is 32-bit float.
    ///
    /// # Errors
    ///
    /// Gives an error if the device is not found, or if the device does not
    /// support the requested block size.
    pub fn open(request: &OutputRequest) -> Result<Self, AudioError> {
        let host = cpal::default_host();
        let device = match &request.device_id {
            Some(id) => {
                let parsed = DeviceId::from_str(id)?;
                host.device_by_id(&parsed)
                    .ok_or_else(|| AudioError::DeviceNotFound(id.clone()))?
            }
            None => host
                .default_output_device()
                .ok_or(AudioError::NoDefaultDevice)?,
        };

        let supported = select_format(&device, request.sample_rate)?;
        let buffer_size = match request.block_size {
            None => BufferSize::Default,
            Some(frames) => {
                check_block_size(frames, *supported.buffer_size())?;
                BufferSize::Fixed(frames)
            }
        };

        let config = StreamConfig {
            buffer_size,
            ..supported.config()
        };
        Ok(Self {
            id: device.id()?.to_string(),
            name: device_name(&device),
            device,
            config,
            sample_format: supported.sample_format(),
        })
    }

    /// The device ID.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Tell if the device has no clock: a null sink that takes each block at
    /// once (for example `alsa:null`). The stream then waits for the time of
    /// each block itself, and the audio thread gets no real-time priority.
    pub fn has_no_clock(&self) -> bool {
        is_clockless(&self.id, &self.name)
    }

    /// The device name for people.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The sample rate in Hz.
    pub fn sample_rate(&self) -> u32 {
        self.config.sample_rate
    }

    /// The number of output channels.
    pub fn channels(&self) -> u16 {
        self.config.channels
    }

    /// The sample format of the device.
    pub fn sample_format(&self) -> SampleFormat {
        self.sample_format
    }

    /// Start the stream.
    ///
    /// The audio thread calls `render` with an interleaved `f32` buffer and the
    /// number of channels. `render` must fill the full buffer. It must not
    /// allocate memory: in debug builds, an allocation stops the program.
    ///
    /// # Errors
    ///
    /// Gives an error if the driver cannot build or start the stream.
    pub fn start<F>(self, render: F) -> Result<AudioOutput, AudioError>
    where
        F: FnMut(&mut [f32], usize) + Send + 'static,
    {
        let (error_tx, error_rx) = RingBuffer::new(ERROR_QUEUE_CAPACITY);
        let callback = Arc::new(CallbackState::default());
        let device = &self.device;
        let config = self.config;
        let pacer = self.has_no_clock().then(|| Pacer::new(config.sample_rate));
        let stream = match self.sample_format {
            SampleFormat::F32 => build_stream::<f32, F>(
                device,
                config,
                render,
                error_tx,
                Arc::clone(&callback),
                pacer,
            ),
            SampleFormat::F64 => build_stream::<f64, F>(
                device,
                config,
                render,
                error_tx,
                Arc::clone(&callback),
                pacer,
            ),
            SampleFormat::I8 => build_stream::<i8, F>(
                device,
                config,
                render,
                error_tx,
                Arc::clone(&callback),
                pacer,
            ),
            SampleFormat::I16 => build_stream::<i16, F>(
                device,
                config,
                render,
                error_tx,
                Arc::clone(&callback),
                pacer,
            ),
            SampleFormat::I24 => build_stream::<cpal::I24, F>(
                device,
                config,
                render,
                error_tx,
                Arc::clone(&callback),
                pacer,
            ),
            SampleFormat::I32 => build_stream::<i32, F>(
                device,
                config,
                render,
                error_tx,
                Arc::clone(&callback),
                pacer,
            ),
            SampleFormat::U8 => build_stream::<u8, F>(
                device,
                config,
                render,
                error_tx,
                Arc::clone(&callback),
                pacer,
            ),
            SampleFormat::U16 => build_stream::<u16, F>(
                device,
                config,
                render,
                error_tx,
                Arc::clone(&callback),
                pacer,
            ),
            SampleFormat::U32 => build_stream::<u32, F>(
                device,
                config,
                render,
                error_tx,
                Arc::clone(&callback),
                pacer,
            ),
            other => return Err(AudioError::UnsupportedFormat(other)),
        }?;
        stream.play()?;

        Ok(AudioOutput {
            stream,
            errors: error_rx,
            callback,
            device: self,
        })
    }
}

/// A running output stream. Drop it to stop the stream.
pub struct AudioOutput {
    stream: cpal::Stream,
    errors: rtrb::Consumer<cpal::Error>,
    /// The values that the render callback writes.
    callback: Arc<CallbackState>,
    device: OutputDevice,
}

/// The values that the render callback writes for the UI thread.
#[derive(Debug, Default)]
struct CallbackState {
    /// The output latency of the last callback in nanoseconds.
    latency: AtomicU64,
    /// The system thread ID of the audio thread, 0 before the first callback.
    thread: AtomicI32,
    /// The number of callbacks that started.
    blocks: AtomicU64,
    /// Tells if the audio thread is in a callback.
    inside: AtomicBool,
    /// The request for real-time priority on the systems where a thread raises itself.
    priority: OwnPriority,
}

/// The sign of life of the audio thread (see [`AudioOutput::pulse`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Pulse {
    /// The number of blocks that the audio thread started.
    pub blocks: u64,
    /// Tells if the audio thread renders a block now. Else it waits for the driver, or it ended.
    pub inside: bool,
}

/// The mark of a callback that runs. It goes away at the end, also after a panic.
struct Inside<'a>(&'a CallbackState);

impl<'a> Inside<'a> {
    fn new(state: &'a CallbackState) -> Self {
        state.inside.store(true, Ordering::Relaxed);
        state.blocks.fetch_add(1, Ordering::Relaxed);
        Self(state)
    }
}

impl Drop for Inside<'_> {
    fn drop(&mut self) {
        self.0.inside.store(false, Ordering::Relaxed);
    }
}

impl AudioOutput {
    /// The sign of life of the audio thread. A number of blocks that does not grow tells that the
    /// output stands still: some drivers stop without a [`StreamEvent`].
    pub fn pulse(&self) -> Pulse {
        Pulse {
            blocks: self.callback.blocks.load(Ordering::Relaxed),
            inside: self.callback.inside.load(Ordering::Relaxed),
        }
    }

    /// The output latency in nanoseconds: the time from the start of the
    /// render callback to the moment the first frame plays. 0 before the
    /// first callback, or if the driver does not tell it.
    pub fn latency_nanos(&self) -> u64 {
        self.callback.latency.load(Ordering::Relaxed)
    }

    /// The system thread ID of the audio thread (Linux `gettid`), or `None`
    /// before the first callback and on other systems. The UI thread gives
    /// the audio thread real-time priority with it
    /// ([`crate::realtime::promote_thread`]).
    pub fn audio_thread_id(&self) -> Option<i32> {
        Some(self.callback.thread.load(Ordering::Relaxed)).filter(|&id| id != 0)
    }

    /// Ask the audio thread to raise its own priority. The next callback does it. Gives
    /// the answer once, and `None` at all other times: call it in each tick.
    ///
    /// Only for Windows and macOS. On Linux the audio thread never answers: use
    /// [`Self::audio_thread_id`].
    pub fn ask_own_priority(&self) -> Option<Result<(), String>> {
        let answer = self.callback.priority.ask()?;
        Some(answer.map_err(crate::realtime::refusal))
    }

    /// The device of the stream.
    pub fn device(&self) -> &OutputDevice {
        &self.device
    }

    /// The block size in frames, or `None` if the driver does not tell it.
    pub fn block_size(&self) -> Option<u32> {
        match self.device.config.buffer_size {
            BufferSize::Fixed(frames) => Some(frames),
            BufferSize::Default => self.stream.buffer_size().ok(),
        }
    }

    /// Give the next stream event, or `None` if there is no event.
    pub fn poll_event(&mut self) -> Option<StreamEvent> {
        self.errors.pop().ok().map(StreamEvent::from)
    }
}

/// Give the device name, or the device ID if the driver does not give a name.
fn device_name(device: &cpal::Device) -> String {
    device
        .description()
        .map(|d| d.name().to_owned())
        .unwrap_or_else(|_| device.to_string())
}

/// Check that the device supports a block size of `frames`.
///
/// If the device does not tell its range, the driver decides when the stream starts.
fn check_block_size(frames: u32, supported: SupportedBufferSize) -> Result<(), AudioError> {
    match supported {
        SupportedBufferSize::Range { min, max } if !(min..=max).contains(&frames) => {
            Err(AudioError::BlockSizeOutOfRange {
                requested: frames,
                min,
                max,
            })
        }
        _ => Ok(()),
    }
}

/// Select the stream format: the default format, with 32-bit float if possible.
fn select_format(
    device: &cpal::Device,
    sample_rate: Option<u32>,
) -> Result<SupportedStreamConfig, AudioError> {
    let default = device.default_output_config()?;
    if let Some(rate) = sample_rate.filter(|&rate| rate != default.sample_rate()) {
        // Prefer 32-bit float at the requested rate, then any format at that rate.
        let ranges: Vec<_> = device
            .supported_output_configs()?
            .filter(|range| range.channels() == default.channels() && range.contains_rate(rate))
            .collect();
        let range = ranges
            .iter()
            .find(|range| range.sample_format() == SampleFormat::F32)
            .or_else(|| ranges.first());
        match range {
            Some(range) => return Ok(range.with_sample_rate(rate)),
            None => tracing::warn!(rate, "The device does not support this sample rate"),
        }
    }
    if default.sample_format() == SampleFormat::F32 {
        return Ok(default);
    }
    let float = device.supported_output_configs()?.find(|range| {
        range.sample_format() == SampleFormat::F32
            && range.channels() == default.channels()
            && range.contains_rate(default.sample_rate())
    });
    Ok(float.map_or(default, |range| {
        range.with_sample_rate(default.sample_rate())
    }))
}

/// Build an output stream for the sample type `T`.
///
/// The engine always renders `f32`. The callback converts the samples to `T`.
fn build_stream<T, F>(
    device: &cpal::Device,
    config: StreamConfig,
    mut render: F,
    mut errors: Producer<cpal::Error>,
    state: Arc<CallbackState>,
    mut pacer: Option<Pacer>,
) -> Result<cpal::Stream, cpal::Error>
where
    T: SizedSample + FromSample<f32>,
    F: FnMut(&mut [f32], usize) + Send + 'static,
{
    let channels = usize::from(config.channels).max(1);
    // Allocate here, not in the audio thread. The size is a multiple of
    // `channels`, so each chunk below holds full frames only.
    let mut scratch = vec![0.0_f32; MAX_RENDER_FRAMES * channels];

    device.build_output_stream(
        config,
        move |data: &mut [T], info: &cpal::OutputCallbackInfo| {
            let _inside = Inside::new(&state);
            let time = info.timestamp();
            let nanos = time.playback.duration_since(time.callback).as_nanos();
            state.latency.store(nanos as u64, Ordering::Relaxed);
            if state.thread.load(Ordering::Relaxed) == 0 {
                state
                    .thread
                    .store(crate::realtime::current_thread_id(), Ordering::Relaxed);
            }
            #[cfg(any(windows, target_os = "macos"))]
            state.priority.answer(crate::realtime::raise_own);
            assert_no_alloc(|| {
                for chunk in data.chunks_mut(scratch.len()) {
                    let buffer = &mut scratch[..chunk.len()];
                    render(buffer, channels);
                    for (out, &sample) in chunk.iter_mut().zip(buffer.iter()) {
                        *out = T::from_sample(sample);
                    }
                }
            });
            if let Some(pacer) = &mut pacer {
                pacer.wait(data.len() / channels);
            }
        },
        // A full queue drops the error. The UI thread already has errors to show.
        move |error| {
            let _ = errors.push(error);
        },
        None,
    )
}

/// Tell if the output device with this ID and name is a null sink with no
/// clock. Its driver takes each block at once, so the audio thread would run
/// without a pause.
fn is_clockless(id: &str, name: &str) -> bool {
    id.eq_ignore_ascii_case("alsa:null") || name.eq_ignore_ascii_case("null")
}

/// The clock of a device without a clock: it waits until the time of each
/// block has passed, so the audio thread plays in real time with pauses.
#[derive(Debug)]
struct Pacer {
    sample_rate: f64,
    /// The time at which the next block is due.
    due: Option<Instant>,
}

impl Pacer {
    /// The longest delay behind the due time. After a longer stop (a debugger,
    /// a sleep of the machine) the clock starts again from now.
    const MAX_LATE: Duration = Duration::from_millis(200);

    fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate: f64::from(sample_rate.max(1)),
            due: None,
        }
    }

    /// Wait until `frames` frames after the last due time. Does not allocate.
    fn wait(&mut self, frames: usize) {
        let now = Instant::now();
        let start = match self.due {
            Some(due) if now.saturating_duration_since(due) < Self::MAX_LATE => due,
            _ => now,
        };
        let due = start + Duration::from_secs_f64(frames as f64 / self.sample_rate);
        self.due = Some(due);
        if let Some(rest) = due.checked_duration_since(Instant::now()) {
            std::thread::sleep(rest);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_null_device_has_no_clock() {
        assert!(is_clockless("alsa:null", "Discard all samples"));
        assert!(is_clockless("pulse:x", "null"));
        assert!(!is_clockless("alsa:default", "Default ALSA Output"));
        assert!(!is_clockless("alsa:hw:CARD=PCH,DEV=0", "HDA Intel PCH"));
    }

    #[test]
    fn the_pacer_gives_real_time_to_a_device_without_a_clock() {
        // D87: on `alsa:null` the audio thread ran without a pause, and the
        // kernel stopped the process at its real-time CPU limit.
        let mut pacer = Pacer::new(48_000);
        let start = Instant::now();
        for _ in 0..10 {
            pacer.wait(480);
        }
        let elapsed = start.elapsed();
        assert!(elapsed >= Duration::from_millis(95), "{elapsed:?}");
        assert!(elapsed < Duration::from_millis(400), "{elapsed:?}");
    }

    #[test]
    fn stream_errors_map_to_events() {
        let event = |kind: ErrorKind| StreamEvent::from(cpal::Error::from(kind));
        assert_eq!(event(ErrorKind::Xrun), StreamEvent::Xrun);
        assert_eq!(event(ErrorKind::DeviceChanged), StreamEvent::Rerouted);
        assert!(matches!(
            event(ErrorKind::DeviceNotAvailable),
            StreamEvent::Lost(_)
        ));
        assert!(matches!(
            event(ErrorKind::StreamInvalidated),
            StreamEvent::Lost(_)
        ));
        assert!(matches!(
            event(ErrorKind::RealtimeDenied),
            StreamEvent::Warning(_)
        ));
    }

    #[test]
    fn block_size_in_range_is_accepted() {
        let range = SupportedBufferSize::Range { min: 64, max: 1024 };
        assert!(check_block_size(64, range).is_ok());
        assert!(check_block_size(1024, range).is_ok());
        assert!(check_block_size(128, SupportedBufferSize::Unknown).is_ok());
    }

    #[test]
    fn block_size_out_of_range_is_rejected() {
        let range = SupportedBufferSize::Range { min: 64, max: 1024 };
        assert!(matches!(
            check_block_size(32, range),
            Err(AudioError::BlockSizeOutOfRange {
                requested: 32,
                min: 64,
                max: 1024
            })
        ));
    }
}
