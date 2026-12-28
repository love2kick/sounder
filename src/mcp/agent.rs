//! The tools on the thread that owns the controller.
//!
//! [`Agent::handle`] runs one tool call: it reads the input, makes the same
//! controller calls as the window and the console, and sends the answer. The
//! changes of one call become one undo step with the name "Agent: <tool>".
//! A render runs in a worker thread and answers later.

pub(super) mod catalog;
mod console;
mod log;
mod worker;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Instant;

use serde_json::{Map, Value, json};
use sounder_engine::{DeviceId, TrackId};

use super::args::{NoArgs, clip_ref, input, param_owner};
use super::companion::Companion;
use super::ears::request::check_render_length;
use super::paths::Roots;
use super::tools::automation::{automation_read, automation_write, modulation_set};
use super::tools::checks::PatternArgs;
use super::tools::clip_edits::{clip_groove, clip_stretch, clip_warp};
use super::tools::clips::{ClipArgs, clip_create, notes_read, notes_write};
use super::tools::console::ConsoleArgs;
use super::tools::devices::DeviceArgs;
use super::tools::note_tools::{notes_generate, notes_transform, scale_set};
use super::tools::params::{ParamsArgs, param_set, params_read};
use super::tools::plugins::plugin_restart;
use super::tools::presets::{PresetArgs, preset_info};
use super::tools::project::{PathArgs, transport};
use super::tools::project_info::project_info;
use super::tools::scenes::{StopArgs, launch, scene_set};
use super::tools::sections::{
    scenes_to_arrangement, section_delete, section_duplicate, section_move, section_to_scene,
};
use super::tools::sources::{chain_instrument, sampler_warp, track_input};
use super::tools::synths::{SynthWriteArgs, WavetableArgs};
use super::tools::tasks::{ContextArgs, TaskArgs, TaskDoneArgs, TaskNextArgs, TaskProgressArgs};
use super::tools::text_notes::text_notes;
use super::tools::tracks::{
    BounceRangeArgs, TrackArgs, TrackPresetLoadArgs, TrackPresetSaveArgs, new_track_answer,
    track_add, track_set,
};
use super::{Answer, Call, ears, music, synth};
use crate::browser::{self, Catalog};
use crate::controller::{Controller, Notice};
use crate::project_io::{ExportContent, ExportRange};
use console::is_console_export;
pub use log::LogLine;
use log::messages;
use worker::{WORKER_TOOLS, lower_this_thread};

/// The answer when an agent wants the transport while the person plays.
pub const PERSON_PLAYS: &str = "The person plays or records now: an agent does not take the \
    transport then. Wait for the stop, or ask the person.";

/// The tools that only the window can answer.
pub const WINDOW_TOOLS: [&str; 5] = ["screenshot", "ui_find", "ui_click", "ui_drag", "ui_key"];

/// The time after the last call in which an agent counts as connected, in seconds.
const CONNECTED_SECONDS: u64 = 120;

/// The message to an agent while the user pauses it.
pub const PAUSED: &str = "The user paused the agent in Sounder. Do not call more tools. \
Wait until the user tells you to go on.";

/// What [`Agent::handle`] did with a call.
#[derive(Debug)]
pub struct Handled {
    /// The messages of Sounder during the call. The window shows them too.
    pub notices: Vec<Notice>,
    /// A call that only the window can answer (see [`WINDOW_TOOLS`]), or `None`.
    pub window_call: Option<Call>,
}

/// The state of the tools on the controller thread.
pub struct Agent {
    roots: Roots,
    log: VecDeque<LogLine>,
    /// The number of tool calls since the start. The log keeps only the last ones.
    calls: usize,
    last_call: Option<Instant>,
    pub(super) catalog: Option<Catalog>,
    /// The agent program from the last call, or `None`.
    client: Option<String>,
    /// Tells if the user blocks new tool calls.
    paused: bool,
    /// Tells if a person can play in the window: then the agent does not
    /// take the transport while the person plays.
    person: bool,
    /// The number of agent renders that run now.
    rendering: Arc<AtomicUsize>,
    /// The tasks of the person for the agent (companion mode).
    companion: Companion,
}

