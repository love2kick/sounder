//! The UI thread side of a plugin process: its start, its requests, its news and its end.

#[cfg(unix)]
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use sounder_model::PluginParam;
use sounder_synths::live_step::decode_step;

use super::PLUGIN_HOST_FLAG;
use super::processor::RemoteProcessor;
use super::protocol::{OpenWindow, Reply, Request, StartPlugin, WindowMessage};
use super::shared_block::SharedBlock;
use crate::PluginError;
use crate::processor::{BLOCK_FRAMES, ParamChange, Role};
use crate::window::{Desktop, WindowRequest};

/// The longest time for the start of a plugin in the child.
const START_TIMEOUT: Duration = Duration::from_secs(10);

/// The longest time for other requests to the child.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(2);

/// The longest time for an answer of the main thread of the child before
/// Sounder stops it as hung. The start of a large window can take seconds.
const MAIN_HANG: Duration = Duration::from_secs(20);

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

/// Wait at most `timeout` for the answer to request `id`.
///
/// An answer to an older request came after the timeout of that request:
/// it goes to `other`, so each request gets its own answer.
pub(super) fn wait_reply(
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
