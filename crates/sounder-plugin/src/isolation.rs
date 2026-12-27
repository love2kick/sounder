//! Plugins in a separate process.
//!
//! An isolated plugin runs in a child process: `sounder --plugin-host <FILE>`.
//! A crash or a hang of the plugin then stops only the child, and Sounder
//! keeps playing.
//!
//! - **Audio:** the file `<FILE>` is shared memory ([`Block`]) with a ring of
//!   [`SLOTS`] slots. Each slot has the input, the output and the events of one
//!   plugin block of [`BLOCK_FRAMES`] frames. At the end of block N the audio
//!   thread writes block N into a slot and sets its state to "request", and it
//!   reads the result of block N - lag. The audio thread of the child processes
//!   the slots in order and sets each to "done". Thus the audio thread never
//!   waits. The lag ([`lag_blocks`]) covers one audio callback, because the
//!   engine processes all plugin blocks of a callback at once: the plugin gets
//!   `lag` blocks more of latency. A result that is not done in time is a
//!   dropout: an effect gives its dry input, an instrument gives silence.
//! - **Control:** the main thread sends [`Request`]s as RON lines to the
//!   standard input of the child and reads [`Reply`]s from its standard output:
//!   start, state, presets and the window. The plugin process makes the
//!   window of the plugin itself. Sounder does not wait for it.
//! - **Crash detection:** the UI thread sees when the child stops, or when it
//!   does not finish a block or answer a request for some time (then it stops
//!   the child). The
//!   last state of the plugin stays, and a restart starts a new child with it.
//!
//! The only `unsafe` code maps the shared memory and reads it as a [`Block`].

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Stdio};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use memmap2::MmapMut;
use serde::{Deserialize, Serialize};
use sounder_core::midi::ControlKind;
use sounder_dsp::{Device, Instrument, TransportInfo};
use sounder_model::{DeviceId, PluginParam, PluginRef, TrackId};
use sounder_synths::live_step::{decode_step, encode_step};

use crate::PluginError;
use crate::catalog::{Catalog, PluginInfo};
use crate::host::{Owner, PluginHost};
use crate::processor::{BLOCK_FRAMES, ParamChange, PendingValues, PluginProcessor, Role};
use crate::window::{Desktop, WindowRequest};

/// The command line flag of the plugin process: `sounder --plugin-host <FILE>`.
pub const PLUGIN_HOST_FLAG: &str = "--plugin-host";

/// The number of events that one block can hold. More events wait for the next block.
const MAX_EVENTS: usize = 256;

/// The number of block slots in the shared memory. The lag is at most `SLOTS - 1`.
pub const SLOTS: usize = 40;

/// Give the lag in plugin blocks for audio callbacks of `frames` frames: one
/// callback and one block more, at least 2 and at most `SLOTS - 1`.
pub fn lag_blocks(frames: u32) -> u32 {
    (frames.div_ceil(BLOCK_FRAMES as u32) + 1).clamp(2, SLOTS as u32 - 1)
}

/// The longest time for the start of a plugin in the child.
const START_TIMEOUT: Duration = Duration::from_secs(10);

/// The longest time for other requests to the child.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(2);

/// The longest time for an answer of the main thread of the child before
/// Sounder stops it as hung. The start of a large window can take seconds.
const MAIN_HANG: Duration = Duration::from_secs(20);

/// The time between two polls of the main thread of the child.
const CHILD_MAIN_POLL: Duration = Duration::from_millis(10);

/// The time between two polls while the window of the plugin is open.
const CHILD_WINDOW_POLL: Duration = Duration::from_millis(4);

/// The time that the child has to stop after Sounder is gone.
const CHILD_STOP_TIME: Duration = Duration::from_secs(3);

/// The child polls for a new block this often after a short spin.
const CHILD_POLL: Duration = Duration::from_micros(50);

/// The number of spins of the child before it sleeps.
const CHILD_SPINS: u32 = 2_000;

/// The number of short sleeps (about 10 ms) before the child sleeps longer.
const CHILD_SHORT_SLEEPS: u32 = 200;

/// The sleep of the child when no block came for a while (the audio stopped).
const CHILD_IDLE_POLL: Duration = Duration::from_millis(1);

/// The block states.
const IDLE: u32 = 0;
const REQUEST: u32 = 1;
const DONE: u32 = 2;

/// The event kinds in an [`EventSlot`].
const EVENT_PARAM: u32 = 1;
const EVENT_NOTE_ON: u32 = 2;
const EVENT_NOTE_OFF: u32 = 3;
const EVENT_CONTROL: u32 = 4;
const EVENT_RESET: u32 = 5;

/// One event of a block in shared memory.
#[repr(C)]
struct EventSlot {
    kind: AtomicU32,
    frame: AtomicU32,
    a: AtomicU32,
    b: AtomicU32,
}

/// One plugin block in shared memory.
#[repr(C)]
struct Slot {
    state: AtomicU32,
    event_count: AtomicU32,
    has_transport: AtomicU32,
    _reserved: AtomicU32,
    /// Playing, tempo, beats, beats per frame, numerator, denominator.
    transport: [AtomicU64; 6],
    input: [[AtomicU32; BLOCK_FRAMES]; 2],
    output: [[AtomicU32; BLOCK_FRAMES]; 2],
    events: [EventSlot; MAX_EVENTS],
}

/// The shared memory of one plugin.
///
/// All fields are atomics, so both processes can read and write them. All
/// zero bytes are a valid start: each slot is [`IDLE`].
#[repr(C)]
pub(crate) struct Block {
    quit: AtomicU32,
    /// The step that the sequencer of a Sounder synth plays now (see
    /// [`sounder_synths::live_step::encode_step`]).
    live_step: AtomicU32,
    /// The number of blocks that the audio thread sent.
    sent: AtomicU64,
    /// The number of blocks that the child processed.
    done: AtomicU64,
    /// The number of blocks without a result in time.
    dropouts: AtomicU64,
    slots: [Slot; SLOTS],
}

/// A memory map of a [`Block`].
pub(crate) struct SharedBlock {
    _map: MmapMut,
    block: NonNull<Block>,
    /// The file of the map in the process that made it. The field is after the
    /// map: Windows does not remove a file with an open map.
    file: Option<SharedFile>,
}