impl Agent {
    /// Make the agent state. `roots` gives the allowed folders.
    pub fn new(roots: Roots) -> Self {
        Self {
            roots,
            log: VecDeque::new(),
            calls: 0,
            last_call: None,
            catalog: None,
            client: None,
            paused: false,
            person: true,
            rendering: Arc::new(AtomicUsize::new(0)),
            companion: Companion::default(),
        }
    }

    /// The tasks of the person for the agent.
    pub fn companion(&self) -> &Companion {
        &self.companion
    }

    /// The tasks of the person for the agent, to change.
    pub fn companion_mut(&mut self) -> &mut Companion {
        &mut self.companion
    }

    /// Answer the `task_next` calls that wait. Call it often (each frame).
    pub fn tick(&mut self, controller: &Controller) {
        self.companion.tick(controller);
    }

    /// Tell the agent that no person works in a window (`--mcp`): the agent
    /// can take the transport at any time.
    pub fn without_person(mut self) -> Self {
        self.person = false;
        self
    }

    /// The number of agent renders that run now.
    pub fn renders_running(&self) -> usize {
        self.rendering.load(Ordering::Relaxed)
    }

    /// Set the folders that the user allows.
    pub fn set_allowed(&mut self, allowed: Vec<PathBuf>) {
        self.roots.allowed = allowed;
        self.catalog = None;
    }

    /// The last tool calls, the oldest first.
    pub fn log(&self) -> impl Iterator<Item = &LogLine> {
        self.log.iter()
    }

    /// The number of tool calls since the start.
    pub fn calls(&self) -> usize {
        self.calls
    }

    /// The name of the agent program from the MCP handshake, or `None`.
    pub fn client(&self) -> Option<&str> {
        self.client.as_deref()
    }

    /// Tell if the user blocks new tool calls.
    pub fn paused(&self) -> bool {
        self.paused
    }

    /// Block new tool calls (`true`) or allow them again. A blocked call gets
    /// the answer [`PAUSED`].
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// The time of the last tool call, or `None`.
    pub fn last_call(&self) -> Option<Instant> {
        self.last_call
    }

    /// Tell if an agent called a tool in the last two minutes.
    pub fn connected(&self) -> bool {
        self.last_call
            .is_some_and(|at| at.elapsed().as_secs() < CONNECTED_SECONDS)
    }

