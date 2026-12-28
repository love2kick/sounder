//! The plugin process: its main thread answers the requests of Sounder and owns the plugin, its
//! audio thread processes the slots of the shared memory.

use std::io::{BufRead, Write};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use sounder_dsp::{Device, Instrument};
use sounder_model::{DeviceId, TrackId};
use sounder_synths::live_step::encode_step;

use super::protocol::{OpenWindow, Reply, Request, StartPlugin, StartedPlugin, WindowMessage};
use super::shared_block::{
    DONE, EVENT_CONTROL, EVENT_NOTE_OFF, EVENT_NOTE_ON, EVENT_PARAM, EVENT_RESET, MAX_EVENTS,
    REQUEST, SharedBlock, Slot, control_kind, read_samples, write_samples,
};
use crate::PluginError;
use crate::catalog::Catalog;
use crate::host::{Owner, PluginHost, StartRequest};
use crate::processor::{BLOCK_FRAMES, PluginProcessor, Role};

/// The time between two polls of the main thread of the child.
const CHILD_MAIN_POLL: Duration = Duration::from_millis(10);

/// The time between two polls while the window of the plugin is open.
const CHILD_WINDOW_POLL: Duration = Duration::from_millis(4);

/// The time that the child has to stop after Sounder is gone.
const CHILD_STOP_TIME: Duration = Duration::from_secs(3);

/// The child polls for a new block this often after a short spin.
pub(super) const CHILD_POLL: Duration = Duration::from_micros(50);

/// The number of spins of the child before it sleeps.
pub(super) const CHILD_SPINS: u32 = 2_000;

/// The number of short sleeps (about 10 ms) before the child sleeps longer.
pub(super) const CHILD_SHORT_SLEEPS: u32 = 200;

/// The sleep of the child when no block came for a while (the audio stopped).
pub(super) const CHILD_IDLE_POLL: Duration = Duration::from_millis(1);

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
            Ok((id, request)) => {
                if let Some(reply) = self.answer(request) {
                    // The news of the window are messages, not answers.
                    let id = if matches!(reply, Reply::Window(_)) {
                        0
                    } else {
                        id
                    };
                    send(id, &reply);
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        crate::window::pump_messages();
        self.report();
        true
    }

    /// Do `request`. Give the reply, if there is one now.
    fn answer(&mut self, request: Request) -> Option<Reply> {
        match request {
            Request::Start(start) => Some(self.start(*start)),
            Request::SaveState(base) => {
                Some(Reply::State(self.host.as_mut().and_then(
                    |host| match base {
                        Some(base) => host.base_state(self.owner, &base),
                        None => host.live_state(self.owner),
                    },
                )))
            }
            Request::LoadState(state) => Some(self.load_state(&state)),
            Request::FindWindow(desktop) => {
                let host = self.host.as_mut()?;
                host.set_desktop(Some(desktop));
                let exists = host.has_window(self.owner);
                Some(Reply::Window(WindowMessage::Exists(exists)))
            }
            Request::OpenWindow(window) => {
                let error = self.open_window(&window).err()?;
                Some(Reply::Window(WindowMessage::Failed(error.to_string())))
            }
            Request::CloseWindow => {
                self.host.as_mut()?.close_window(self.owner);
                None
            }
            // The end of the process: see `turn`.
            Request::Quit => None,
        }
    }

    /// Do the regular work of the plugin and tell Sounder its news.
    fn report(&mut self) {
        let Some(host) = &mut self.host else {
            return;
        };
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
            let news = if open {
                WindowMessage::Opened
            } else {
                WindowMessage::Closed(host.window_place(self.owner))
            };
            send(0, &Reply::Window(news));
        }
    }

    fn load_state(&mut self, state: &[u8]) -> Reply {
        let Some(host) = &mut self.host else {
            return Reply::Failed("the plugin does not run".into());
        };
        match host.load_preset_state(self.owner, state) {
            Ok(values) => Reply::Values(values),
            Err(error) => Reply::Failed(error.to_string()),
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
        let request = StartRequest {
            owner,
            plugin: &plugin,
            params: &params,
            sample_rate,
            role,
        };
        let processor = match host.start_local(&request) {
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
        let slot = block.slot(next);
        if slot.state.load(Ordering::Acquire) != REQUEST {
            spins = spins.saturating_add(1);
            match child_pause(spins) {
                Some(pause) => thread::sleep(pause),
                None => std::hint::spin_loop(),
            }
            continue;
        }
        spins = 0;
        read_samples(&slot.input, &mut input);
        // The start values first: the events of the block are newer.
        processor.send_start_values();
        send_events(&mut processor, slot);
        let [left, right] = &mut output;
        processor.run_whole_block(
            [&input[0], &input[1]],
            [left.as_mut_slice(), right.as_mut_slice()],
            slot.transport().as_ref(),
        );
        write_samples(&output, &slot.output);
        slot.state.store(DONE, Ordering::Release);
        next += 1;
        block.done.store(next, Ordering::Release);
    }
}

/// Give the plugin the events of `slot`.
fn send_events(processor: &mut PluginProcessor, slot: &Slot) {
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
            EVENT_RESET => Device::reset(processor),
            _ => {}
        }
    }
}

/// Give the pause of the child after `spins` checks without a new block:
/// none (a spin) at first, then short sleeps, then long sleeps when the audio
/// stopped. A wake-up each 50 µs costs CPU while nothing plays.
pub(super) fn child_pause(spins: u32) -> Option<Duration> {
    if spins < CHILD_SPINS {
        None
    } else if spins < CHILD_SPINS + CHILD_SHORT_SLEEPS {
        Some(CHILD_POLL)
    } else {
        Some(CHILD_IDLE_POLL)
    }
}