/// The file of a shared block. It goes with this value.
struct SharedFile(PathBuf);

impl Drop for SharedFile {
    fn drop(&mut self) {
        // The file can be gone already (it is removed after the start on Unix).
        let _ = fs::remove_file(&self.0);
    }
}

// SAFETY: `Block` has only atomic fields, so shared access from many threads
// is safe. The map lives as long as the `SharedBlock`.
unsafe impl Send for SharedBlock {}
// SAFETY: see `Send`.
unsafe impl Sync for SharedBlock {}

impl SharedBlock {
    /// Make a new shared block in the file `path`. The file goes when the block is dropped.
    fn create(path: &Path) -> std::io::Result<Self> {
        let file = File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .open(path)?;
        file.set_len(size_of::<Block>() as u64)?;
        let mut shared = Self::map(&file)?;
        shared.file = Some(SharedFile(path.to_owned()));
        Ok(shared)
    }

    /// Open the shared block of the file `path`, in the child.
    fn open(path: &Path) -> std::io::Result<Self> {
        let file = File::options().read(true).write(true).open(path)?;
        Self::map(&file)
    }

    fn map(file: &File) -> std::io::Result<Self> {
        // SAFETY: the file is a private temporary file of Sounder and its
        // child. Both processes change the memory only through the atomic
        // fields of `Block`, so changes by the other process are expected.
        let mut map = unsafe { MmapMut::map_mut(file)? };
        let pointer = map.as_mut_ptr();
        if map.len() < size_of::<Block>() || pointer.align_offset(align_of::<Block>()) != 0 {
            return Err(std::io::Error::other("the shared memory has a wrong size"));
        }
        let block = NonNull::new(pointer.cast::<Block>())
            .ok_or_else(|| std::io::Error::other("the shared memory has no address"))?;
        Ok(Self {
            _map: map,
            block,
            file: None,
        })
    }

    /// The shared block.
    fn get(&self) -> &Block {
        // SAFETY: `map` checked the size and the alignment, all bit patterns
        // are valid for atomics, and the map lives as long as `self`.
        unsafe { self.block.as_ref() }
    }
}

/// A request from Sounder to the plugin process.
///
/// Each line on the pipe is `(id, request)`. The plugin process answers with
/// `(id, reply)` with the same ID. A message that is not an answer
/// ([`Reply::Change`], [`Reply::Window`], [`Reply::Restart`]) has the ID 0. Sounder starts the
/// plugin process from its own program file, so both sides always use the
/// same form of the lines.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) enum Request {
    /// Load and start the plugin.
    Start(Box<StartPlugin>),
    /// Give the plugin state: with these parameter values of the project
    /// ([`PluginHost::base_state`]), or with the values that play now (`None`).
    SaveState(Option<Vec<f32>>),
    /// Load a state (a preset) and give the parameter values after it.
    LoadState(Vec<u8>),
    /// Find out if a VST3 plugin has a window. The answer is a [`Reply::Window`]
    /// with [`WindowMessage::Exists`].
    FindWindow(Desktop),
    /// Open the window of the plugin, or bring it to the front. The answer is
    /// a [`Reply::Window`].
    OpenWindow(OpenWindow),
    /// Close the window of the plugin.
    CloseWindow,
    /// Stop the process.
    Quit,
}

/// The window to open in a plugin process.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct OpenWindow {
    title: String,
    desktop: Desktop,
    place: Option<(i32, i32)>,
}

/// News of the window of a plugin process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum WindowMessage {
    /// The plugin has a window (`true`) or none.
    Exists(bool),
    /// The window is open.
    Opened,
    /// The window closed at this place on the screen.
    Closed(Option<(i32, i32)>),
    /// The window did not open.
    Failed(String),
    /// The user pressed Space in the window.
    Space,
}

/// The plugin to start in a plugin process.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct StartPlugin {
    /// The catalog entry of the plugin: the file and the ID.
    pub(crate) info: PluginInfo,
    /// The plugin with its parameter list and state.
    pub(crate) plugin: PluginRef,
    /// The parameter values of the project, in index order.
    pub(crate) params: Vec<f32>,
    pub(crate) sample_rate: u32,
    /// Tells if the plugin is an instrument (else an effect).
    pub(crate) instrument: bool,
}

/// An answer or a message of the plugin process.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) enum Reply {
    /// The plugin runs. `latency` is the latency of the processor in Sounder.
    Started(Box<StartedPlugin>),
    /// The plugin state.
    State(Option<Vec<u8>>),
    /// The parameter values, in index order.
    Values(Vec<f32>),
    /// The request is done.
    Done,
    /// The request failed.
    Failed(String),
    /// The plugin changed a parameter itself (not an answer).
    Change(ParamChange),
    /// News of the window (not an answer).
    Window(WindowMessage),
    /// The plugin asked for a restart, for example for a new latency (not an answer).
    Restart,
}

/// The facts of a started plugin in a plugin process.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct StartedPlugin {
    /// The latency of the processor in Sounder: the plugin and one block.
    pub(crate) latency: u32,
    /// Tells if a CLAP plugin has a window. A VST3 plugin tells it later
    /// ([`Request::FindWindow`]).
    pub(crate) window: bool,
    /// Tells if an instrument takes the audio input of its track (an input port).
    pub(crate) input: bool,
    /// A new description of the parameter list, if the project has an older form.
    pub(crate) params: Option<Vec<PluginParam>>,
}

/// The program that runs plugin processes.
#[derive(Debug, Clone)]
pub struct HostProgram {
    /// The program file.
    pub program: PathBuf,
    /// The arguments before [`PLUGIN_HOST_FLAG`].
    pub args: Vec<String>,
}

impl HostProgram {
    /// This program (`sounder`), or `None` if its path is unknown.
    pub fn current() -> Option<Self> {
        Some(Self {
            program: std::env::current_exe().ok()?,
            args: Vec::new(),
        })
    }
}