    /// Run one tool call and send its answer, or give it back for the window.
    pub fn handle(&mut self, controller: &mut Controller, call: Call) -> Handled {
        self.last_call = Some(Instant::now());
        if call.client.is_some() {
            self.client.clone_from(&call.client);
        }
        if self.paused {
            self.add_log(&call.tool, Err("paused".into()), None);
            // The agent is gone if the receiver is gone: no answer is needed.
            let _ = call.reply.send(Answer::Error(PAUSED.into()));
            return Handled {
                notices: Vec::new(),
                window_call: None,
            };
        }
        if WINDOW_TOOLS.contains(&call.tool.as_str()) {
            self.add_log(&call.tool, Ok(()), None);
            return Handled {
                notices: Vec::new(),
                window_call: Some(call),
            };
        }
        if call.tool == "task_next" {
            let wait = input::<TaskNextArgs>(call.args)
                .map(|a| a.wait_seconds.unwrap_or(20.0))
                .unwrap_or(20.0);
            self.add_log("task_next", Ok(()), None);
            // The answer comes now or when the person asks a task.
            self.companion.task_next(controller, wait, call.reply);
            return Handled {
                notices: Vec::new(),
                window_call: None,
            };
        }
        // An agent reads and changes the song, not the sound that a person tries. The
        // candidates and the text notes are not in the song: a compare of the person goes on.
        if !matches!(call.tool.as_str(), "candidates" | "notes") {
            controller.stop_try();
        }
        let guard = match self.companion.before_call(controller, &call.tool) {
            Ok(guard) => guard,
            Err(message) => {
                self.add_log(&call.tool, Err(message.clone()), None);
                // The agent is gone if the receiver is gone: no answer is needed.
                let _ = call.reply.send(Answer::Error(message));
                return Handled {
                    notices: Vec::new(),
                    window_call: None,
                };
            }
        };
        let depth = controller.history_depth();
        let mark = controller.history_mark();
        let prints = controller.begin_agent_edit();
        let Call {
            tool,
            args,
            reply,
            progress,
            ..
        } = call;
        let result = if WORKER_TOOLS.contains(&tool.as_str()) || is_console_export(&tool, &args) {
            // The renders and the analyses answer from a worker thread.
            match self.worker_task(controller, &tool, args, progress) {
                Ok(task) => {
                    controller.end_agent_edit(&prints);
                    let rendering = Arc::clone(&self.rendering);
                    rendering.fetch_add(1, Ordering::Relaxed);
                    let pictures = ears::picture_folder(controller);
                    let name = tool.clone();
                    thread::spawn(move || {
                        // An agent render must not slow the playback of the person.
                        lower_this_thread();
                        let answer = ears::finish(task(), &pictures).in_envelope(&name, &[]);
                        rendering.fetch_sub(1, Ordering::Relaxed);
                        // The agent is gone if the receiver is gone: no answer is needed.
                        let _ = reply.send(answer);
                    });
                    self.add_log(&tool, Ok(()), None);
                    return Handled {
                        notices: controller.take_notices(),
                        window_call: None,
                    };
                }
                Err(message) => Err(message),
            }
        } else if self.person && takes_transport(&tool, &args) && controller.person_has_transport()
        {
            Err(PERSON_PLAYS.to_owned())
        } else {
            self.run(controller, &tool, args)
        };
        controller.end_agent_edit(&prints);
        controller.squash_history(depth, &format!("Agent: {tool}"));
        let result = match result {
            Ok(value) => self
                .companion
                .after_call(controller, &guard, &prints, &tool)
                .map(|()| {
                    self.companion.note_synth_change(&tool, &value);
                    value
                }),
            Err(message) => Err(message),
        };
        let notices = controller.take_notices();
        let changed = (controller.history_depth() > depth).then_some(mark);
        self.add_log(
            &tool,
            result.as_ref().map(|_| ()).map_err(Clone::clone),
            changed,
        );
        let answer = match result {
            Ok(value) => Answer::Json(super::envelope(&tool, value, &messages(&notices))),
            Err(message) => Answer::Error(message),
        };
        // The agent is gone if the receiver is gone: no answer is needed.
        let _ = reply.send(answer);
        Handled {
            notices,
            window_call: None,
        }
    }

    /// Run a tool that answers at once.
    fn run(
        &mut self,
        c: &mut Controller,
        tool: &str,
        args: Map<String, Value>,
    ) -> Result<Value, String> {
        match tool {
            "project_info" => Ok(project_info(c)),
            "context_read" => self.companion.context(c, input::<ContextArgs>(args)?.task),
            "task_list" => {
                let tasks = self.companion.list();
                let count = tasks.as_array().map_or(0, Vec::len);
                Ok(json!({ "summary": format!("{count} tasks."), "tasks": tasks }))
            }
            "task_progress" => {
                let args: TaskProgressArgs = input(args)?;
                self.companion.progress(args.task, &args.text)
            }
            "task_done" => {
                let args: TaskDoneArgs = input(args)?;
                self.companion.done(
                    c,
                    args.task,
                    &args.report,
                    args.numbers.unwrap_or_default(),
                    &args.pictures.unwrap_or_default(),
                )
            }
            "proposal_begin" => self
                .companion
                .proposal_begin(c, input::<TaskArgs>(args)?.task),
            "proposal_commit" => self
                .companion
                .proposal_commit(input::<TaskArgs>(args)?.task),
            "proposal_drop" => self
                .companion
                .proposal_drop(c, input::<TaskArgs>(args)?.task),
            "project_new" => {
                input::<NoArgs>(args)?;
                c.new_project();
                Ok(json!("A new empty project is open."))
            }
            "project_open" => {
                let path = self.path(c, &input::<PathArgs>(args)?.path)?;
                c.open_project(&path)?;
                Ok(project_info(c))
            }
            "project_save" => self.save(c, input(args)?),
            "undo" => {
                input::<NoArgs>(args)?;
                c.undo().map(|label| json!(format!("Undo: {label}")))
            }
            "redo" => {
                input::<NoArgs>(args)?;
                c.redo().map(|label| json!(format!("Redo: {label}")))
            }
            "transport" => transport(c, input(args)?),
            "track_add" => track_add(c, input(args)?),
            "track_preset_save" => {
                let args: TrackPresetSaveArgs = input(args)?;
                let path = c.save_track_preset(TrackId(args.track), &args.name)?;
                Ok(json!({ "key": browser::BrowserItem::Track(path).key() }))
            }
            "track_preset_load" => {
                let args: TrackPresetLoadArgs = input(args)?;
                // An agent can save a preset and load it at once.
                self.catalog = None;
                let path = match self.catalog(c).find(&args.key).map(|e| &e.item) {
                    Some(browser::BrowserItem::Track(path)) => path.clone(),
                    _ => {
                        return Err(format!(
                            "`{}` is not a track preset. Use browser_search with the category \
                             tracks.",
                            args.key
                        ));
                    }
                };
                let id = c.add_track_preset(&path, args.after.map(TrackId))?;
                Ok(new_track_answer(c, id))
            }
            "track_remove" => {
                c.remove_track(TrackId(input::<TrackArgs>(args)?.track))?;
                Ok(json!("The track is removed."))
            }
            "track_set" => track_set(c, input(args)?),
            "track_freeze" | "track_flatten" | "track_bounce" => {
                let track = TrackId(input::<TrackArgs>(args)?.track);
                let mode = match tool {
                    "track_freeze" => crate::controller::RenderMode::Freeze,
                    "track_flatten" => crate::controller::RenderMode::Flatten,
                    _ => crate::controller::RenderMode::Bounce,
                };
                c.render_track(track, mode)?;
                Ok(json!(
                    "The render runs in the background. Read `rendering` in project_info: \
                     the track is ready when it is false."
                ))
            }
            "bounce_range" => {
                let args: BounceRangeArgs = input(args)?;
                let tracks: Vec<TrackId> = args.tracks.iter().map(|t| TrackId(*t)).collect();
                let range = ExportRange::parse(&args.range)
                    .filter(|r| *r != ExportRange::Arrangement)
                    .ok_or("The range is bars, for example `5-8`, or `loop`.")?;
                let (in_place, tail) = (args.in_place.unwrap_or(false), args.tail.unwrap_or(true));
                check_render_length(c, range, ExportContent::Mix, 0.0)?;
                let count = c.bounce_export_range(&tracks, range, in_place, tail)?;
                Ok(json!(format!(
                    "The bounce runs in the background (tracks: {count}). Read `rendering` in \
                     project_info: the audio is ready when it is false."
                )))
            }
            "freeze_all" => {
                input::<NoArgs>(args)?;
                let count = c.freeze_all_midi()?;
                Ok(json!(format!(
                    "The freeze of {count} MIDI tracks runs in the background. Read `rendering` \
                     in project_info: the tracks are ready when it is false."
                )))
            }
            "track_unfreeze" => {
                c.unfreeze(TrackId(input::<TrackArgs>(args)?.track))?;
                Ok(json!("The track has its instrument again."))
            }
            "clip_create" => clip_create(c, input(args)?),
            "notes_read" => {
                let ClipArgs { clip, track, scene } = input(args)?;
                notes_read(c, clip_ref(c, clip, track, scene)?)
            }
            "notes_write" => notes_write(c, input(args)?),
            "launch" => launch(c, input(args)?),
            "stop_clips" => {
                c.stop_clips(input::<StopArgs>(args)?.track.map(TrackId));
                Ok(json!("The clips stop at the next grid step."))
            }
            "browser_search" => self.browser_search(c, input(args)?),
            "candidates" => self.candidates(c, &input(args)?),
            "notes" => text_notes(c, &input(args)?),
            "device_add" => self.device_add(c, input(args)?),
            "device_remove" => {
                c.remove_device(DeviceId(input::<DeviceArgs>(args)?.device))?;
                Ok(json!("The device is removed."))
            }
            "device_bypass" => {
                let DeviceArgs { device, bypass } = input(args)?;
                c.set_device_bypass(DeviceId(device), bypass.unwrap_or(true))?;
                Ok(json!("Done."))
            }
            "params_read" => {
                let ParamsArgs { device, track } = input(args)?;
                params_read(c, param_owner(device, track)?)
            }
            "param_set" => param_set(c, input(args)?),
            "synth_patch_read" => synth::read(c, &input(args)?),
            "synth_patch_write" => {
                let mut args: SynthWriteArgs = input(args)?;
                self.check_zone_files(c, &mut args.patch)?;
                synth::write(c, &args)
            }
            "mod_route" => synth::mod_route(c, &input(args)?),
            "wavetable_make" => {
                let args: WavetableArgs = input(args)?;
                let file = match &args.path {
                    Some(path) => Some(self.path(c, path)?),
                    None => None,
                };
                synth::wavetable_make(c, &args, file)
            }
            "modulation_set" => modulation_set(c, input(args)?),
            "automation_read" => automation_read(c, &input(args)?),
            "automation_write" => automation_write(c, input(args)?),
            "notes_transform" => notes_transform(c, input(args)?),
            "notes_generate" => notes_generate(c, input(args)?),
            "scale_set" => scale_set(c, input(args)?),
            "scene_set" => scene_set(c, input(args)?),
            "sampler_warp" => sampler_warp(c, input(args)?),
            "track_input" => track_input(c, input(args)?),
            "chain_instrument" => chain_instrument(c, input(args)?),
            "clip_groove" => clip_groove(c, input(args)?),
            "clip_warp" => clip_warp(c, input(args)?),
            "clip_stretch" => clip_stretch(c, input(args)?),
            "section_move" => section_move(c, input(args)?),
            "section_duplicate" => section_duplicate(c, input(args)?),
            "section_delete" => section_delete(c, input(args)?),
            "scenes_to_arrangement" => scenes_to_arrangement(c, input(args)?),
            "section_to_scene" => section_to_scene(c, &input(args)?),
            "plugin_restart" => plugin_restart(c, input(args)?),
            "console" => self.console(c, &input::<ConsoleArgs>(args)?.line),
            "pattern_view" => {
                let PatternArgs { track, range, step } = input(args)?;
                music::pattern_tool(c, track, range.as_deref(), step.as_deref())
            }
            "preset_info" => {
                let path = self.preset_path(c, &input::<PresetArgs>(args)?.preset)?;
                preset_info(&path)
            }
            _ => Err(format!("Sounder has no tool `{tool}`.")),
        }
    }
}

/// Tell if a tool call starts, stops or moves the transport.
fn takes_transport(tool: &str, args: &Map<String, Value>) -> bool {
    match tool {
        "launch" | "stop_clips" => true,
        "transport" => {
            args.get("action").is_some_and(|v| !v.is_null())
                || args.get("bar").is_some_and(|v| !v.is_null())
        }
        _ => false,
    }
}

#[cfg(test)]
pub(super) mod tests;