/// The UI thread side of one plugin process.
pub(crate) struct Remote {
    child: Child,
    stdin: ChildStdin,
    /// The answers with the ID of their request.
    replies: mpsc::Receiver<(u64, Reply)>,
    /// The ID of the last request. The first request has the ID 1.
    last_id: u64,
    changes: mpsc::Receiver<ParamChange>,
    /// The changes that [`Remote::has_news`] took from the channel already.
    early_changes: Vec<ParamChange>,
    window_messages: mpsc::Receiver<WindowMessage>,
    /// The messages that [`Remote::has_news`] took from the channel already.
    early_messages: Vec<WindowMessage>,
    /// Tells if the window of the plugin is open or opens now.
    window_open: bool,
    /// The request for a state copy that waits for its answer, and its time.
    state_copy: Option<(u64, Instant)>,
    shared: Arc<SharedBlock>,
    /// The number of done blocks at the last progress, and its time.
    progress: (u64, Instant),
    /// The reason of a crash, or `None` while the process runs.
    crashed: Option<String>,
    /// The last known plugin state.
    pub(crate) last_state: Option<Vec<u8>>,
    last_state_time: Instant,
    /// Set by the reader thread when the plugin asks for a restart.
    restart: Arc<AtomicBool>,
}

/// The result of the start of a plugin process.
pub(crate) struct RemoteStart {
    pub(crate) remote: Remote,
    pub(crate) processor: Box<RemoteProcessor>,
    pub(crate) window: bool,
    /// A new description of the parameter list, if the project has an older form.
    pub(crate) params: Option<Vec<PluginParam>>,
}

impl Remote {
    /// Start a plugin process and start the plugin of `start` in it.
    ///
    /// `key` is the instance key of the processor, and `lag` the lag in plugin
    /// blocks (see [`lag_blocks`]).
    pub(crate) fn start(
        program: &HostProgram,
        key: u64,
        lag: u32,
        mut start: StartPlugin,
    ) -> Result<RemoteStart, PluginError> {
        let role = if start.instrument {
            Role::Instrument
        } else {
            Role::Effect
        };
        // The plugin process runs the plugin in its own process.
        start.plugin.isolated = false;
        let error = |e: std::io::Error| PluginError::Load(format!("plugin process: {e}"));
        // Each host counts its own keys: the file name also needs a number of the process.
        static FILES: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "sounder-plugin-{}-{key}-{}.shm",
            std::process::id(),
            FILES.fetch_add(1, Ordering::Relaxed)
        ));
        let shared = Arc::new(SharedBlock::create(&path).map_err(error)?);
        let mut child = crate::plugin_command(&program.program)
            .args(&program.args)
            .arg(PLUGIN_HOST_FLAG)
            .arg(&path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(crate::log_output())
            .spawn()
            .map_err(error)?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            // Both pipes were asked for, so this does not happen.
            let _ = child.kill();
            let _ = child.wait();
            return Err(PluginError::Load("plugin process: no pipes".into()));
        };
        let (reply_tx, replies) = mpsc::channel();
        let (change_tx, changes) = mpsc::channel();
        let (window_tx, window_messages) = mpsc::channel();
        let restart = Arc::new(AtomicBool::new(false));
        let restart_flag = Arc::clone(&restart);
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                let sent = match ron::from_str::<(u64, Reply)>(&line) {
                    Ok((_, Reply::Change(change))) => change_tx.send(change).is_ok(),
                    Ok((_, Reply::Window(message))) => window_tx.send(message).is_ok(),
                    Ok((_, Reply::Restart)) => {
                        restart_flag.store(true, Ordering::Release);
                        true
                    }
                    Ok(answer) => reply_tx.send(answer).is_ok(),
                    Err(_) => true,
                };
                if !sent {
                    break;
                }
            }
        });
        let mut remote = Self {
            child,
            stdin,
            replies,
            last_id: 0,
            changes,
            early_changes: Vec::new(),
            window_messages,
            early_messages: Vec::new(),
            window_open: false,
            state_copy: None,
            shared: Arc::clone(&shared),
            progress: (0, Instant::now()),
            crashed: None,
            last_state: start.plugin.state.clone(),
            last_state_time: Instant::now(),
            restart,
        };
        let param_count = start.params.len();
        let request = Request::Start(Box::new(start));
        let started = match remote.request(&request, START_TIMEOUT)? {
            Reply::Started(started) => *started,
            Reply::Failed(reason) => return Err(PluginError::Load(reason)),
            other => return Err(PluginError::Load(format!("plugin process: {other:?}"))),
        };
        // Both processes have the map now: the file name is not necessary.
        #[cfg(unix)]
        let _ = fs::remove_file(&path);
        let latency = started.latency + (lag - 1) * BLOCK_FRAMES as u32;
        let mut processor = Box::new(RemoteProcessor::new(
            key,
            role,
            shared,
            latency,
            u64::from(lag),
            param_count,
        ));
        processor.takes_input = started.input && role == Role::Instrument;
        Ok(RemoteStart {
            remote,
            processor,
            window: started.window,
            params: started.params,
        })
    }

    /// Send `request` and wait at most `timeout` for the answer. Does not wait
    /// for a process that did not answer the last state copy in time.
    pub(crate) fn request(
        &mut self,
        request: &Request,
        timeout: Duration,
    ) -> Result<Reply, PluginError> {
        if self
            .state_copy
            .is_some_and(|(_, sent)| sent.elapsed() >= REQUEST_TIMEOUT)
        {
            self.take_state_copy();
            if self.state_copy.is_some() {
                return Err(no_answer());
            }
        }
        let id = self.send(request)?;
        let copy = self.state_copy.map(|(id, _)| id);
        let mut state = None;
        let reply = wait_reply(&self.replies, id, timeout, |answer, reply| {
            if Some(answer) == copy {
                state = Some(reply);
            }
        });
        if let Some(copy) = state {
            self.keep_state_copy(copy);
        }
        reply
    }

    /// Send `request` without a wait. Give its ID.
    fn send(&mut self, request: &Request) -> Result<u64, PluginError> {
        if let Some(reason) = &self.crashed {
            return Err(PluginError::Load(reason.clone()));
        }
        self.last_id += 1;
        let id = self.last_id;
        let line = ron::to_string(&(id, request)).map_err(|e| PluginError::Load(e.to_string()))?;
        writeln!(self.stdin, "{line}")
            .and_then(|()| self.stdin.flush())
            .map_err(|e| PluginError::Load(format!("plugin process: {e}")))?;
        Ok(id)
    }

    /// Give the state of the plugin (see [`Request::SaveState`]), or its last
    /// known state if the process does not answer in `timeout`.
    pub(crate) fn state(&mut self, base: Option<&[f32]>, timeout: Duration) -> Option<Vec<u8>> {
        let request = Request::SaveState(base.map(<[f32]>::to_vec));
        if let Ok(Reply::State(Some(state))) = self.request(&request, timeout) {
            self.last_state = Some(state);
        }
        self.last_state.clone()
    }

    /// Take the answer to the state copy, if it is here.
    fn take_state_copy(&mut self) {
        while let Some((id, _)) = self.state_copy {
            match self.replies.try_recv() {
                Ok((answer, reply)) if answer == id => self.keep_state_copy(reply),
                // The late answer to a request that nobody waits for.
                Ok(_) => {}
                Err(_) => break,
            }
        }
    }

    fn keep_state_copy(&mut self, reply: Reply) {
        self.state_copy = None;
        if let Reply::State(Some(state)) = reply {
            self.last_state = Some(state);
        }
    }

    /// Ask the process if its VST3 plugin has a window. Does not wait.
    pub(crate) fn find_window(&mut self, desktop: &Desktop) {
        // A process that is gone shows in the next check.
        let _ = self.send(&Request::FindWindow(desktop.clone()));
    }

    /// Ask the process to open the window of the plugin. Does not wait: the
    /// result comes with [`Self::take_window_messages`].
    pub(crate) fn open_window(&mut self, request: &WindowRequest<'_>) -> Result<(), PluginError> {
        self.send(&Request::OpenWindow(OpenWindow {
            title: request.title.to_owned(),
            desktop: request.desktop.clone(),
            place: request.place,
        }))?;
        self.window_open = true;
        Ok(())
    }

    /// Ask the process to close the window of the plugin.
    pub(crate) fn close_window(&mut self) {
        if self.window_open {
            // The window of a process that is gone is closed already.
            let _ = self.send(&Request::CloseWindow);
            self.window_open = false;
        }
    }

    /// Tell if the window of the plugin is open or opens now.
    pub(crate) fn window_open(&self) -> bool {
        self.window_open && self.crashed.is_none()
    }

    /// Give the news of the window since the last call.
    pub(crate) fn take_window_messages(&mut self) -> Vec<WindowMessage> {
        let mut messages = std::mem::take(&mut self.early_messages);
        messages.extend(self.window_messages.try_iter());
        for message in &messages {
            match message {
                WindowMessage::Opened => self.window_open = true,
                WindowMessage::Closed(_) | WindowMessage::Failed(_) => self.window_open = false,
                WindowMessage::Space | WindowMessage::Exists(_) => {}
            }
        }
        messages
    }

    /// Tell if parameter changes or window messages wait.
    pub(crate) fn has_news(&mut self) -> bool {
        self.early_changes.extend(self.changes.try_iter());
        self.early_messages.extend(self.window_messages.try_iter());
        !self.early_changes.is_empty() || !self.early_messages.is_empty()
    }

    /// Give the reason of the crash, or `None` while the plugin runs.
    pub(crate) fn crashed(&self) -> Option<&str> {
        self.crashed.as_deref()
    }

    /// The number of blocks without a result in time.
    pub(crate) fn dropouts(&self) -> u64 {
        self.shared.get().dropouts.load(Ordering::Relaxed)
    }

    /// Give the step that the sequencer of the synth plays now, if any.
    pub(crate) fn live_step(&self) -> Option<usize> {
        decode_step(self.shared.get().live_step.load(Ordering::Relaxed))
    }

    /// Give the parameter changes that the plugin made itself.
    pub(crate) fn take_changes(&mut self) -> Vec<ParamChange> {
        let mut changes = std::mem::take(&mut self.early_changes);
        changes.extend(self.changes.try_iter());
        changes
    }

    /// Tell if the plugin asked for a restart since the last call.
    pub(crate) fn take_restart(&self) -> bool {
        self.restart.swap(false, Ordering::AcqRel)
    }

    /// Check the process. Gives `true` if it crashed or hung now; then it is stopped.
    ///
    /// `hang` is the longest time that a block can wait. `state_every` is the
    /// time between two copies of the plugin state for a restart.
    pub(crate) fn check(&mut self, hang: Duration, state_every: Duration) -> bool {
        if self.crashed.is_some() {
            return false;
        }
        let reason = match self.child.try_wait() {
            Ok(Some(status)) => Some(format!("The plugin process stopped ({status}).")),
            Ok(None) => {
                self.take_state_copy();
                self.hung(hang)
            }
            Err(error) => Some(format!("The plugin process is lost: {error}.")),
        };
        if let Some(reason) = reason {
            self.kill();
            self.crashed = Some(reason);
            return true;
        }
        if self.state_copy.is_none() && self.last_state_time.elapsed() >= state_every {
            self.last_state_time = Instant::now();
            // The answer comes later: a slow plugin must not stop the window
            // of Sounder. A process that is gone shows in the next check.
            self.state_copy = self
                .send(&Request::SaveState(None))
                .ok()
                .map(|id| (id, Instant::now()));
        }
        false
    }

    /// Give the reason if a block waits longer than `hang`, or the main thread
    /// of the plugin does not answer for [`MAIN_HANG`].
    fn hung(&mut self, hang: Duration) -> Option<String> {
        const REASON: &str = "The plugin stopped answering. Sounder stopped its process.";
        if self
            .state_copy
            .is_some_and(|(_, sent)| sent.elapsed() >= MAIN_HANG)
        {
            return Some(REASON.to_owned());
        }
        let block = self.shared.get();
        let done = block.done.load(Ordering::Acquire);
        let waiting = block.sent.load(Ordering::Acquire) > done;
        if !waiting || done != self.progress.0 {
            self.progress = (done, Instant::now());
            return None;
        }
        (self.progress.1.elapsed() >= hang).then(|| REASON.to_owned())
    }

    fn kill(&mut self) {
        // The process can be gone already: then both calls fail, which is fine.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    /// Wait until the child processed all sent blocks, at most `timeout`. For tests.
    pub(crate) fn wait_idle(&self, timeout: Duration) -> bool {
        let block = self.shared.get();
        let start = Instant::now();
        while block.done.load(Ordering::Acquire) < block.sent.load(Ordering::Acquire) {
            if start.elapsed() >= timeout {
                return false;
            }
            thread::sleep(Duration::from_micros(100));
        }
        true
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        if self.crashed.is_some() {
            return;
        }
        self.shared.get().quit.store(1, Ordering::Release);
        // No answer comes for `Quit`: the ID 0 is enough.
        let line = ron::to_string(&(0_u64, Request::Quit)).unwrap_or_default();
        // A broken pipe means that the child is gone already.
        let _ = writeln!(self.stdin, "{line}").and_then(|()| self.stdin.flush());
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(1) {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
        self.kill();
    }
}

/// One event that waits for the next block.
#[derive(Clone, Copy)]
struct PendingEvent {
    kind: u32,
    frame: u32,
    a: u32,
    b: u32,
}

/// The audio thread side of an isolated plugin: a [`Device`] and an [`Instrument`].
///
/// All buffers are made before the processor goes to the audio thread. The
/// process path does not allocate and does not wait.
pub struct RemoteProcessor {
    key: u64,
    role: Role,
    latency: u32,
    /// The number of blocks between the send of a block and the read of its result.
    lag: u64,
    position: usize,
    shared: Arc<SharedBlock>,
    input: [[f32; BLOCK_FRAMES]; 2],
    output: [[f32; BLOCK_FRAMES]; 2],
    events: Vec<PendingEvent>,
    held: [bool; 128],
    /// Tells if the instrument takes the audio input of its track.
    takes_input: bool,
    /// The last transport from the engine and the number of frames since then.
    transport: Option<(TransportInfo, u32)>,
    /// The transport at the first frame of the block.
    block_transport: Option<TransportInfo>,
    alive: Option<Arc<AtomicBool>>,
    /// The parameter values that the next blocks send after a graph swap.
    pending: PendingValues,
}

impl RemoteProcessor {
    /// Make the processor. `params` is the number of plugin parameters.
    fn new(
        key: u64,
        role: Role,
        shared: Arc<SharedBlock>,
        latency: u32,
        lag: u64,
        params: usize,
    ) -> Self {
        Self {
            key,
            role,
            latency,
            lag,
            position: 0,
            shared,
            input: [[0.0; BLOCK_FRAMES]; 2],
            output: [[0.0; BLOCK_FRAMES]; 2],
            events: Vec::with_capacity(MAX_EVENTS),
            held: [false; 128],
            takes_input: false,
            transport: None,
            block_transport: None,
            alive: None,
            pending: PendingValues::idle(params),
        }
    }

    /// Set the flag that tells the host when the processor is dropped.
    pub(crate) fn set_alive(&mut self, alive: Arc<AtomicBool>) {
        self.alive = Some(alive);
    }

    fn push(&mut self, kind: u32, a: u32, b: u32) {
        if self.events.len() < MAX_EVENTS {
            self.events.push(PendingEvent {
                kind,
                frame: self.position as u32,
                a,
                b,
            });
        }
    }

    fn step(&mut self, left: f32, right: f32) -> (f32, f32) {
        let position = self.position;
        if position == 0 {
            // The pending values first: the events of the block are newer.
            for (index, value) in self.pending.next_part() {
                if self.events.len() < MAX_EVENTS {
                    self.events.push(PendingEvent {
                        kind: EVENT_PARAM,
                        frame: 0,
                        a: index as u32,
                        b: value.to_bits(),
                    });
                }
            }
            self.block_transport = self
                .transport
                .as_ref()
                .map(|(info, since)| info.advanced(*since));
        }
        if let Some((_, since)) = &mut self.transport {
            *since += 1;
        }
        self.input[0][position] = left;
        self.input[1][position] = right;
        let out = (self.output[0][position], self.output[1][position]);
        self.position += 1;
        if self.position == BLOCK_FRAMES {
            self.position = 0;
            self.exchange();
        }
        out
    }

    /// Send this block to the child and read the result of the block `lag` blocks ago.
    fn exchange(&mut self) {
        let block = self.shared.get();
        let sent = block.sent.load(Ordering::Relaxed);
        if sent >= self.lag {
            let slot = &block.slots[((sent - self.lag) % SLOTS as u64) as usize];
            if slot.state.load(Ordering::Acquire) == DONE {
                for (side, output) in self.output.iter_mut().enumerate() {
                    for (sample, shared) in output.iter_mut().zip(&slot.output[side]) {
                        *sample = f32::from_bits(shared.load(Ordering::Relaxed));
                    }
                }
                slot.state.store(IDLE, Ordering::Release);
            } else {
                // A dropout: an effect plays its dry input of this block, an instrument silence.
                block.dropouts.fetch_add(1, Ordering::Relaxed);
                self.output = match self.role {
                    Role::Effect => self.input,
                    Role::Instrument => [[0.0; BLOCK_FRAMES]; 2],
                };
            }
        } else {
            self.output = [[0.0; BLOCK_FRAMES]; 2];
        }
        let slot = &block.slots[(sent % SLOTS as u64) as usize];
        if slot.state.load(Ordering::Acquire) == REQUEST {
            // The child is a whole ring late or gone: the events wait for the next block.
            return;
        }
        for (side, input) in self.input.iter().enumerate() {
            for (sample, shared) in input.iter().zip(&slot.input[side]) {
                shared.store(sample.to_bits(), Ordering::Relaxed);
            }
        }
        for (event, shared) in self.events.iter().zip(&slot.events) {
            shared.kind.store(event.kind, Ordering::Relaxed);
            shared.frame.store(event.frame, Ordering::Relaxed);
            shared.a.store(event.a, Ordering::Relaxed);
            shared.b.store(event.b, Ordering::Relaxed);
        }
        slot.event_count
            .store(self.events.len() as u32, Ordering::Relaxed);
        self.events.clear();
        match &self.block_transport {
            Some(info) => {
                let values = [
                    u64::from(info.playing),
                    info.tempo.to_bits(),
                    info.beats.to_bits(),
                    info.beats_per_frame.to_bits(),
                    u64::from(info.numerator),
                    u64::from(info.denominator),
                ];
                for (shared, value) in slot.transport.iter().zip(values) {
                    shared.store(value, Ordering::Relaxed);
                }
                slot.has_transport.store(1, Ordering::Relaxed);
            }
            None => slot.has_transport.store(0, Ordering::Relaxed),
        }
        slot.state.store(REQUEST, Ordering::Release);
        block.sent.store(sent + 1, Ordering::Release);
    }
}

/// Give the code of a control kind in an event.
fn control_code(kind: ControlKind) -> u32 {
    match kind {
        ControlKind::PitchBend => 0,
        ControlKind::Cc(controller) => 0x100 | u32::from(controller),
        ControlKind::ChannelPressure => 0x200,
        ControlKind::PolyPressure(pitch) => 0x300 | u32::from(pitch),
        ControlKind::NoteBend(pitch) => 0x400 | u32::from(pitch),
        ControlKind::NoteSlide(pitch) => 0x500 | u32::from(pitch),
    }
}

/// Give the control kind of an event code.
fn control_kind(code: u32) -> ControlKind {
    let low = (code & 0xff) as u8;
    match code >> 8 {
        1 => ControlKind::Cc(low),
        2 => ControlKind::ChannelPressure,
        3 => ControlKind::PolyPressure(low),
        4 => ControlKind::NoteBend(low),
        5 => ControlKind::NoteSlide(low),
        _ => ControlKind::PitchBend,
    }
}

impl Device for RemoteProcessor {
    fn set_param(&mut self, index: usize, value: f32) {
        self.pending.update(index, value);
        self.push(EVENT_PARAM, index as u32, value.to_bits());
    }

    fn set_params(&mut self, params: &[f32]) {
        if !self.pending.refill(params) {
            for (index, value) in params.iter().enumerate() {
                self.set_param(index, *value);
            }
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        match self.role {
            Role::Effect => self.step(left, right),
            Role::Instrument => {
                let (l, r) = self.step(0.0, 0.0);
                (left + l, right + r)
            }
        }
    }

    fn latency(&self) -> u32 {
        self.latency
    }

    fn set_transport(&mut self, transport: &TransportInfo) {
        self.transport = Some((*transport, 0));
    }

    fn reset(&mut self) {
        self.push(EVENT_RESET, 0, 0);
    }

    fn is_plugin(&self) -> bool {
        true
    }

    fn instance_key(&self) -> u64 {
        self.key
    }
}

impl Instrument for RemoteProcessor {
    fn note_on(&mut self, pitch: u8, velocity: u8) {
        self.held[usize::from(pitch.min(127))] = true;
        self.push(EVENT_NOTE_ON, u32::from(pitch), u32::from(velocity));
    }

    fn note_off(&mut self, pitch: u8) {
        self.note_off_velocity(pitch, 0);
    }

    fn note_off_velocity(&mut self, pitch: u8, velocity: u8) {
        self.held[usize::from(pitch.min(127))] = false;
        self.push(EVENT_NOTE_OFF, u32::from(pitch), u32::from(velocity));
    }

    fn release_all(&mut self) {
        for key in 0..128u8 {
            if self.held[usize::from(key)] {
                self.note_off(key);
            }
        }
    }

    fn next_frame(&mut self) -> (f32, f32) {
        self.step(0.0, 0.0)
    }

    fn takes_audio_input(&self) -> bool {
        self.takes_input
    }

    fn next_frame_input(&mut self, input: (f32, f32)) -> (f32, f32) {
        self.step(input.0, input.1)
    }

    fn control(&mut self, kind: ControlKind, value: u16) {
        self.push(EVENT_CONTROL, control_code(kind), u32::from(value));
    }
}

impl Drop for RemoteProcessor {
    fn drop(&mut self) {
        if let Some(alive) = &self.alive {
            alive.store(false, Ordering::Release);
        }
    }
}

/// Wait at most `timeout` for the answer to request `id`.
///
/// An answer to an older request came after the timeout of that request:
/// it goes to `other`, so each request gets its own answer.
fn wait_reply(
    replies: &mpsc::Receiver<(u64, Reply)>,
    id: u64,
    timeout: Duration,
    mut other: impl FnMut(u64, Reply),
) -> Result<Reply, PluginError> {
    let end = Instant::now() + timeout;
    loop {
        let left = end.saturating_duration_since(Instant::now());
        match replies.recv_timeout(left) {
            Ok((answer, reply)) if answer == id => return Ok(reply),
            Ok((answer, reply)) => other(answer, reply),
            Err(_) => return Err(no_answer()),
        }
    }
}

fn no_answer() -> PluginError {
    PluginError::Load("the plugin process does not answer".into())
}

// --- The plugin process ---

/// Run the plugin process: `sounder --plugin-host <FILE>`.
///
/// The process reads [`Request`]s from its standard input and writes
/// [`Reply`]s to its standard output, each with the ID of the request. It stops at [`Request::Quit`] or at the
/// end of the input.
///
/// # Errors
///
/// Gives an error if the shared memory file does not open.
pub fn run_child(path: &Path) -> Result<(), String> {
    crate::window::prepare_plugin_process();
    let shared = Arc::new(SharedBlock::open(path).map_err(|e| e.to_string())?);
    let (tx, requests) = mpsc::channel();
    thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if let Ok(request) = ron::from_str::<(u64, Request)>(&line)
                && tx.send(request).is_err()
            {
                break;
            }
        }
        // Sounder is gone. A plugin that hangs must not stay alone.
        drop(tx);
        thread::sleep(CHILD_STOP_TIME);
        std::process::exit(1);
    });
    let mut child = ChildHost {
        host: None,
        owner: Owner::Device(DeviceId(0)),
        audio: None,
        shared,
        window_open: false,
    };
    loop {
        let wait = if child.window_open {
            CHILD_WINDOW_POLL
        } else {
            CHILD_MAIN_POLL
        };
        let request = requests.recv_timeout(wait);
        if !crate::window::with_pool(|| child.turn(request)) {
            break;
        }
    }
    child.stop();
    Ok(())
}

/// Write one reply line to the standard output: the answer to request `id`,
/// or a message with the ID 0.
fn send(id: u64, reply: &Reply) {
    let Ok(line) = ron::to_string(&(id, reply)) else {
        return;
    };
    let mut out = std::io::stdout().lock();
    // Sounder is gone if the output is closed: the input then closes too.
    let _ = writeln!(out, "{line}").and_then(|()| out.flush());
}

/// The state of the plugin process.
struct ChildHost {
    host: Option<PluginHost>,
    owner: Owner,
    audio: Option<thread::JoinHandle<()>>,
    shared: Arc<SharedBlock>,
    /// Tells if the window of the plugin is open, as Sounder knows it.
    window_open: bool,
}

impl ChildHost {
    /// Do one turn of the main thread: the `request` of Sounder and the regular work. Give
    /// `false` at the end of the process.
    fn turn(&mut self, request: Result<(u64, Request), mpsc::RecvTimeoutError>) -> bool {
        match request {
            Ok((_, Request::Quit)) | Err(mpsc::RecvTimeoutError::Disconnected) => return false,
            Ok((_, Request::FindWindow(desktop))) => {
                if let Some(host) = &mut self.host {
                    host.set_desktop(Some(desktop));
                    let exists = host.has_window(self.owner);
                    send(0, &Reply::Window(WindowMessage::Exists(exists)));
                }
            }
            Ok((_, Request::OpenWindow(window))) => {
                if let Err(error) = self.open_window(&window) {
                    send(0, &Reply::Window(WindowMessage::Failed(error.to_string())));
                }
            }
            Ok((_, Request::CloseWindow)) => {
                if let Some(host) = &mut self.host {
                    host.close_window(self.owner);
                }
            }
            Ok((id, request)) => {
                let reply = self.handle(request);
                send(id, &reply);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        crate::window::pump_messages();
        if let Some(host) = &mut self.host {
            let step = encode_step(host.live_step(self.owner));
            self.shared.get().live_step.store(step, Ordering::Relaxed);
            let (changes, restarts) = host.poll();
            for change in changes {
                send(0, &Reply::Change(change.change));
            }
            // Sounder stops this process and starts a new one with the state.
            if !restarts.is_empty() {
                send(0, &Reply::Restart);
            }
            if host.take_space() {
                send(0, &Reply::Window(WindowMessage::Space));
            }
            let open = host.window_open(self.owner);
            if open != self.window_open {
                self.window_open = open;
                send(
                    0,
                    &Reply::Window(if open {
                        WindowMessage::Opened
                    } else {
                        WindowMessage::Closed(host.window_place(self.owner))
                    }),
                );
            }
        }
        true
    }
    fn handle(&mut self, request: Request) -> Reply {
        match request {
            Request::Start(start) => self.start(*start),
            Request::SaveState(base) => {
                Reply::State(self.host.as_mut().and_then(|host| match base {
                    Some(base) => host.base_state(self.owner, &base),
                    None => host.live_state(self.owner),
                }))
            }
            Request::LoadState(state) => match &mut self.host {
                Some(host) => match host.load_preset_state(self.owner, &state) {
                    Ok(values) => Reply::Values(values),
                    Err(error) => Reply::Failed(error.to_string()),
                },
                None => Reply::Failed("the plugin does not run".into()),
            },
            Request::FindWindow(_)
            | Request::OpenWindow(_)
            | Request::CloseWindow
            | Request::Quit => Reply::Done,
        }
    }

    /// Open the window of the plugin in this process.
    fn open_window(&mut self, window: &OpenWindow) -> Result<(), PluginError> {
        let host = self
            .host
            .as_mut()
            .ok_or_else(|| PluginError::Window("the plugin does not run".into()))?;
        host.set_desktop(Some(window.desktop.clone()));
        host.set_window_place(self.owner, window.place);
        host.open_window(self.owner, &window.title)
    }

    fn start(&mut self, start: StartPlugin) -> Reply {
        let StartPlugin {
            info,
            plugin,
            params,
            sample_rate,
            instrument,
        } = start;
        if self.host.is_some() {
            return Reply::Failed("the plugin runs already".into());
        }
        let (role, owner) = if instrument {
            (Role::Instrument, Owner::Instrument(TrackId(0)))
        } else {
            (Role::Effect, Owner::Device(DeviceId(0)))
        };
        let mut host = PluginHost::new(Catalog::from_plugins(vec![info]));
        let processor = match host.start_local(owner, &plugin, &params, sample_rate, role) {
            Ok(processor) => processor,
            Err(error) => return Reply::Failed(error.to_string()),
        };
        let started = StartedPlugin {
            latency: processor.latency() + BLOCK_FRAMES as u32,
            window: host.has_window(owner),
            input: processor.takes_audio_input(),
            params: host.take_param_updates().pop().map(|(_, params)| params),
        };
        let shared = Arc::clone(&self.shared);
        self.audio = Some(thread::spawn(move || serve(processor, &shared)));
        self.host = Some(host);
        self.owner = owner;
        Reply::Started(Box::new(started))
    }

    /// Stop the audio thread, then deactivate and free the plugin.
    fn stop(&mut self) {
        self.shared.get().quit.store(1, Ordering::Release);
        if let Some(audio) = self.audio.take() {
            // A panic in the audio thread is a plugin crash: the process stops anyway.
            let _ = audio.join();
        }
        if let Some(host) = &mut self.host {
            host.retire_all();
            host.collect(&[]);
        }
    }
}

/// The audio thread of the plugin process: process the requested slots in order.
fn serve(mut processor: PluginProcessor, shared: &SharedBlock) {
    sounder_core::denormal::flush_denormals();
    let block = shared.get();
    let mut input = [[0.0f32; BLOCK_FRAMES]; 2];
    let mut output = [[0.0f32; BLOCK_FRAMES]; 2];
    let mut next = 0u64;
    let mut spins: u32 = 0;
    while block.quit.load(Ordering::Acquire) == 0 {
        let slot = &block.slots[(next % SLOTS as u64) as usize];
        if slot.state.load(Ordering::Acquire) != REQUEST {
            spins = spins.saturating_add(1);
            match child_pause(spins) {
                Some(pause) => thread::sleep(pause),
                None => std::hint::spin_loop(),
            }
            continue;
        }
        spins = 0;
        for (side, input) in input.iter_mut().enumerate() {
            for (sample, shared) in input.iter_mut().zip(&slot.input[side]) {
                *sample = f32::from_bits(shared.load(Ordering::Relaxed));
            }
        }
        // The start values first: the events of the block are newer.
        processor.send_start_values();
        let count = (slot.event_count.load(Ordering::Relaxed) as usize).min(MAX_EVENTS);
        for event in &slot.events[..count] {
            let frame = event.frame.load(Ordering::Relaxed) as usize;
            let a = event.a.load(Ordering::Relaxed);
            let b = event.b.load(Ordering::Relaxed);
            processor.set_event_frame(frame);
            match event.kind.load(Ordering::Relaxed) {
                EVENT_PARAM => processor.set_param(a as usize, f32::from_bits(b)),
                EVENT_NOTE_ON => processor.note_on(a as u8, b as u8),
                EVENT_NOTE_OFF => processor.note_off_velocity(a as u8, b.min(127) as u8),
                EVENT_CONTROL => processor.control(control_kind(a), b as u16),
                EVENT_RESET => Device::reset(&mut processor),
                _ => {}
            }
        }
        let transport = (slot.has_transport.load(Ordering::Relaxed) == 1).then(|| {
            let value = |i: usize| slot.transport[i].load(Ordering::Relaxed);
            TransportInfo {
                playing: value(0) != 0,
                tempo: f64::from_bits(value(1)),
                beats: f64::from_bits(value(2)),
                beats_per_frame: f64::from_bits(value(3)),
                numerator: value(4) as u16,
                denominator: value(5) as u16,
                // The plugin formats have no bar origin.
                ..TransportInfo::default()
            }
        });
        let [left, right] = &mut output;
        processor.run_whole_block(
            [&input[0], &input[1]],
            [left.as_mut_slice(), right.as_mut_slice()],
            transport.as_ref(),
        );
        for (side, output) in output.iter().enumerate() {
            for (sample, shared) in output.iter().zip(&slot.output[side]) {
                shared.store(sample.to_bits(), Ordering::Relaxed);
            }
        }
        slot.state.store(DONE, Ordering::Release);
        next += 1;
        block.done.store(next, Ordering::Release);
    }
}

/// Give the pause of the child after `spins` checks without a new block:
/// none (a spin) at first, then short sleeps, then long sleeps when the audio
/// stopped. A wake-up each 50 µs costs CPU while nothing plays.
fn child_pause(spins: u32) -> Option<Duration> {
    if spins < CHILD_SPINS {
        None
    } else if spins < CHILD_SPINS + CHILD_SHORT_SLEEPS {
        Some(CHILD_POLL)
    } else {
        Some(CHILD_IDLE_POLL)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn child_sleeps_longer_when_no_block_comes() {
        assert_eq!(child_pause(1), None);
        assert_eq!(child_pause(CHILD_SPINS), Some(CHILD_POLL));
        assert_eq!(
            child_pause(CHILD_SPINS + CHILD_SHORT_SLEEPS),
            Some(CHILD_IDLE_POLL)
        );
        assert_eq!(child_pause(u32::MAX), Some(CHILD_IDLE_POLL));
    }

    #[test]
    fn lag_covers_one_callback_and_one_block() {
        assert_eq!(lag_blocks(64), 2);
        assert_eq!(lag_blocks(512), 9);
        assert_eq!(lag_blocks(500), 9);
        assert_eq!(lag_blocks(1), 2);
        assert_eq!(lag_blocks(1 << 20), SLOTS as u32 - 1);
    }

    #[test]
    fn control_codes_round_trip() {
        for kind in [
            ControlKind::PitchBend,
            ControlKind::Cc(74),
            ControlKind::ChannelPressure,
            ControlKind::PolyPressure(60),
            ControlKind::NoteBend(61),
            ControlKind::NoteSlide(62),
        ] {
            assert_eq!(control_kind(control_code(kind)), kind);
        }
    }

    #[test]
    fn a_late_reply_is_skipped() {
        // The answer to request 1 comes after its timeout. Request 2 must get
        // its own answer, not the late one.
        let (tx, rx) = mpsc::channel();
        tx.send((1, Reply::State(Some(vec![1])))).unwrap();
        tx.send((2, Reply::Done)).unwrap();
        let mut late = Vec::new();
        let mut other = |id, _| late.push(id);
        let reply = wait_reply(&rx, 2, Duration::from_millis(100), &mut other).unwrap();
        assert!(matches!(reply, Reply::Done), "{reply:?}");
        assert!(wait_reply(&rx, 3, Duration::from_millis(10), &mut other).is_err());
        // The late answer is not lost: a state copy can use it.
        assert_eq!(late, [1]);
    }

    #[test]
    fn requests_are_one_line_of_text() {
        let line = ron::to_string(&(7_u64, Request::LoadState(vec![1, 2, 3]))).unwrap();
        assert!(!line.contains('\n'));
        assert!(matches!(
            ron::from_str::<(u64, Request)>(&line).unwrap(),
            (7, Request::LoadState(bytes)) if bytes == [1, 2, 3]
        ));
    }

    #[test]
    fn shared_block_starts_idle_and_removes_its_file() {
        let dir = sounder_test_dir::TestDir::new("block");
        let path = dir.join("block.shm");
        let shared = SharedBlock::create(&path).unwrap();
        let other = SharedBlock::open(&path).unwrap();
        assert_eq!(shared.get().slots[0].state.load(Ordering::Acquire), IDLE);
        shared.get().done.store(7, Ordering::Release);
        assert_eq!(other.get().done.load(Ordering::Acquire), 7);
        drop(other);
        drop(shared);
        assert!(!path.exists());
    }
}
