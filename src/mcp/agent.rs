//! The tools on the thread that owns the controller.
//!
//! [`Agent::handle`] runs one tool call: it reads the input, makes the same
//! controller calls as the window and the console, and sends the answer. The
//! changes of one call become one undo step with the name "Agent: <tool>".
//! A render runs in a worker thread and answers later.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use sounder_core::buffer::AudioBuffer;
use sounder_core::level::{db_to_gain, gain_to_db};
use sounder_core::midi::OffsetKind;
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_dsp::param::{ParamInfo, note_name};
use sounder_engine::{ChannelParam, ChannelTarget, DeviceId, ReturnId, TrackId, idle_param};
use sounder_model::generate::{ChordKind, Chords, Euclid, Melody};
use sounder_model::transform::ArpOrder;
use sounder_model::{
    AudioTimelineClip, AutomationTarget, ClipId, ClipSource, GrooveAmounts, HistoryMark, MAX_BARS,
    Monitor, Note, SlotClip, TimelineContent,
};
use sounder_plugin::Owner;

use super::companion::Companion;
use super::paths::{Roots, agent_dir};
use super::tools::{self, *};
use super::{Answer, Call};
use super::{
    audit, checks, ears, harmony, music, profile, repetition, rhythm, synth, timbre, variants,
};
use crate::browser::{self, Catalog, Category, ScanInput};
use crate::candidates::MAX_CANDIDATES;
use crate::console::{self, ConsoleCommand};
use crate::controller::{
    ArrangePlace, AutomationShape, ClipRef, Controller, Generator, GridPart, InstrumentChoice,
    NewTrack, NotePlace, NoteTool, Notice, NoticeKind, Place, ShapeEdit,
};
use crate::project_io::{ExportContent, ExportProgress, ExportRange, range_ticks};

/// The most lines in the agent log.
const LOG_LINES: usize = 20;

/// The longest tail of a render in seconds.
pub(super) const MAX_TAIL_SECONDS: f64 = 10.0;

/// The folder for the files of agents in the project folder: renders,
/// images and previews stay apart from the files of the person.
pub const AGENT_FOLDER: &str = "Agent";

/// The folder for renders in the agent folder.
pub(super) const RENDER_FOLDER: &str = "Renders";

/// The age of a file from which [`remove_old_files`] can remove it.
const FRESH: Duration = Duration::from_secs(60);

/// The answer when an agent wants the transport while the person plays.
pub const PERSON_PLAYS: &str = "The person plays or records now: an agent does not take the \
    transport then. Wait for the stop, or ask the person.";

/// The most render files that stay in a render folder. Before a render,
/// Sounder removes the oldest files of earlier renders.
pub(super) const MAX_RENDER_FILES: usize = 20;

/// The tools that render or analyze on a worker thread with a low priority.
const WORKER_TOOLS: [&str; 16] = [
    "render",
    "render_diff",
    "render_variants",
    "mix_audit",
    "rhythm_check",
    "repetition_check",
    "arrangement_map",
    "analyze_file",
    "masking",
    "music_check",
    "sound_check",
    "reference_compare",
    "timbre_compare",
    "profile_build",
    "profile_compare",
    "preset_preview",
];

/// The tools that only the window can answer.
pub const WINDOW_TOOLS: [&str; 5] = ["screenshot", "ui_find", "ui_click", "ui_drag", "ui_key"];

/// The time after the last call in which an agent counts as connected, in seconds.
const CONNECTED_SECONDS: u64 = 120;

/// One line of the agent log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLine {
    /// The tool name.
    pub tool: String,
    /// The result for people: "done" or the error text.
    pub result: String,
    /// Tells if the call failed.
    pub failed: bool,
    /// The time of the call.
    pub at: Instant,
    /// The project state before the call in the undo history, if the call
    /// made an undo step. Undo to this mark puts back the project before the call.
    pub undo_mark: Option<HistoryMark>,
}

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
    catalog: Option<Catalog>,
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

    fn add_log(&mut self, tool: &str, result: Result<(), String>, undo_mark: Option<HistoryMark>) {
        self.calls += 1;
        if self.log.len() == LOG_LINES {
            self.log.pop_front();
        }
        self.log.push_back(LogLine {
            tool: tool.to_owned(),
            failed: result.is_err(),
            result: result.err().unwrap_or_else(|| "done".into()),
            at: Instant::now(),
            undo_mark,
        });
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

    /// Check a path of the input.
    fn path(&self, c: &Controller, path: &str) -> Result<PathBuf, String> {
        self.roots.check(path, c.project_path())
    }

    /// Check the files of the sample zones of a synth patch (`zones[*].file`)
    /// and put their full paths in place: only files in the allowed folders.
    fn check_zone_files(&self, c: &Controller, patch: &mut Value) -> Result<(), String> {
        let Some(zones) = patch.get_mut("zones").and_then(Value::as_array_mut) else {
            return Ok(());
        };
        for zone in zones {
            if let Some(file) = zone.get_mut("file")
                && let Some(path) = file.as_str()
            {
                let checked = self.path(c, path)?;
                *file = Value::String(checked.to_string_lossy().into_owned());
            }
        }
        Ok(())
    }

    /// Give the file of a preset from its browser key.
    fn preset_path(&mut self, c: &Controller, key: &str) -> Result<PathBuf, String> {
        match self.catalog(c).find(key).map(|e| &e.item) {
            Some(browser::BrowserItem::Preset { path, .. }) => Ok(path.clone()),
            Some(_) => Err(format!(
                "`{key}` is not a preset. Use browser_search with the category presets."
            )),
            None => Err(format!(
                "No browser entry has the key `{key}`. Use browser_search."
            )),
        }
    }

    fn save(&self, c: &mut Controller, args: SaveArgs) -> Result<Value, String> {
        let path = match args.path {
            Some(path) => Some(self.path(c, &path)?),
            None if c.project_path().is_none() => {
                let dir = agent_dir();
                std::fs::create_dir_all(&dir)
                    .map_err(|e| format!("Cannot make {}: {e}", dir.display()))?;
                Some(dir.join(format!("Agent project {}.sounder", unix_seconds())))
            }
            None => None,
        };
        let path = c.save_project(path)?;
        Ok(json!({ "saved": path }))
    }

    fn catalog(&mut self, c: &Controller) -> &Catalog {
        self.catalog
            .get_or_insert_with(|| browser::scan(&ScanInput::new(c, self.roots.allowed.clone())))
    }

    fn browser_search(&mut self, c: &Controller, args: BrowserArgs) -> Result<Value, String> {
        let category = args.category.as_deref().map(parse_category).transpose()?;
        let limit = args.limit.unwrap_or(50).min(200);
        // A new search reads the preset folders again: an agent can save presets.
        self.catalog = None;
        let entries: Vec<Value> = self
            .catalog(c)
            .entries
            .iter()
            .filter(|e| category.is_none_or(|k| in_category(e, k)))
            .filter(|e| e.matches(&args.query))
            .take(limit)
            .map(|e| {
                let mut entry = json!({
                    "key": e.item.key(),
                    "name": e.name,
                    "category": e.category.title(),
                    "group": e.group,
                    "detail": e.detail,
                    "tags": e.tags,
                });
                if let browser::BrowserItem::Preset { path, .. } = &e.item
                    && let Some(description) = crate::presets::description(path)
                {
                    entry["description"] = json!(description);
                }
                entry
            })
            .collect();
        Ok(json!(entries))
    }

    /// Show or change the candidates of the browser.
    fn candidates(&mut self, c: &mut Controller, args: &CandidatesArgs) -> Result<Value, String> {
        let given = !(args.paths.is_empty() && args.keys.is_empty());
        match args.action {
            CandidatesAction::List | CandidatesAction::Clear if given => {
                return Err("Give `paths` and `keys` only with `add` and `remove`.".into());
            }
            CandidatesAction::Add | CandidatesAction::Remove if !given => {
                return Err("Give `paths` or `keys`.".into());
            }
            CandidatesAction::List => {}
            CandidatesAction::Clear => {
                c.candidates_mut().clear()?;
            }
            CandidatesAction::Add => {
                let mut keys = Vec::new();
                for path in &args.paths {
                    keys.push(self.file_key(c, path)?);
                }
                for key in &args.keys {
                    let file = key.strip_prefix("sample:").or(key.strip_prefix("kit:"));
                    let found = self.catalog(c).find(key).is_some();
                    keys.push(match file {
                        _ if found => key.clone(),
                        // A file that `browser_search` did not give.
                        Some(path) => self.file_key(c, path)?,
                        None => {
                            return Err(format!(
                                "No browser entry has the key `{key}`. Use browser_search."
                            ));
                        }
                    });
                }
                c.candidates_mut().add(keys)?;
            }
            CandidatesAction::Remove => {
                let mut keys = args.keys.clone();
                for path in &args.paths {
                    // The file can be gone: the list has its key.
                    let path = plain_path(&self.path(c, path)?).display().to_string();
                    let mut list = c.candidates().keys().iter();
                    let same = |k: &&String| k.split_once(':').is_some_and(|(_, p)| p == path);
                    keys.push(list.find(same).cloned().unwrap_or(path));
                }
                if let Some(key) = keys.iter().find(|key| !c.candidates().has(key)) {
                    return Err(format!(
                        "`{key}` is not a candidate. Use the action `list`."
                    ));
                }
                for key in &keys {
                    c.candidates_mut().remove(key)?;
                }
            }
        }
        Ok(candidates_answer(c))
    }

    /// Give the browser key of a file that the agent can use.
    fn file_key(&self, c: &Controller, path: &str) -> Result<String, String> {
        let path = plain_path(&self.path(c, path)?);
        if !path.is_file() {
            return Err(format!("There is no file {}.", path.display()));
        }
        let item = browser::file_item(&path);
        item.map(|item| item.key()).ok_or_else(|| {
            format!(
                "{} is not an audio file, a MIDI file, a kit or a preset.",
                path.display()
            )
        })
    }

    fn device_add(&mut self, c: &mut Controller, args: DeviceAddArgs) -> Result<Value, String> {
        let item = self
            .catalog(c)
            .find(&args.key)
            .map(|e| e.item.clone())
            .ok_or_else(|| {
                format!(
                    "No browser entry has the key `{}`. Use browser_search.",
                    args.key
                )
            })?;
        let place = device_place(&args)?;
        let before = all_devices(c);
        let tracks_before: Vec<TrackId> = c.project().tracks().iter().map(|t| t.id).collect();
        // A preset changes the values of a device that exists: keep them to
        // tell the agent what changed.
        let preset_owner = match (&item, args.replace_device, args.track) {
            (browser::BrowserItem::Preset { .. }, Some(device), _) => {
                Some(ParamOwner::Device(DeviceId(device)))
            }
            (browser::BrowserItem::Preset { .. }, None, Some(track))
                if args.scene.is_none() && args.pad.is_none() =>
            {
                Some(ParamOwner::Instrument(TrackId(track)))
            }
            _ => None,
        };
        let values_before = preset_owner.and_then(|owner| params_of(c, owner).ok());
        c.use_item(&item, place)?;
        let devices: Vec<Value> = all_devices(c)
            .into_iter()
            .filter(|d| !before.contains(d))
            .map(|(id, channel, name)| json!({ "device": id.0, "channel": channel, "name": name }))
            .collect();
        let new_tracks: Vec<u32> = c
            .project()
            .tracks()
            .iter()
            .map(|t| t.id)
            .filter(|id| !tracks_before.contains(id))
            .map(|id| id.0)
            .collect();
        let mut answer = json!({ "new_devices": devices, "new_tracks": new_tracks });
        let browser::BrowserItem::Preset { path, .. } = &item else {
            return Ok(answer);
        };
        match (preset_owner, new_tracks.first()) {
            // The preset is for another instrument: Sounder put it on a new
            // track. Compare the new instrument with its start values.
            (Some(ParamOwner::Instrument(_)), Some(&track)) => {
                let owner = ParamOwner::Instrument(TrackId(track));
                if let Ok((infos, new)) = params_of(c, owner) {
                    let old: Vec<f32> = infos.iter().map(|i| i.default).collect();
                    answer["preset"] = preset_answer(c, owner, path, infos, &old, &new);
                    answer["note"] = json!(format!(
                        "Track {} has another instrument. The preset is on the new track {track}.",
                        args.track.unwrap_or_default()
                    ));
                }
            }
            (Some(owner), _) if devices.is_empty() => {
                if let (Some((infos, old)), Ok((_, new))) = (values_before, params_of(c, owner)) {
                    answer["preset"] = preset_answer(c, owner, path, infos, &old, &new);
                }
            }
            _ => {}
        }
        Ok(answer)
    }

    /// Prepare a tool of [`WORKER_TOOLS`]: check the input and give the task
    /// for a worker thread.
    fn worker_task(
        &mut self,
        c: &mut Controller,
        tool: &str,
        args: Map<String, Value>,
        progress: Arc<ExportProgress>,
    ) -> Result<ears::Task, String> {
        match tool {
            "render" => ears::render(c, input(args)?, progress),
            "render_diff" => ears::render_diff(c, input(args)?),
            "arrangement_map" => ears::arrangement_map(c, input(args)?, progress),
            "analyze_file" => {
                let args: AnalyzeArgs = input(args)?;
                let path = self.path(c, &args.path)?;
                ears::analyze(c, path, &args)
            }
            "masking" => checks::masking(c, input(args)?),
            "mix_audit" => audit::mix_audit(c, input(args)?),
            "rhythm_check" => rhythm::rhythm_check(c, input(args)?),
            "repetition_check" => repetition::repetition_check(c, input(args)?),
            "render_variants" => {
                let mut args: VariantsArgs = input(args)?;
                for value in &mut args.values {
                    self.check_zone_files(c, value)?;
                }
                let presets = match args.change {
                    VariantChange::Preset => args
                        .values
                        .iter()
                        .map(|key| {
                            let key = key.as_str().ok_or("Give the preset keys as texts.")?;
                            self.preset_path(c, key)
                        })
                        .collect::<Result<Vec<_>, String>>()?,
                    _ => Vec::new(),
                };
                let reference = match &args.reference {
                    Some(path) => Some(self.path(c, path)?),
                    None => None,
                };
                variants::render_variants(c, args, presets, reference)
            }
            "music_check" => harmony::music_check(c, input(args)?),
            "sound_check" => checks::sound_check(c, input(args)?),
            "timbre_compare" => {
                let args: TimbreArgs = input(args)?;
                let path = self.path(c, &args.path)?;
                let preset = match &args.preset {
                    Some(key) => Some(self.preset_path(c, key)?),
                    None => None,
                };
                timbre::timbre_compare(c, path, preset, &args)
            }
            "profile_build" => {
                let args: ProfileBuildArgs = input(args)?;
                let files = match (&args.paths, &args.folder) {
                    (Some(paths), None) => paths.iter().map(|p| self.path(c, p)).collect::<Result<
                        Vec<_>,
                        String,
                    >>(
                    )?,
                    (None, Some(folder)) => profile::audio_files(&self.path(c, folder)?)?
                        .iter()
                        // A link in an allowed folder can point out of it.
                        .map(|file| self.path(c, &file.to_string_lossy()))
                        .collect::<Result<Vec<_>, String>>()?,
                    _ => return Err("Give one of `paths` and `folder`.".into()),
                };
                profile::profile_build(c, &args.name, files)
            }
            "profile_compare" => profile::profile_compare(c, &input(args)?),
            "reference_compare" => {
                let args: ReferenceArgs = input(args)?;
                let path = self.path(c, &args.path)?;
                checks::reference_compare(c, path, &args)
            }
            "preset_preview" => {
                let args: PreviewArgs = input(args)?;
                let path = self.preset_path(c, &args.preset)?;
                checks::preset_preview(c, path, &args)
            }
            "console" => {
                let line = input::<ConsoleArgs>(args)?.line;
                let Some(ConsoleCommand::Export(request)) = self.console_command(c, &line)? else {
                    return Err("Only `export` of `console` runs on a worker thread.".into());
                };
                if let Some(parent) = request.path.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|e| format!("Cannot make {}: {e}", parent.display()))?;
                }
                // The answer comes when the file is done (D104).
                let export = c.export_task(request, progress);
                Ok(Box::new(move || {
                    let summary = export()?;
                    Ok((
                        json!(crate::controller::export_text(&summary)),
                        ears::Pictures::new(),
                    ))
                }))
            }
            _ => Err(format!("`{tool}` does not run on a worker thread.")),
        }
    }

    /// Run a console line. Paths must be in the allowed folders. No plugin scan.
    fn console(&mut self, c: &mut Controller, line: &str) -> Result<Value, String> {
        let Some(command) = self.console_command(c, line)? else {
            return Ok(json!(""));
        };
        let (result, printed) =
            crate::console_out::capture(|| crate::console_app::execute(c, command));
        result.map(|()| json!(printed.trim_end()))
    }

    /// Read a console line for an agent. Give `None` for an empty line.
    ///
    /// # Errors
    ///
    /// Gives a message for a command that agents cannot use, or a path outside
    /// the allowed folders.
    fn console_command(
        &self,
        c: &Controller,
        line: &str,
    ) -> Result<Option<ConsoleCommand>, String> {
        let Some(mut command) = console::parse(line)? else {
            return Ok(None);
        };
        if self.person && console_takes_transport(&command) && c.person_has_transport() {
            return Err(PERSON_PLAYS.into());
        }
        match &command {
            ConsoleCommand::Quit => return Err("Agents cannot stop Sounder.".into()),
            ConsoleCommand::Rescan => {
                return Err("Agents cannot start a plugin scan. Ask the user.".into());
            }
            _ => {}
        }
        // The command runs with the checked paths: a relative path must not
        // resolve against the working folder of the process.
        for path in command.paths_mut() {
            *path = self.path(c, &path.to_string_lossy())?;
        }
        Ok(Some(command))
    }
}

/// Tell if a tool call is a console `export`: it runs on a worker thread
/// and answers when the file is done.
fn is_console_export(tool: &str, args: &Map<String, Value>) -> bool {
    tool == "console"
        && args
            .get("line")
            .and_then(Value::as_str)
            .is_some_and(|line| matches!(console::parse(line), Ok(Some(ConsoleCommand::Export(_)))))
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

/// Tell if a console command starts, stops or moves the transport.
fn console_takes_transport(command: &ConsoleCommand) -> bool {
    matches!(
        command,
        ConsoleCommand::Play
            | ConsoleCommand::Stop
            | ConsoleCommand::Goto(_)
            | ConsoleCommand::ArrangementRecord(_)
            | ConsoleCommand::LaunchSlot(..)
            | ConsoleCommand::LaunchScene(_)
            | ConsoleCommand::PlayLines(_)
            | ConsoleCommand::StopClip(_)
            | ConsoleCommand::BackToArrangement
            | ConsoleCommand::RecordSlot(..)
            | ConsoleCommand::Record(..)
            | ConsoleCommand::OverdubClip(..)
    )
}

/// Give the thread that runs now a lower priority than the window and the
/// audio (a nice value of 10 on Linux). Other systems keep the priority.
fn lower_this_thread() {
    #[cfg(target_os = "linux")]
    // SAFETY: `setpriority` with the ID of the calling thread changes only
    // the nice value of this thread. A failure leaves the priority as it is.
    unsafe {
        let _ = libc::setpriority(libc::PRIO_PROCESS, libc::gettid() as libc::id_t, 10);
    }
}

/// Read the input of a tool.
fn input<T: DeserializeOwned>(args: Map<String, Value>) -> Result<T, String> {
    serde_json::from_value(Value::Object(args)).map_err(|e| format!("Incorrect input: {e}"))
}

/// Give the messages for an answer.
fn messages(notices: &[Notice]) -> Vec<String> {
    notices
        .iter()
        .map(|n| match n.kind {
            NoticeKind::Info | NoticeKind::Log => n.text.clone(),
            NoticeKind::Error => format!("Error: {}", n.text),
        })
        .collect()
}

/// Give the seconds since 1970 for file names.
pub(super) fn unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Give ticks in beats, rounded to 1/1000 beat.
fn beats(ticks: f64) -> f64 {
    (ticks / f64::from(TICKS_PER_QUARTER) * 1000.0).round() / 1000.0
}

/// Give beats in ticks.
fn ticks(beats: f64) -> f64 {
    beats * f64::from(TICKS_PER_QUARTER)
}

/// Give a gain in dB, rounded to 0.1 dB, with -inf as `None`.
fn db(gain: f32) -> Option<f32> {
    let db = gain_to_db(gain);
    db.is_finite().then(|| (db * 10.0).round() / 10.0)
}

/// Give the project as JSON.
/// Give the project as JSON, as the tool `project_info` gives it.
pub(super) fn project_info_json(c: &Controller) -> Value {
    project_info(c)
}

fn project_info(c: &Controller) -> Value {
    let project = c.project();
    let settings = c.settings();
    let tempo = settings.tempo;
    let devices = |list: &[sounder_model::DeviceModel]| -> Vec<Value> {
        list.iter()
            .map(|d| {
                let mut device = json!({ "device": d.id.0, "name": d.name(), "bypass": d.bypass });
                if d.kind.is_modulator() {
                    let targets: Vec<Value> = d
                        .modulation
                        .iter()
                        .map(|m| {
                            json!({
                                "target": m.target.to_string(),
                                "name": c.modulation_target_name(d.id, m.target),
                                "amount": (f64::from(m.amount) * 1000.0).round() / 1000.0,
                                "bipolar": c.modulation_view(d, m).bipolar,
                            })
                        })
                        .collect();
                    device["modulation"] = json!(targets);
                }
                device
            })
            .collect()
    };
    let tracks: Vec<Value> = project
        .tracks()
        .iter()
        .map(|t| {
            let slots: Vec<Value> = t
                .slots
                .iter()
                .enumerate()
                .filter_map(|(scene, slot)| {
                    let slot = slot.as_ref()?;
                    let (kind, length, notes) = match &slot.clip {
                        SlotClip::Midi(clip) => {
                            ("midi", Some(beats(clip.length())), Some(clip.notes().len()))
                        }
                        SlotClip::Audio(audio) => {
                            ("audio", Some(beats(audio.content_ticks(tempo))), None)
                        }
                    };
                    let audio = slot.clip.audio();
                    Some(json!({
                        "scene": scene + 1,
                        "name": slot.name,
                        "kind": kind,
                        "length_beats": length,
                        "notes": notes,
                    "warp_bpm": audio.and_then(|a| a.warp),
                        "warp_mode": audio.filter(|a| a.warp.is_some()).map(|a| a.warp_mode.name()),
                        "warp": audio.map(AudioTimelineClip::warp_text),
                        "state": format!("{:?}", c.slot_state(t.id, scene)).to_lowercase(),
                    }))
                })
                .collect();
            let clips: Vec<Value> = t
                .clips
                .iter()
                .map(|clip| {
                    let (kind, notes, audio) = match &clip.content {
                        TimelineContent::Midi(midi) => {
                            ("midi", Some(midi.clip.notes().len()), None)
                        }
                        TimelineContent::Audio(audio) => ("audio", None, Some(audio)),
                    };
                    json!({
                        "clip": clip.id.0,
                        "name": clip.name,
                        "kind": kind,
                        "start_beat": beats(clip.start()),
                        "length_beats": beats(clip.length(tempo)),
                        "notes": notes,
                        "warp_bpm": audio.and_then(|a| a.warp),
                        "warp_mode": audio.filter(|a| a.warp.is_some()).map(|a| a.warp_mode.name()),
                        "warp": audio.map(AudioTimelineClip::warp_text),
                    })
                })
                .collect();
            let instrument = t.instrument.as_ref().map(|i| match &i.plugin {
                Some(plugin) => plugin.name.clone(),
                None => browser::instrument_name(i.kind).to_owned(),
            });
            let mut track = json!({
                "track": t.id.0,
                "name": t.name,
                "kind": if t.routing.group {
                    "group"
                } else if t.is_midi() {
                    "midi"
                } else {
                    "audio"
                },
                "instrument": instrument,
                "armed": t.armed,
                "keys": c.keys_track() == Some(t.id),
                "frozen": c.is_frozen(t.id),
                "mute": t.channel.mute,
                "solo": t.channel.solo,
                "volume_db": db(t.channel.volume),
                "pan": t.channel.pan,
                "devices": devices(&t.devices),
                "slots": slots,
                "clips": clips,
            });
            if let Some(source) = t.midi_input.track {
                track["midi_from_track"] = json!(source.0);
            }
            if let Some(mutes) = c.pad_mutes(t.id).filter(sounder_dsp::drums::PadMutes::any) {
                let pads = |on: &[bool]| -> Vec<usize> {
                    (1..)
                        .zip(on)
                        .filter(|(_, on)| **on)
                        .map(|(n, _)| n)
                        .collect()
                };
                track["muted_pads"] = json!(pads(&mutes.muted));
                track["soloed_pads"] = json!(pads(&mutes.soloed));
            }
            track
        })
        .collect();
    let returns: Vec<Value> = project
        .returns()
        .iter()
        .map(|r| json!({ "return": r.id.to_string(), "name": r.name, "devices": devices(&r.devices) }))
        .collect();
    let scenes: Vec<Value> = project
        .scenes()
        .iter()
        .enumerate()
        .map(|(i, _)| scene_json(c, i))
        .collect();
    let (undo, redo) = c.history_labels();
    json!({
        "file": c.project_path(),
        "name": c.project_name(),
        "tempo": tempo,
        "time_signature": settings.time_signature.to_string(),
        "playing": settings.playing,
        "source": match c.source() {
            sounder_engine::Source::Arrangement => "arrangement",
            sounder_engine::Source::Grid => "session",
        },
        "rendering": c.is_rendering(),
        "loading": c.pending_imports() > 0,
        "loop": {
            "enabled": settings.loop_enabled,
            "start_beat": beats(settings.loop_range.start()),
            "end_beat": beats(settings.loop_range.end()),
        },
        "metronome": settings.metronome,
        "scale": project.song().scale.map(|s| s.name()),
        "arrangement_end_beat": beats(project.arrangement_end(tempo)),
        "tracks": tracks,
        "returns": returns,
        "master_devices": devices(project.devices(ChannelTarget::Master).unwrap_or_default()),
        "audio_buffers": audio_buffers(project),
        "sections": sections_json(c),
        "scenes": scenes,
        "surfaces": c
            .surfaces()
            .iter()
            .map(|s| json!({
                "protocol": s.protocol.name(),
                "port": s.port,
                "first_track": s.first_track + 1,
                "first_scene": s.first_scene + 1,
            }))
            .collect::<Vec<_>>(),
        "undo": undo.iter().rev().take(10).collect::<Vec<_>>(),
        "redo": redo.iter().take(10).collect::<Vec<_>>(),
    })
}

/// Give the sections of the song (see [`Controller::sections`]).
fn sections_json(c: &Controller) -> Value {
    c.sections()
        .iter()
        .enumerate()
        .map(|(index, section)| {
            json!({
                "section": index + 1,
                "name": section.name,
                "start_beat": beats(section.start),
                "end_beat": beats(section.end),
            })
        })
        .collect()
}

/// A buffer in memory, its file and the number of its users.
type BufferUse<'a> = (&'a Arc<AudioBuffer>, Option<&'a Path>, usize);

/// Count one user of `buffer`.
fn add_buffer<'a>(
    buffers: &mut Vec<BufferUse<'a>>,
    buffer: &'a Arc<AudioBuffer>,
    file: Option<&'a Path>,
) {
    match buffers.iter_mut().find(|(b, ..)| Arc::ptr_eq(b, buffer)) {
        Some((.., uses)) => *uses += 1,
        None => buffers.push((buffer, file, 1)),
    }
}

/// Give the decoded audio in memory: each buffer one time, with its file and
/// the number of clips, slots and samples that play it.
fn audio_buffers(project: &sounder_model::Project) -> Value {
    let mut buffers = Vec::new();
    for track in project.tracks() {
        let lanes = track.takes.iter().flat_map(|lane| &lane.clips);
        for clip in track.clips.iter().chain(lanes) {
            if let TimelineContent::Audio(audio) = &clip.content
                && let ClipSource::Memory(buffer) = &audio.clip.source
            {
                add_buffer(&mut buffers, buffer, clip.file.as_deref());
            }
        }
        for slot in track.slots.iter().flatten() {
            if let Some(audio) = slot.clip.audio()
                && let ClipSource::Memory(buffer) = &audio.clip.source
            {
                add_buffer(&mut buffers, buffer, slot.file.as_deref());
            }
        }
        let samples = track
            .instrument
            .iter()
            .flat_map(|i| i.samples.iter().flatten());
        for sample in samples {
            add_buffer(&mut buffers, &sample.buffer, sample.file.as_deref());
        }
    }
    let megabytes =
        |b: &AudioBuffer| (b.frames() * b.channel_count() * size_of::<f32>()) as f64 / 1e6;
    let round = |mb: f64| (mb * 10.0).round() / 10.0;
    // The placeholders of a load have no frames.
    buffers.retain(|(b, ..)| b.frames() > 0);
    json!({
        "count": buffers.len(),
        "mb": round(buffers.iter().map(|(b, ..)| megabytes(b)).sum()),
        "buffers": buffers
            .iter()
            .map(|(b, file, uses)| json!({
                "file": file.map(|f| f.display().to_string()),
                "uses": uses,
                "mb": round(megabytes(b)),
            }))
            .collect::<Vec<_>>(),
    })
}

fn transport(c: &mut Controller, args: TransportArgs) -> Result<Value, String> {
    // Check the bars before any change: a refused call changes nothing.
    let bars = [args.bar, args.loop_start_bar, args.loop_bars];
    if bars.into_iter().flatten().any(|bar| bar > MAX_BARS) {
        return Err(format!("Bars must be {MAX_BARS} or less."));
    }
    if let Some(tempo) = args.tempo {
        if !(sounder_core::time::MIN_TEMPO..=sounder_core::time::MAX_TEMPO).contains(&tempo) {
            return Err(format!(
                "The tempo must be {} to {} BPM.",
                sounder_core::time::MIN_TEMPO,
                sounder_core::time::MAX_TEMPO
            ));
        }
        c.set_tempo(tempo);
    }
    if let Some(signature) = &args.signature {
        c.set_signature(console::parse_signature(signature)?);
    }
    match (args.loop_start_bar, args.loop_bars) {
        (Some(start), Some(bars)) => c.set_loop_bars(start, bars)?,
        (None, None) => {}
        _ => return Err("Give loop_start_bar and loop_bars together.".into()),
    }
    if let Some(enabled) = args.loop_enabled {
        c.set_loop_enabled(enabled);
    }
    if let Some(on) = args.metronome {
        c.set_metronome(on);
    }
    if let Some(bar) = args.bar {
        c.locate_bar(bar.max(1));
    }
    match args.action {
        Some(PlayAction::Play) => c.play(),
        Some(PlayAction::Stop) => c.stop(),
        None => {}
    }
    Ok(json!("Done."))
}

/// Give the answer for a new track: its number and its group.
fn new_track_answer(c: &Controller, id: TrackId) -> Value {
    json!({ "track": id.0, "group": c.project().group_of(id).map(|g| g.0) })
}

fn track_add(c: &mut Controller, args: TrackAddArgs) -> Result<Value, String> {
    let new = match args.kind {
        TrackKind::Audio if args.instrument.is_some() => {
            return Err("An audio track has no instrument.".into());
        }
        TrackKind::Audio => NewTrack::Audio,
        TrackKind::Midi => NewTrack::Midi(Some(instrument_choice(args.instrument.as_deref())?)),
    };
    let after = args.after.map(TrackId);
    let place = match (after, args.in_group) {
        (Some(after), Some(false)) => c.place_outside_groups(after)?,
        _ => c.place_next_to(after)?,
    };
    let id = c.add_track_at(new, &place)?;
    if let Some(name) = &args.name {
        c.rename_track(id, name)?;
    }
    Ok(new_track_answer(c, id))
}

/// Read an instrument: a console name (`synth`, `drums`) or a browser key.
fn instrument_choice(text: Option<&str>) -> Result<InstrumentChoice, String> {
    let text = text.unwrap_or("synth");
    if let Some(id) = text.strip_prefix("plugin:") {
        return Ok(InstrumentChoice::Plugin(id.to_owned()));
    }
    let name = text.strip_prefix("instrument:").unwrap_or(text);
    let kind = console::parse_instrument(name)?.ok_or("Give an instrument for a MIDI track.")?;
    Ok(InstrumentChoice::Builtin(kind))
}

fn track_set(c: &mut Controller, args: TrackSetArgs) -> Result<Value, String> {
    let track = TrackId(args.track);
    c.project()
        .track(track)
        .ok_or_else(|| format!("Track {track} is gone. Select another track."))?;
    if let Some(pad) = args.pad {
        return pad_set(c, track, pad, &args);
    }
    let target = ChannelTarget::Track(track);
    if let Some(name) = &args.name {
        c.rename_track(track, name)?;
    }
    if let Some(mute) = args.mute {
        c.set_channel(target, ChannelParam::Mute(mute))?;
    }
    if let Some(solo) = args.solo {
        c.set_channel(target, ChannelParam::Solo(solo))?;
    }
    if let Some(arm) = args.arm {
        c.set_armed(track, arm)?;
    }
    if let Some(volume) = args.volume_db {
        if !(-70.0..=6.0).contains(&volume) {
            return Err("The volume must be -70 to 6 dB.".into());
        }
        c.set_channel(target, ChannelParam::Volume(db_to_gain(volume)))?;
    }
    if let Some(pan) = args.pan {
        if !(-1.0..=1.0).contains(&pan) {
            return Err("The pan must be -1 to 1.".into());
        }
        c.set_channel(target, ChannelParam::Pan(pan))?;
    }
    Ok(json!("Done."))
}

/// Set the mute and the solo of a drum pad (from 1) of a track.
fn pad_set(
    c: &mut Controller,
    track: TrackId,
    pad: usize,
    args: &TrackSetArgs,
) -> Result<Value, String> {
    if args.name.is_some() || args.arm.is_some() || args.volume_db.is_some() || args.pan.is_some() {
        return Err("With `pad`, give only `mute` and `solo`. \
                    `param_set` sets the level and the pan of a pad."
            .into());
    }
    if args.mute.is_none() && args.solo.is_none() {
        return Err("Give `mute` or `solo` for the pad.".into());
    }
    let index = pad.checked_sub(1).ok_or("Pads are 1 to 16.")?;
    if let Some(mute) = args.mute {
        c.set_pad_mute(track, index, mute)?;
    }
    if let Some(solo) = args.solo {
        c.set_pad_solo(track, index, solo)?;
    }
    Ok(json!("Done."))
}

/// Give a clip reference from the input: a timeline clip, or a track and a scene.
///
/// A timeline clip with its track (as `project_info` shows them) is the clip
/// when the track has it.
fn clip_ref(
    c: &Controller,
    clip: Option<u32>,
    track: Option<u32>,
    scene: Option<usize>,
) -> Result<ClipRef, String> {
    match (clip, track, scene) {
        (Some(id), None, None) => Ok(ClipRef::Timeline(ClipId(id))),
        (Some(id), Some(track), None) => match c.project().clip(ClipId(id)) {
            Some((owner, _)) if owner == TrackId(track) => Ok(ClipRef::Timeline(ClipId(id))),
            Some((owner, _)) => Err(format!(
                "Clip {id} is on track {owner}, not on track {track}."
            )),
            None => Err(format!(
                "Clip {id} is gone. Read project_info for the clips."
            )),
        },
        (None, Some(track), Some(scene)) if scene >= 1 => {
            Ok(ClipRef::Slot(TrackId(track), scene - 1))
        }
        _ => Err(
            "Give `clip` (a timeline clip), or `track` and `scene` (1 or more) for a slot.".into(),
        ),
    }
}

/// Give a clip reference as JSON.
fn clip_json(clip: ClipRef) -> Value {
    match clip {
        ClipRef::Timeline(id) => json!({ "clip": id.0 }),
        ClipRef::Slot(track, scene) => json!({ "track": track.0, "scene": scene + 1 }),
    }
}

fn clip_create(c: &mut Controller, args: ClipCreateArgs) -> Result<Value, String> {
    let track = TrackId(args.track);
    // A clip in a slot gets the length of its scene.
    let bars = args.bars.unwrap_or_else(|| {
        (args.scene.and_then(|scene| scene.checked_sub(1)))
            .map_or(1.0, |scene| f64::from(c.line_bars(scene)))
    });
    if !(bars > 0.0 && bars <= MAX_BARS as f64) {
        return Err(format!(
            "`bars` must be more than 0 and {MAX_BARS} or less."
        ));
    }
    if args.bar.is_some_and(|bar| bar > MAX_BARS) {
        return Err(format!("`bar` must be {MAX_BARS} or less."));
    }
    let bar_ticks = f64::from(c.settings().time_signature.ticks_per_bar());
    let length = bars * bar_ticks;
    let clip = match (args.scene, args.bar) {
        (Some(scene), None) if scene >= 1 => {
            let scene = scene - 1;
            if scene >= c.project().scenes().len() {
                return Err(format!(
                    "The project has {} scenes. Add one with the console command `addscene`.",
                    c.project().scenes().len()
                ));
            }
            c.insert_midi_clip(track, scene, Some(1))?;
            let clip = ClipRef::Slot(track, scene);
            c.set_midi_clip_length(clip, bars * c.line_bar_ticks(scene))?;
            clip
        }
        (None, Some(bar)) if bar >= 1 => {
            let at = (bar - 1) as f64 * bar_ticks;
            ClipRef::Timeline(c.insert_timeline_midi_clip(track, at, length)?)
        }
        _ => return Err("Give `scene` (1 or more) or `bar` (1 or more), not both.".into()),
    };
    if let Some(name) = &args.name {
        c.rename_clip(clip, name)?;
    }
    Ok(clip_json(clip))
}

fn notes_read(c: &Controller, clip: ClipRef) -> Result<Value, String> {
    let (owner, midi) = c
        .midi_clip(clip)
        .ok_or("The clip does not exist or is not a MIDI clip.")?;
    let notes: Vec<Value> = midi
        .notes()
        .iter()
        .enumerate()
        .map(|(index, n)| {
            let mut note = json!({
                "index": index,
                "pitch": n.pitch,
                "note": note_name(n.pitch),
                "start": beats(n.start),
                "length": beats(n.length),
                "velocity": n.velocity,
                "chance": n.chance,
                "muted": n.muted,
            });
            for kind in OffsetKind::ALL
                .into_iter()
                .filter(|k| n.offsets.get(*k) != 0)
            {
                let key = format!("{}_offset", kind.name().to_lowercase());
                note[key] = json!(n.offsets.get(kind));
            }
            note
        })
        .collect();
    let drums = c
        .project()
        .track(owner)
        .and_then(|t| t.instrument.as_ref())
        .is_some_and(|i| i.kind == sounder_model::InstrumentKind::Drums);
    let bar_ticks = f64::from(c.settings().time_signature.ticks_per_bar());
    let length = midi.length().min(8.0 * bar_ticks);
    Ok(json!({
        "clip": clip_json(clip),
        "length_beats": beats(midi.length()),
        "loop_start_beat": beats(midi.loop_start()),
        "looped": midi.looped,
        "notes": notes,
        "grid": music::grid(midi.notes(), drums, length, bar_ticks, f64::from(TICKS_PER_QUARTER) / 4.0),
    }))
}

/// Give notes as JSON with times in beats.
fn notes_json(notes: &[Note]) -> Vec<Value> {
    notes
        .iter()
        .map(|n| {
            json!({
                "pitch": n.pitch,
                "note": note_name(n.pitch),
                "start": beats(n.start),
                "length": beats(n.length),
                "velocity": n.velocity,
            })
        })
        .collect()
}

/// Check that `value` is in `range`, or give an error that names `what`.
fn in_range<T: PartialOrd + std::fmt::Display>(
    what: &str,
    value: T,
    range: std::ops::RangeInclusive<T>,
) -> Result<T, String> {
    if range.contains(&value) {
        Ok(value)
    } else {
        Err(format!(
            "`{what}` must be {} to {}.",
            range.start(),
            range.end()
        ))
    }
}

/// Give the note tool of a transform.
fn note_tool(transform: Transform) -> Result<NoteTool, String> {
    let positive = |what: &str, beats_value: f64| {
        (beats_value > 0.0 && beats_value <= 64.0)
            .then(|| ticks(beats_value))
            .ok_or_else(|| format!("`{what}` must be more than 0 and at most 64 beats."))
    };
    Ok(match transform {
        Transform::TransposeInScale { steps } => {
            NoteTool::TransposeInScale(in_range("steps", steps, -48..=48)?)
        }
        Transform::Invert => NoteTool::Invert,
        Transform::Reverse => NoteTool::Reverse,
        Transform::Stretch { factor } => {
            NoteTool::Stretch(in_range("factor", factor, 0.0625..=16.0)?)
        }
        Transform::Humanize {
            timing_beats,
            velocity,
            length_percent,
        } => NoteTool::Humanize {
            timing: ticks(in_range("timing_beats", timing_beats, 0.0..=4.0)?),
            velocity: in_range("velocity", velocity, 0..=127)?,
            length: in_range("length_percent", length_percent.unwrap_or(0.0), 0.0..=100.0)? / 100.0,
        },
        Transform::Strum { beats } => NoteTool::Strum(ticks(in_range("beats", beats, -4.0..=4.0)?)),
        Transform::Arpeggiate { step_beats, order } => NoteTool::Arpeggiate(
            positive("step_beats", step_beats)?,
            match order {
                ArpDirection::Up => ArpOrder::Up,
                ArpDirection::Down => ArpOrder::Down,
                ArpDirection::UpDown => ArpOrder::UpDown,
                ArpDirection::Random => ArpOrder::Random(1),
            },
        ),
        Transform::Chop { parts } => NoteTool::Chop(in_range("parts", parts, 2..=64)?),
        Transform::Join => NoteTool::Join,
        Transform::VelocityRamp { from, to } => NoteTool::VelocityRamp(
            in_range("from", from, 1..=127)?,
            in_range("to", to, 1..=127)?,
        ),
        Transform::VelocitySpread { factor } => {
            NoteTool::VelocitySpread(in_range("factor", factor, 0.0..=4.0)?)
        }
        Transform::Length { beats } => NoteTool::SetLength(positive("beats", beats)?),
        Transform::Mute { muted } => NoteTool::Mute(muted),
        Transform::Chance { percent } => NoteTool::Chance(in_range("percent", percent, 1..=100)?),
        Transform::VelocityRange { range } => NoteTool::VelocityRange(range),
        Transform::DrumOffset { field, value } => {
            let kind = match field {
                OffsetField::Pitch => OffsetKind::Pitch,
                OffsetField::Pan => OffsetKind::Pan,
                OffsetField::Decay => OffsetKind::Decay,
            };
            NoteTool::Offset(kind, in_range("value", value, -kind.max()..=kind.max())?)
        }
    })
}

fn notes_transform(c: &mut Controller, args: NotesTransformArgs) -> Result<Value, String> {
    let clip = clip_ref(c, args.clip, args.track, args.scene)?;
    let tool = note_tool(args.transform)?;
    let (_, midi) = c.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
    let group = args
        .indices
        .map(|indices| {
            indices
                .into_iter()
                .map(|i| {
                    midi.notes()
                        .get(i)
                        .copied()
                        .ok_or_else(|| format!("The clip has no note with index {i}."))
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?;
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1, |time| time.as_nanos() as u64);
    let changed = c.apply_note_tool(clip, group.as_deref(), tool, seed)?;
    Ok(json!({ "tool": tool.label(), "changed": notes_json(&changed) }))
}

/// Give the generator of a `notes_generate` input.
fn generator(c: &Controller, generate: Generate) -> Result<Generator, String> {
    let step = |what: &str, value: Option<f64>, default: f64| {
        let value = value.unwrap_or(default);
        (value > 0.0 && value <= 64.0)
            .then(|| ticks(value))
            .ok_or_else(|| format!("`{what}` must be more than 0 and at most 64 beats."))
    };
    Ok(match generate {
        Generate::Euclid {
            steps,
            pulses,
            rotation,
            pitch,
            step_beats,
        } => Generator::Euclid(Euclid {
            steps: in_range("steps", steps, 1..=64)?,
            pulses: in_range("pulses", pulses, 0..=steps)?,
            rotation: rotation.unwrap_or(0),
            pitch: in_range("pitch", pitch, 0..=127)?,
            step: step("step_beats", step_beats, 0.25)?,
        }),
        Generate::Chords {
            degrees,
            chord,
            inversion,
            octave,
            length_beats,
        } => {
            if degrees.is_empty() || degrees.iter().any(|d| !(1..=14).contains(d)) {
                return Err("Give one or more `degrees` from 1 to 14.".into());
            }
            Generator::Chords(Chords {
                degrees,
                kind: match chord {
                    ChordType::Triad => ChordKind::Triad,
                    ChordType::Seventh => ChordKind::Seventh,
                },
                inversion: in_range("inversion", inversion.unwrap_or(0), 0..=3)?,
                octave: in_range("octave", octave.unwrap_or(4), 0..=8)?,
                length: step("length_beats", length_beats, 4.0)?,
            })
        }
        Generate::Melody {
            step_beats,
            low,
            high,
            rests_percent,
            seed,
        } => {
            let low = in_range("low", low.unwrap_or(60), 0..=127)?;
            Generator::Melody(Melody {
                step: step("step_beats", step_beats, 0.5)?,
                low,
                high: in_range("high", high.unwrap_or(72), low..=127)?,
                rests: in_range("rests_percent", rests_percent.unwrap_or(20.0), 0.0..=100.0)?
                    / 100.0,
                seed: seed.unwrap_or(1),
            })
        }
        Generate::Bass {
            chords_clip,
            chords_track,
            chords_scene,
            step_beats,
            octaves,
        } => Generator::Bass {
            source: clip_ref(c, chords_clip, chords_track, chords_scene)?,
            step: step("step_beats", step_beats, 1.0)?,
            octaves: in_range("octaves", octaves.unwrap_or(1), 0..=4)?,
        },
    })
}

fn notes_generate(c: &mut Controller, args: NotesGenerateArgs) -> Result<Value, String> {
    let clip = clip_ref(c, args.clip, args.track, args.scene)?;
    let generator = generator(c, args.generate)?;
    let (_, midi) = c.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
    let start = args.from_beat.map_or(0.0, ticks);
    let end = args.to_beat.map_or(midi.length(), ticks);
    if start < 0.0 {
        return Err("`from_beat` must be 0 or more.".into());
    }
    let notes = c.generate_notes(clip, &generator, start, end, !args.add)?;
    Ok(json!({ "generator": generator.label(), "new_notes": notes_json(&notes) }))
}

fn scale_set(c: &mut Controller, args: ScaleArgs) -> Result<Value, String> {
    let scale = match (args.root, args.scale) {
        (None, None) => None,
        (Some(root), Some(scale)) => Some(console::parse_scale(&root, &scale)?),
        _ => return Err("Give `root` and `scale`, or neither for no scale.".into()),
    };
    c.set_project_scale(scale);
    Ok(json!(scale.map_or_else(
        || "The project has no scale.".to_owned(),
        |s| format!("Project scale: {}.", s.name())
    )))
}

/// Give the warp mode of a tool argument.
fn warp_mode(mode: WarpModeArg) -> sounder_model::WarpMode {
    match mode {
        WarpModeArg::Beats => sounder_model::WarpMode::Beats,
        WarpModeArg::Tones => sounder_model::WarpMode::Tones,
        WarpModeArg::Texture => sounder_model::WarpMode::Texture,
        WarpModeArg::RePitch => sounder_model::WarpMode::RePitch,
        WarpModeArg::Complex => sounder_model::WarpMode::Complex,
    }
}

fn scene_set(c: &mut Controller, args: SceneSetArgs) -> Result<Value, String> {
    let count = c.project().scenes().len();
    let scene = args
        .scene
        .checked_sub(1)
        .filter(|scene| *scene < count)
        .ok_or_else(|| {
            format!(
                "Scene {} does not exist. The project has {count} scenes.",
                args.scene
            )
        })?;
    if args.name.is_none()
        && args.tempo.is_none()
        && args.signature.is_none()
        && args.bars.is_none()
        && args.repeats.is_none()
    {
        return Err("Give `name`, `tempo`, `signature`, `bars` or `repeats`.".into());
    }
    if let Some(repeats) = args.repeats {
        c.set_scene_repeats(scene, repeats)?;
    }
    if let Some(bars) = args.bars {
        c.set_scene_bars(scene, (bars != 0).then_some(bars))?;
    }
    if let Some(name) = args.name {
        c.rename_scene(scene, &name)?;
    }
    if let Some(tempo) = args.tempo {
        c.set_scene_tempo(scene, (tempo != 0.0).then_some(tempo))?;
    }
    if let Some(text) = args.signature {
        let signature = match text.trim() {
            "off" | "" => None,
            text => Some(console::parse_signature(text)?),
        };
        c.set_scene_signature(scene, signature)?;
    }
    Ok(scene_json(c, scene))
}

/// Give the settings of a scene as JSON.
fn scene_json(c: &Controller, scene: usize) -> Value {
    let Some(model) = c.project().scenes().get(scene) else {
        return Value::Null;
    };
    json!({
        "scene": scene + 1,
        "name": model.name,
        "tempo": model.tempo,
        "signature": model
            .time_signature()
            .map(|s| format!("{}/{}", s.numerator(), s.denominator())),
        "bars": c.line_bars(scene),
        "bars_auto": model.bars.is_none(),
        "repeats": model.repeat_count(),
    })
}

fn sampler_warp(c: &mut Controller, args: SamplerWarpArgs) -> Result<Value, String> {
    let track = TrackId(args.track);
    let index = args
        .sample
        .unwrap_or(1)
        .checked_sub(1)
        .ok_or("`sample` starts at 1.")?;
    let current = c
        .project()
        .track(track)
        .and_then(|t| t.instrument.as_ref())
        .and_then(|i| i.sample(index))
        .and_then(|s| s.warp);
    let mode = args.mode.map(warp_mode);
    match (args.on, args.bpm) {
        (Some(false), _) => c.set_sample_warp(track, index, None)?,
        (_, Some(bpm)) => {
            let mode = mode.or(current.map(|w| w.mode)).unwrap_or_default();
            c.set_sample_warp(
                track,
                index,
                Some(sounder_model::SampleWarp { tempo: bpm, mode }),
            )?;
        }
        (Some(true), None) if current.is_none() => {
            c.turn_sample_warp_on(track, index)?;
        }
        _ => {}
    }
    if let (Some(mode), Some(warp)) = (
        mode,
        c.project()
            .track(track)
            .and_then(|t| t.instrument.as_ref())
            .and_then(|i| i.sample(index))
            .and_then(|s| s.warp),
    ) && warp.mode != mode
    {
        c.set_sample_warp(
            track,
            index,
            Some(sounder_model::SampleWarp { mode, ..warp }),
        )?;
    }
    let warp = c
        .project()
        .track(track)
        .and_then(|t| t.instrument.as_ref())
        .and_then(|i| i.sample(index))
        .and_then(|s| s.warp);
    Ok(json!({
        "track": track.0,
        "sample": index + 1,
        "warp": warp.map(|w| json!({ "bpm": w.tempo, "mode": w.mode.name() })),
    }))
}

fn track_input(c: &mut Controller, args: TrackInputArgs) -> Result<Value, String> {
    let track = TrackId(args.track);
    if args.monitor.is_none() && args.resample_master.is_none() && args.midi_from_track.is_none() {
        return Err("Give `monitor`, `resample_master` or `midi_from_track`.".into());
    }
    if let Some(mode) = args.monitor {
        c.set_monitor(
            track,
            match mode {
                MonitorMode::In => Monitor::In,
                MonitorMode::Auto => Monitor::Auto,
                MonitorMode::Off => Monitor::Off,
            },
        )?;
    }
    if let Some(on) = args.resample_master {
        c.set_resample(track, on)?;
    }
    if let Some(source) = args.midi_from_track {
        let mut route = c
            .project()
            .track(track)
            .ok_or_else(|| format!("Track {track} does not exist."))?
            .midi_input
            .clone();
        route.track = (source != 0).then_some(TrackId(source));
        c.set_midi_input(track, route)?;
    }
    Ok(json!("Done."))
}

fn chain_instrument(c: &mut Controller, args: ChainInstrumentArgs) -> Result<Value, String> {
    let track = TrackId(args.track);
    let chain = args.chain.checked_sub(1).ok_or("Chains start at 1.")?;
    match console::parse_instrument(&args.instrument) {
        Ok(kind) => c.set_chain_instrument(track, chain, kind)?,
        Err(_) if args.instrument.contains('.') => {
            c.set_chain_plugin(track, chain, &args.instrument)?;
        }
        Err(message) => return Err(message),
    }
    Ok(json!("Done."))
}

fn clip_groove(c: &mut Controller, args: ClipGrooveArgs) -> Result<Value, String> {
    let clip = clip_ref(c, args.clip, args.track, args.scene)?;
    let index = args
        .groove
        .map(|n| n.checked_sub(1).ok_or("Grooves start at 1."))
        .transpose()?;
    let amounts = GrooveAmounts {
        quantize: 0.0,
        timing: in_range(
            "timing_percent",
            args.timing_percent.unwrap_or(100.0),
            0.0..=100.0,
        )? / 100.0,
        velocity: in_range(
            "velocity_percent",
            args.velocity_percent.unwrap_or(100.0),
            0.0..=100.0,
        )? / 100.0,
    };
    c.set_live_groove(clip, index, amounts)?;
    Ok(json!("Done."))
}

fn clip_stretch(c: &mut Controller, args: ClipStretchArgs) -> Result<Value, String> {
    let id = ClipId(args.clip);
    let warp = |c: &Controller| match c.project().clip(id).map(|(_, clip)| &clip.content) {
        Some(TimelineContent::Audio(audio)) => audio.warp,
        _ => None,
    };
    let before = warp(c);
    c.stretch_clip(id, args.factor)?;
    let (_, clip) = c.project().clip(id).ok_or("The clip is gone.")?;
    Ok(json!({
        "clip": args.clip,
        "start_beat": beats(clip.start()),
        "end_beat": beats(clip.end_on(&c.tempo_timeline_48k())),
        "warp_bpm": warp(c),
        "warp_turned_on": before.is_none() && warp(c).is_some(),
    }))
}

/// Give the index of a section or of a place from its number.
fn section_index(number: usize) -> Result<usize, String> {
    number
        .checked_sub(1)
        .ok_or_else(|| "Sections start at 1. `project_info` lists them.".to_owned())
}

fn section_move(c: &mut Controller, args: SectionPlaceArgs) -> Result<Value, String> {
    let before = match args.before {
        Some(number) => section_index(number)?,
        None => c.sections().len(),
    };
    c.move_section(section_index(args.section)?, before)?;
    Ok(json!({ "sections": sections_json(c) }))
}

fn section_duplicate(c: &mut Controller, args: SectionPlaceArgs) -> Result<Value, String> {
    let index = section_index(args.section)?;
    let before = args.before.map_or(Ok(index + 1), section_index)?;
    c.duplicate_section(index, before)?;
    Ok(json!({ "sections": sections_json(c) }))
}

fn section_delete(c: &mut Controller, args: SectionArgs) -> Result<Value, String> {
    c.delete_section(section_index(args.section)?)?;
    Ok(json!({ "sections": sections_json(c) }))
}

fn scenes_to_arrangement(
    c: &mut Controller,
    args: ScenesToArrangementArgs,
) -> Result<Value, String> {
    let count = c.project().scenes().len();
    let scenes = match args.scenes {
        None => (0..count).collect(),
        Some(list) => {
            let mut scenes = Vec::new();
            for number in list {
                let scene = number.checked_sub(1).filter(|s| *s < count);
                scenes.push(scene.ok_or_else(|| {
                    format!("Scene {number} does not exist. The project has {count} scenes.")
                })?);
            }
            scenes
        }
    };
    let part = match args.tracks {
        None => GridPart::Lines(scenes),
        Some(tracks) => {
            let mut cells = Vec::new();
            for track in tracks.into_iter().map(TrackId) {
                c.project()
                    .track(track)
                    .ok_or_else(|| format!("Track {track} is gone. Select another track."))?;
                let row = scenes.iter().map(|&scene| (track, scene));
                cells.extend(row.filter(|&(t, s)| c.project().slot(t, s).is_some()));
            }
            GridPart::Cells(cells)
        }
    };
    let place = match (args.replace, args.bar) {
        (Some(true), Some(_)) => return Err("Give `bar` or `replace`, not both.".into()),
        (Some(true), None) => ArrangePlace::Replace,
        (_, Some(0)) => return Err("Bars start at 1.".into()),
        (_, Some(bar)) => ArrangePlace::Bar(bar),
        _ => ArrangePlace::End,
    };
    let made = c.copy_to_arrangement(&part, place)?;
    let clips: Vec<Value> = (made.clips.iter())
        .map(|&(track, clip, start, end)| {
            json!({
                "clip": clip.0,
                "track": track.0,
                "start_beat": beats(start),
                "end_beat": beats(end),
            })
        })
        .collect();
    Ok(json!({
        "text": made.text,
        "copy": made.copy.map(|path| path.display().to_string()),
        "start_beat": beats(made.start),
        "end_beat": beats(made.end),
        "clips": clips,
        "sections": sections_json(c),
    }))
}

fn section_to_scene(c: &mut Controller, args: &SectionArgs) -> Result<Value, String> {
    let line = c.section_to_line(section_index(args.section)?)?;
    let mut scene = scene_json(c, line.scene);
    scene["text"] = json!(line.text);
    Ok(scene)
}

fn clip_warp(c: &mut Controller, args: ClipWarpArgs) -> Result<Value, String> {
    let clip = clip_ref(c, args.clip, args.track, args.scene)?;
    if args.warp.is_none()
        && args.bpm.is_none()
        && args.mode.is_none()
        && args.bars.is_none()
        && args.quantize.is_none()
    {
        return Err("Give `warp`, `bpm`, `bars`, `mode` or `quantize`.".into());
    }
    if args.warp == Some(false) && (args.bpm.is_some() || args.bars.is_some()) {
        return Err("Give `bpm` or `bars` only with warp on.".into());
    }
    if args.bpm.is_some() && args.bars.is_some() {
        return Err("Give `bpm` or `bars`, not both.".into());
    }
    if args.strength.is_some() && args.quantize.is_none() {
        return Err("Give `strength` only with `quantize`.".into());
    }
    if let Some(mode) = args.mode {
        let mode = warp_mode(mode);
        match clip {
            ClipRef::Timeline(id) => c.set_warp_mode(id, mode)?,
            ClipRef::Slot(track, scene) => c.set_slot_warp_mode(track, scene, mode)?,
        }
    }
    if let Some(bars) = args.bars {
        let bpm = c.set_warp_bars(clip, bars)?;
        return quantize(c, clip, &args)
            .map(|hits| json!({ "warp_bpm": bpm, "quantized_hits": hits }));
    }
    if args.quantize.is_some() && args.warp.is_none() && args.bpm.is_none() {
        let hits = quantize(c, clip, &args)?;
        return Ok(json!({ "quantized_hits": hits }));
    }
    let warp = match (args.warp, args.bpm) {
        (_, Some(bpm)) => Some(Some(bpm)),
        (Some(false), None) => Some(None),
        (Some(true), None) => {
            let bpm = match clip {
                ClipRef::Timeline(id) => c.turn_warp_on(id)?,
                ClipRef::Slot(track, scene) => c.turn_slot_warp_on(track, scene)?,
            };
            return Ok(json!({ "warp_bpm": bpm }));
        }
        (None, None) => None,
    };
    if let Some(bpm) = warp {
        match clip {
            ClipRef::Timeline(id) => c.set_warp(id, bpm)?,
            ClipRef::Slot(track, scene) => c.set_slot_warp(track, scene, bpm)?,
        }
    }
    if args.quantize.is_some() {
        let hits = quantize(c, clip, &args)?;
        return Ok(json!({ "quantized_hits": hits }));
    }
    Ok(json!("Done."))
}

/// Run the `quantize` part of `clip_warp`: give the number of hits on the
/// grid, or `None` without `quantize`.
fn quantize(
    c: &mut Controller,
    clip: ClipRef,
    args: &ClipWarpArgs,
) -> Result<Option<usize>, String> {
    let Some(grid) = args.quantize else {
        return Ok(None);
    };
    let ClipRef::Timeline(id) = clip else {
        return Err("`quantize` is for timeline clips. Slot clips have no warp markers.".into());
    };
    let strength = args.strength.unwrap_or(100.0);
    if !(0.0..=100.0).contains(&strength) {
        return Err("`strength` must be 0 to 100.".into());
    }
    let quarter = f64::from(sounder_core::time::TICKS_PER_QUARTER);
    let step = match grid {
        AudioGridArg::Quarter => quarter,
        AudioGridArg::Eighth => quarter / 2.0,
        AudioGridArg::Sixteenth => quarter / 4.0,
        AudioGridArg::ThirtySecond => quarter / 8.0,
    };
    c.quantize_audio(id, step, (strength / 100.0) as f32)
        .map(Some)
}

fn plugin_restart(c: &mut Controller, args: PluginRestartArgs) -> Result<Value, String> {
    let owner = match (args.device, args.track) {
        (Some(device), None) => Owner::Device(DeviceId(device)),
        (None, Some(track)) => Owner::Instrument(TrackId(track)),
        _ => return Err("Give `device` or `track`.".into()),
    };
    if args.defaults {
        c.restart_plugin_defaults(owner)?;
    } else {
        c.restart_plugin(owner)?;
    }
    Ok(json!("The plugin starts again."))
}

fn notes_write(c: &mut Controller, args: NotesWriteArgs) -> Result<Value, String> {
    let clip = clip_ref(c, args.clip, args.track, args.scene)?;
    if args.notes.len() > MAX_NOTES {
        return Err(format!("At most {MAX_NOTES} notes in one call."));
    }
    let (_, midi) = c
        .midi_clip(clip)
        .ok_or("The clip does not exist or is not a MIDI clip.")?;
    let new = args.notes.iter().map(note).collect::<Result<Vec<_>, _>>()?;
    let notes = match args.mode {
        NotesMode::Replace => new,
        NotesMode::Add => midi.notes().iter().copied().chain(new).collect(),
        NotesMode::Remove => {
            if let Some(index) = args.indices.iter().find(|i| **i >= midi.notes().len()) {
                return Err(format!("The clip has no note with the index {index}."));
            }
            midi.notes()
                .iter()
                .enumerate()
                .filter(|(i, _)| !args.indices.contains(i))
                .map(|(_, n)| *n)
                .collect()
        }
    };
    let count = notes.len();
    c.set_notes(clip, notes, "Notes")?;
    Ok(json!({ "clip": clip_json(clip), "notes": count }))
}

/// Make a note from the input.
fn note(args: &NoteArgs) -> Result<Note, String> {
    let velocity = args.velocity.unwrap_or(100);
    let chance = args.chance.unwrap_or(100);
    if args.pitch > 127 || !(1..=127).contains(&velocity) || !(1..=100).contains(&chance) {
        return Err(format!(
            "Note {}: the pitch must be 0 to 127, the velocity 1 to 127 and the chance 1 to 100.",
            args.pitch
        ));
    }
    if !args.start.is_finite() || args.start < 0.0 || !args.length.is_finite() || args.length <= 0.0
    {
        return Err(format!(
            "Note {}: the start must be 0 or more and the length more than 0 beats.",
            args.pitch
        ));
    }
    let mut note = Note::new(ticks(args.start), ticks(args.length), args.pitch, velocity);
    note.chance = chance;
    note.muted = args.muted.unwrap_or(false);
    for (kind, value) in [
        (OffsetKind::Pitch, args.pitch_offset),
        (OffsetKind::Pan, args.pan_offset),
        (OffsetKind::Decay, args.decay_offset),
    ] {
        let value = in_range(
            &format!("{}_offset", kind.name().to_lowercase()),
            value.unwrap_or(0),
            -kind.max()..=kind.max(),
        )?;
        note.offsets = note.offsets.with(kind, value);
    }
    Ok(note)
}

fn launch(c: &mut Controller, args: LaunchArgs) -> Result<Value, String> {
    let scenes = c.project().scenes().len();
    let scene = args.scene;
    if scene.is_some_and(|scene| scene == 0 || scene > scenes) {
        return Err(format!("The scene must be 1 to {scenes}."));
    }
    match (args.in_order, args.track) {
        (Some(_), Some(_)) => return Err("`in_order` plays full scenes: leave out `track`.".into()),
        (Some(true), None) => {
            c.play_lines(scene.map(|scene| scene - 1))?;
            return Ok(json!(
                "The scenes play in order. The arrangement is silent. The last scene stops the playback."
            ));
        }
        (Some(false), None) => {
            c.leave_line_order();
            return Ok(json!(
                "The order ends. The scene that plays goes on in a loop."
            ));
        }
        (None, _) => {}
    }
    let scene = scene.ok_or("Give `scene`, or `in_order`.")?;
    match args.track {
        Some(track) => {
            c.project()
                .track(TrackId(track))
                .ok_or_else(|| format!("Track {track} is gone. Select another track."))?;
            let filled = c.project().slot(TrackId(track), scene - 1).is_some();
            if !c.launch_slot(TrackId(track), scene - 1) {
                return Ok(json!("The clip plays already. It goes on."));
            }
            c.release_slot(TrackId(track), scene - 1);
            if !filled {
                return Ok(json!("The slot is empty: the track stops."));
            }
        }
        None if !c.settings().playing && !c.line_starts(scene - 1) => {
            return Err(format!(
                "Scene {} has no clips: nothing starts. Add a clip to it first.",
                scene
            ));
        }
        None => c.launch_scene(scene - 1)?,
    }
    Ok(json!(
        "Launched. Only the clips of the Session grid play, the arrangement is silent."
    ))
}

/// Give a path in the form of the browser keys: without `.` and double slashes.
fn plain_path(path: &Path) -> PathBuf {
    path.components().collect()
}

/// Show or change the text notes of the project.
fn text_notes(c: &mut Controller, args: &NotesArgs) -> Result<Value, String> {
    let number = || args.note.ok_or("Give `note`: the number of the note.");
    let mut added = None;
    let mut summary = String::new();
    match args.action {
        NotesAction::List => {}
        NotesAction::Add => {
            let text = args.text.as_deref().ok_or("Give `text`.")?;
            if args.bar.is_some_and(|bar| !(1..=MAX_BARS).contains(&bar)) {
                return Err(format!("`bar` must be from 1 to {MAX_BARS}."));
            }
            let position = args.bar.map(|bar| c.tempo_timeline_48k().bar_tick(bar));
            let place = NotePlace {
                position,
                track: args.track.map(TrackId),
            };
            let id = c.add_note(text, place)?;
            added = Some(id);
            summary = format!("Note {id} added. ");
        }
        NotesAction::Done => {
            let id = number()?;
            c.set_note_done(id, true)?;
            summary = format!("Note {id} is done. ");
        }
        NotesAction::Remove => {
            let id = number()?;
            c.remove_note(id)?;
            summary = format!("Note {id} removed. ");
        }
    }
    let notes = c.notes();
    let items: Vec<Value> = notes
        .iter()
        .map(|note| {
            let place = c.place_of_note(note);
            json!({
                "note": note.id,
                "text": note.text,
                "done": note.done,
                "bar": place.position.map(|p| c.tick_bar(p)),
                "track": place.track.map(|id| id.0),
                "by_agent": note.by_agent,
            })
        })
        .collect();
    let (open, all) = (c.open_notes(), items.len());
    summary.push_str(&format!("{open} open of {all} notes."));
    let last = c.last_edits().map(|last| &last.names);
    Ok(json!({ "summary": summary, "items": items, "added": added, "last_edits": last }))
}

/// Give the candidates for an agent. An item without a row in the browser is marked: the
/// browser shows only the files of its folders.
fn candidates_answer(c: &Controller) -> Value {
    let folders = crate::settings::settings_path()
        .and_then(|path| crate::settings::Settings::load(&path).ok())
        .map(|settings| settings.user_folders)
        .unwrap_or_default();
    let own = [
        crate::demo::find_dir(),
        crate::impulses::find_dir(),
        crate::presets::factory_root(),
        crate::presets::user_root(),
    ];
    let folders: Vec<PathBuf> = folders
        .into_iter()
        .chain(own.into_iter().flatten())
        .collect();
    let shows = |key: &str| match key.split_once(':') {
        Some(("sample" | "kit" | "preset" | "track", path)) => {
            let path = Path::new(path);
            path.is_file() && folders.iter().any(|folder| path.starts_with(folder))
        }
        _ => true,
    };
    let keys = c.candidates().keys();
    let items: Vec<Value> = keys
        .iter()
        .map(|key| json!({ "key": key, "name": browser::key_name(key), "in_browser": shows(key) }))
        .collect();
    let mut summary = format!("{} of {MAX_CANDIDATES} candidates.", keys.len());
    let hidden = keys.iter().filter(|key| !shows(key)).count();
    if hidden > 0 {
        summary.push_str(&format!(
            " {hidden} show no row in the browser: the files are gone, or outside its folders."
        ));
    }
    json!({ "summary": summary, "items": items, "limit": MAX_CANDIDATES })
}

/// Read a browser category.
fn parse_category(text: &str) -> Result<Category, String> {
    Ok(match text {
        "instruments" => Category::Instruments,
        "midi_effects" => Category::MidiEffects,
        "audio_effects" => Category::AudioEffects,
        "plugins" => Category::Plugins,
        "presets" => Category::Presets,
        "tracks" => Category::Tracks,
        "kits" => Category::Kits,
        "samples" => Category::Samples,
        _ => {
            return Err(format!(
                "`{text}` is not a category. Use instruments, midi_effects, audio_effects, plugins, presets, tracks, kits or samples."
            ));
        }
    })
}

/// Give the place of `device_add`.
fn device_place(args: &DeviceAddArgs) -> Result<Place, String> {
    if let Some(device) = args.replace_device {
        return Ok(Place::Replace(Owner::Device(DeviceId(device))));
    }
    let position = args.position.map(|p| p.saturating_sub(1));
    match (args.track, args.channel.as_deref(), args.scene, args.pad) {
        (Some(track), None, Some(scene), None) if scene >= 1 => {
            Ok(Place::Slot(TrackId(track), scene - 1))
        }
        (Some(track), None, None, Some(pad)) if pad >= 1 => Ok(Place::Pad(TrackId(track), pad - 1)),
        (Some(track), None, None, None) => {
            Ok(Place::Chain(ChannelTarget::Track(TrackId(track)), position))
        }
        (None, Some("master"), None, None) => Ok(Place::Chain(ChannelTarget::Master, position)),
        (None, Some(text), None, None) => {
            let id = text
                .strip_prefix('r')
                .and_then(|n| n.parse().ok())
                .ok_or_else(|| {
                    format!(
                        "`{text}` is not a channel. Use `master` or a return track such as `r1`."
                    )
                })?;
            Ok(Place::Chain(ChannelTarget::Return(ReturnId(id)), position))
        }
        (None, None, None, None) => Ok(Place::NewTrack),
        _ => Err(
            "Give `track` (with `scene`, `pad` or `position`), or `channel`, or `replace_device`."
                .into(),
        ),
    }
}

/// Give all devices of the tracks, the return tracks and the master: ID, channel and name.
fn all_devices(c: &Controller) -> Vec<(DeviceId, String, String)> {
    let project = c.project();
    let mut list: Vec<(DeviceId, String, String)> = Vec::new();
    let mut add = |channel: String, devices: &[sounder_model::DeviceModel]| {
        list.extend(
            devices
                .iter()
                .map(|d| (d.id, channel.clone(), d.name().into_owned())),
        );
    };
    for track in project.tracks() {
        add(track.id.to_string(), &track.devices);
    }
    for ret in project.returns() {
        add(ret.id.to_string(), &ret.devices);
    }
    add(
        "master".into(),
        project.devices(ChannelTarget::Master).unwrap_or_default(),
    );
    list
}

/// The owner of parameters.
/// The owner of the parameters of `params_read` and `param_set`.
#[derive(Debug, Clone, Copy)]
pub(super) enum ParamOwner {
    /// A device.
    Device(DeviceId),
    /// The instrument of a track.
    Instrument(TrackId),
}

/// Give the owner of the input: `device`, or `track` for its instrument.
pub(super) fn param_owner(device: Option<u32>, track: Option<u32>) -> Result<ParamOwner, String> {
    match (device, track) {
        (Some(device), None) => Ok(ParamOwner::Device(DeviceId(device))),
        (None, Some(track)) => Ok(ParamOwner::Instrument(TrackId(track))),
        _ => Err("Give `device`, or `track` for the instrument of a track.".into()),
    }
}

/// The most changed parameters that the answer of a preset lists.
const MAX_PRESET_CHANGES: usize = 20;

/// Give the answer part of a preset that went into the device `owner`: the
/// preset name, the device and the parameters that changed (old and new
/// text, at most [`MAX_PRESET_CHANGES`]).
fn preset_answer(
    c: &Controller,
    owner: ParamOwner,
    path: &Path,
    infos: &[ParamInfo],
    old: &[f32],
    new: &[f32],
) -> Value {
    let changed: Vec<Value> = infos
        .iter()
        .zip(old.iter().zip(new))
        .filter(|(info, (a, b))| info.format(**a) != info.format(**b))
        .map(|(info, (a, b))| json!({ "param": info.name, "old": info.format(*a), "new": info.format(*b) }))
        .collect();
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut answer = json!({
        "name": name,
        "changed_count": changed.len(),
        "changed": changed.into_iter().take(MAX_PRESET_CHANGES).collect::<Vec<_>>(),
    });
    match owner {
        ParamOwner::Instrument(track) => {
            answer["track"] = json!(track.0);
            answer["device"] = json!(
                c.project()
                    .track(track)
                    .and_then(|t| t.instrument.as_ref())
                    .map_or_else(String::new, |i| match &i.plugin {
                        Some(plugin) => plugin.name.clone(),
                        None => browser::instrument_name(i.kind).to_owned(),
                    })
            );
        }
        ParamOwner::Device(id) => {
            answer["device_id"] = json!(id.0);
            let device = c.project().device(id).map(|d| d.name().into_owned());
            answer["device"] = json!(device.or_else(|| c.chain_patch_label(id)));
        }
    }
    answer
}

/// Give the parameter descriptions and the values of an owner.
/// Give the parameter infos of an owner and its values. A device of an older
/// project has fewer values than its kind has parameters now: the new
/// parameters get their defaults.
pub(super) fn params_of(
    c: &Controller,
    owner: ParamOwner,
) -> Result<(&'static [ParamInfo], Vec<f32>), String> {
    let (infos, mut values) = stored_params(c, owner)?;
    values.extend(infos.iter().skip(values.len()).map(|info| info.default));
    Ok((infos, values))
}

fn stored_params(
    c: &Controller,
    owner: ParamOwner,
) -> Result<(&'static [ParamInfo], Vec<f32>), String> {
    match owner {
        ParamOwner::Device(id) => {
            let params = c.device_param_list(id).zip(c.device_param_values(id));
            params
                .map(|(infos, values)| (infos, values.to_vec()))
                .ok_or_else(|| format!("Device {id} is gone. Select another device."))
        }
        ParamOwner::Instrument(track) => {
            let instrument = c
                .project()
                .track(track)
                .and_then(|t| t.instrument.as_ref())
                .ok_or_else(|| format!("Track {track} has no instrument."))?;
            Ok((
                sounder_engine::instrument_model_params(instrument),
                instrument.params.clone(),
            ))
        }
    }
}

fn params_read(c: &Controller, owner: ParamOwner) -> Result<Value, String> {
    let (infos, values) = params_of(c, owner)?;
    let knobs = patch_knobs(c, owner);
    let kind = match owner {
        ParamOwner::Device(id) => c.project().device(id).map(|device| device.kind),
        ParamOwner::Instrument(_) => None,
    };
    let list: Vec<Value> = infos
        .iter()
        .zip(values.iter().copied())
        .enumerate()
        .filter_map(|(i, (info, value))| {
            // A Sounder Patch shows only the knobs that it uses, with their names.
            let name = match knobs.as_ref().zip(knob_number(info.name)) {
                Some((knobs, k)) => knobs.get(k)?.clone()?,
                None => info.name.to_owned(),
            };
            let mut param = json!({
                "param": i + 1,
                "name": name,
                "section": info.group,
                "value": value,
                "text": info.format(value),
                "min": info.min,
                "max": info.max,
                "default": info.default,
                "unit": format!("{:?}", info.unit),
                "steps": info.steps,
            });
            if let Some(idle) = kind.and_then(|kind| idle_param(kind, &values, i)) {
                param["idle"] = json!(idle.reason);
            }
            Some(param)
        })
        .collect();
    Ok(json!(list))
}

/// Give the index of a panel knob parameter of a Sounder Patch (`Knob 3`
/// gives 2), or `None`.
fn knob_number(name: &str) -> Option<usize> {
    name.strip_prefix("Knob ")?
        .parse::<usize>()
        .ok()?
        .checked_sub(1)
}

/// Give the names of the panel knobs of a Sounder Patch owner, `None` for
/// a knob that the patch does not use and has no name (D113). Gives `None`
/// for other owners.
fn patch_knobs(c: &Controller, owner: ParamOwner) -> Option<Vec<Option<String>>> {
    let patch_owner = match owner {
        ParamOwner::Device(id) => crate::controller::PatchOwner::Device(id),
        ParamOwner::Instrument(track) => crate::controller::PatchOwner::Track(track),
    };
    let patch = c.patch(patch_owner).ok()?;
    let used = sounder_patch::panel::used_knobs(&patch);
    Some(
        used.iter()
            .enumerate()
            .map(|(k, used)| {
                let named = patch.knobs.get(k).is_some_and(|n| !n.is_empty());
                (*used || named).then(|| patch.knob_name(k))
            })
            .collect(),
    )
}

/// Give the `Knob N` parameter name of a knob name of a Sounder Patch
/// owner, so `param_set` takes the names of `params_read`.
fn patch_param_name(c: &Controller, owner: ParamOwner, param: &str) -> Option<String> {
    let knobs = patch_knobs(c, owner)?;
    let k = knobs.iter().position(|name| {
        name.as_deref()
            .is_some_and(|n| n.eq_ignore_ascii_case(param.trim()))
    })?;
    Some(format!("Knob {}", k + 1))
}

fn param_set(c: &mut Controller, args: ParamSetArgs) -> Result<Value, String> {
    let owner = param_owner(args.device, args.track)?;
    let (infos, _) = params_of(c, owner)?;
    let param = patch_param_name(c, owner, &args.param).unwrap_or_else(|| args.param.clone());
    let index = param_index(infos, &param)?;
    let info = infos[index];
    let value = param_value(&info, &args.value)?;
    let set = match owner {
        ParamOwner::Device(id) => c.set_device_param(id, index, value)?,
        ParamOwner::Instrument(track) => c.set_instrument_param(track, index, value)?,
    };
    let mut answer =
        json!({ "param": index + 1, "name": info.name, "value": set, "text": info.format(set) });
    if let ParamOwner::Device(id) = owner
        && let Some(device) = c.project().device(id)
        && let Some(idle) = idle_param(device.kind, &device.params, index)
    {
        answer["idle"] = json!(idle.reason);
    }
    Ok(answer)
}

/// Read a value of parameter `info`: a number in its unit, a text with
/// the unit (`800 Hz`) or a step name, or a bool.
pub(super) fn param_value(info: &ParamInfo, value: &Value) -> Result<f32, String> {
    match value {
        Value::Number(n) => n
            .as_f64()
            .map(|v| info.clamp(v as f32))
            .ok_or_else(|| "The value is not a number.".to_owned()),
        Value::String(text) => info.parse(text).ok_or_else(|| {
            if info.steps.is_empty() {
                format!("`{text}` is not a value of {}.", info.name)
            } else {
                format!(
                    "`{text}` is not a value of {}. Use one of: {}.",
                    info.name,
                    info.steps.join(", ")
                )
            }
        }),
        Value::Bool(on) => Ok(f32::from(u8::from(*on))),
        _ => Err("The value must be a number or a text.".into()),
    }
}

/// Find a parameter by number (1 is the first) or by name (case is ignored).
pub(super) fn param_index(infos: &[ParamInfo], param: &str) -> Result<usize, String> {
    let param = param.trim();
    if let Ok(number) = param.parse::<usize>() {
        return (1..=infos.len())
            .contains(&number)
            .then(|| number - 1)
            .ok_or_else(|| format!("The parameter number must be 1 to {}.", infos.len()));
    }
    if let Some(index) = infos
        .iter()
        .position(|i| i.name.eq_ignore_ascii_case(param))
        .or_else(|| sounder_dsp::effects::eq::old_name(infos, param))
    {
        return Ok(index);
    }
    let lower = param.to_lowercase();
    let matches: Vec<usize> = (0..infos.len())
        .filter(|i| infos[*i].name.to_lowercase().contains(&lower))
        .collect();
    match matches.as_slice() {
        [index] => Ok(*index),
        [] => Err(format!("No parameter `{param}`. Use params_read.")),
        _ => Err(format!(
            "`{param}` fits more than one parameter: {}. Give the number.",
            matches
                .iter()
                .map(|i| infos[*i].name)
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

fn modulation_set(c: &mut Controller, args: ModulationArgs) -> Result<Value, String> {
    let target = AutomationTarget::parse(&args.target).ok_or_else(|| {
        format!(
            "`{}` is not a modulation target. Use volume, pan, send:r1, d3:2 or inst:4.",
            args.target
        )
    })?;
    let amount = match args.amount {
        Some(amount) if !amount.is_finite() || !(-1.0..=1.0).contains(&amount) => {
            return Err("The amount must be from -1 to 1.".into());
        }
        amount => amount.map(|a| a as f32),
    };
    if amount.is_none() && args.bipolar.is_some() {
        return Err(
            "Give the amount with `bipolar`: a call without an amount removes the target.".into(),
        );
    }
    let device = DeviceId(args.device);
    c.set_modulation(device, target, amount)?;
    if let Some(bipolar) = args.bipolar {
        c.set_modulation_polarity(device, target, bipolar)?;
    }
    let name = c
        .modulation_target_name(device, target)
        .unwrap_or_else(|| target.to_string());
    let modulator = c.device_label(device);
    Ok(json!(match amount {
        Some(amount) => format!("{modulator} moves {name} by {:.0} %.", amount * 100.0),
        None => format!("{modulator} does not move {name} now."),
    }))
}

/// Read the owner and the target of an automation tool.
fn automation_owner(
    args: &AutomationArgs,
) -> Result<(sounder_model::AutomationOwner, AutomationTarget), String> {
    let owner = console::parse_owner(&args.owner)?;
    let target = AutomationTarget::parse(&args.target).ok_or_else(|| {
        format!(
            "`{}` is not an automation target. Use volume, pan, mute, xfade, send:r1, d3:2 or inst:4.",
            args.target
        )
    })?;
    Ok((owner, target))
}

fn automation_read(c: &Controller, args: &AutomationArgs) -> Result<Value, String> {
    let (owner, target) = automation_owner(args)?;
    let lanes = c
        .project()
        .lanes(owner)
        .ok_or("The owner does not exist.")?;
    let points: Vec<Value> = sounder_model::automation::lane(lanes, target)
        .map(|lane| {
            lane.envelope
                .points()
                .iter()
                .map(|p| json!({ "beat": beats(p.tick), "value": p.value }))
                .collect()
        })
        .unwrap_or_default();
    // D14: the name of the target and its value without automation (the fader or the knob).
    let info = c
        .target_info(owner.channel(), target)
        .ok_or_else(|| format!("The {} has no {target}.", owner.channel()))?;
    let value = c.target_value(owner.channel(), target);
    // The name for people has no ID, but the agent finds its device by the ID.
    let name = match target {
        AutomationTarget::Device(id, _) => format!("{id} {}", info.name()),
        _ => info.name(),
    };
    Ok(json!({
        "target": name,
        "value": value,
        "value_text": value.map(|v| info.scale.format(v)),
        "points": points,
    }))
}

fn automation_write(c: &mut Controller, args: AutomationArgs) -> Result<Value, String> {
    let (owner, target) = automation_owner(&args)?;
    if args.points.len() > MAX_NOTES {
        return Err(format!("At most {MAX_NOTES} points in one call."));
    }
    // A device or instrument parameter takes the texts of param_set (D115).
    let param = match c.target_info(owner.channel(), target).map(|i| i.scale) {
        Some(crate::controller::ValueScale::Param(info)) => Some(info),
        _ => None,
    };
    let read_value = |value: &Value| match value {
        Value::Number(n) => n
            .as_f64()
            .map(|v| v as f32)
            .ok_or_else(|| "The value is not a number.".to_owned()),
        Value::String(text) => match param {
            Some(info) => param_value(info, value),
            None => console::parse_automation_value(text),
        },
        Value::Bool(on) => Ok(f32::from(u8::from(*on))),
        _ => Err("A value must be a number or a text.".to_owned()),
    };
    if let Some(shape) = &args.shape {
        if !args.points.is_empty() || args.replace {
            return Err("Give `shape`, or `points` with `replace`, not both.".to_owned());
        }
        return automation_shape(c, &args, (owner, target), shape, read_value);
    }
    let points = args
        .points
        .iter()
        .map(|p| {
            let value = read_value(&p.value)?;
            if !p.beat.is_finite() || p.beat < 0.0 {
                return Err("A beat must be 0 or more.".to_owned());
            }
            Ok((ticks(p.beat), value))
        })
        .collect::<Result<Vec<_>, String>>()?;
    if args.replace
        && c.project()
            .lanes(owner)
            .is_some_and(|l| sounder_model::automation::lane(l, target).is_some())
    {
        c.clear_automation(owner, Some(target))?;
    }
    for (tick, value) in points {
        c.add_automation_point(owner, target, tick, value)?;
    }
    automation_read(c, &args)
}

/// Write the shape of `automation_write`.
fn automation_shape(
    c: &mut Controller,
    args: &AutomationArgs,
    (owner, target): (sounder_model::AutomationOwner, AutomationTarget),
    shape: &ShapeArgs,
    read_value: impl Fn(&Value) -> Result<f32, String>,
) -> Result<Value, String> {
    let range = (ticks(shape.from), ticks(shape.to));
    let (low, high) = c
        .shape_values(owner, target, range)
        .ok_or_else(|| format!("The {} has no {target}.", owner.channel()))?;
    let value = |given: &Option<Value>, default| given.as_ref().map_or(Ok(default), &read_value);
    let edit = ShapeEdit {
        shape: match shape.kind {
            ShapeKind::RampUp => AutomationShape::RampUp,
            ShapeKind::RampDown => AutomationShape::RampDown,
            ShapeKind::Saw => AutomationShape::Saw,
            ShapeKind::Triangle => AutomationShape::Triangle,
            ShapeKind::Sine => AutomationShape::Sine,
            ShapeKind::Square => AutomationShape::Square,
            ShapeKind::Pump => AutomationShape::Pump,
        },
        range,
        cycle: ticks(shape.cycle.unwrap_or(1.0)),
        values: Some((value(&shape.low, low)?, value(&shape.high, high)?)),
    };
    c.write_automation_shape(owner, target, edit)?;
    automation_read(c, args)
}

/// Remove the oldest files of `dir` whose names start with `prefix` and end
/// with `suffix`, so that at most `keep` of them stay. Files of the last minute
/// ([`FRESH`]) and other files do not change.
pub(super) fn remove_old_files(dir: &Path, prefix: &str, suffix: &str, keep: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut renders: Vec<(SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with(prefix) && name.ends_with(suffix)
        })
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            meta.is_file()
                .then(|| (meta.modified().unwrap_or(UNIX_EPOCH), entry.path()))
        })
        .collect();
    if renders.len() <= keep {
        return;
    }
    // The newest first, by time and then by name for files of the same second.
    renders.sort_by(|a, b| b.cmp(a));
    for (time, path) in renders.drain(keep..) {
        // Another render can use the same folder now: it still reads its files.
        if time.elapsed().is_ok_and(|age| age < FRESH) {
            continue;
        }
        if let Err(e) = std::fs::remove_file(&path) {
            tracing::warn!("Cannot remove the old file {}: {e}", path.display());
        }
    }
}

/// Check that a render is at most [`tools::MAX_RENDER_SECONDS`] long.
pub(super) fn check_render_length(
    c: &Controller,
    range: ExportRange,
    content: ExportContent,
    tail: f64,
) -> Result<(), String> {
    let seconds_per_tick = 60.0 / c.settings().tempo / f64::from(TICKS_PER_QUARTER);
    let seconds = match content {
        ExportContent::SessionClips => {
            let clips = c
                .project()
                .tracks()
                .iter()
                .flat_map(|t| t.slots.iter().flatten())
                .count();
            if clips > tools::MAX_RENDER_CLIPS {
                return Err(format!(
                    "At most {} session clips in one render.",
                    tools::MAX_RENDER_CLIPS
                ));
            }
            // Each slot clip renders one time: the files together hold all lengths.
            crate::project_io::session_clips_ticks(c.project(), c.settings().tempo)
                * seconds_per_tick
        }
        _ => {
            let (start, end) = range_ticks(c.project(), c.settings(), range);
            (end - start) * seconds_per_tick
        }
    };
    if seconds + tail > tools::MAX_RENDER_SECONDS {
        return Err(format!(
            "The render is {:.0} s long. At most {:.0} s: render a range of bars.",
            seconds + tail,
            tools::MAX_RENDER_SECONDS
        ));
    }
    Ok(())
}

/// Tell if a browser entry is in a category of `browser_search`. The category
/// `plugins` also gives the plugin instruments that the browser shows with the
/// built-in instruments (the Sounder synths).
fn in_category(entry: &browser::Entry, category: Category) -> bool {
    entry.category == category
        || (category == Category::Plugins && entry.item.key().starts_with("plugin:"))
}

/// Give the facts of a preset file for `preset_info`.
fn preset_info(path: &Path) -> Result<Value, String> {
    let preset = crate::presets::read(path)?;
    let label = crate::presets::builtin_label(&preset.plugin_id);
    let params: Option<&[ParamInfo]> = label.and_then(|l| {
        sounder_model::InstrumentKind::parse(l)
            .map(sounder_engine::instrument_params)
            .or_else(|| sounder_model::DeviceKind::parse(l).map(sounder_engine::device_params))
    });
    let mut answer = json!({
        "name": preset.name,
        "device": label.map_or_else(|| preset.plugin_id.clone(), str::to_owned),
        "tags": crate::presets::all_tags(path, preset.tags.clone()),
        "description": crate::presets::description(path),
        "factory": crate::presets::factory_root().is_some_and(|root| path.starts_with(root)),
    });
    match (params, &preset.state) {
        (Some(params), Some(state)) => {
            let values = crate::presets::decode_values(params, state)?;
            let changed: Vec<Value> = params
                .iter()
                .zip(&values)
                .filter(|(info, v)| info.format(**v) != info.format(info.default))
                .map(|(info, v)| json!({ "param": info.name, "value": info.format(*v), "default": info.format(info.default) }))
                .collect();
            answer["changed_count"] = json!(changed.len());
            answer["changed"] = json!(changed);
        }
        _ => {
            answer["parameters"] = json!(
                "The preset holds the state of a plugin: read its parameters with params_read after device_add, or hear it with preset_preview."
            );
        }
    }
    if let Some(rack) = &preset.rack {
        answer["chains"] = json!(
            rack.chains
                .iter()
                .map(|chain| chain.name.clone())
                .collect::<Vec<_>>()
        );
    }
    Ok(answer)
}

#[cfg(test)]
pub(super) mod tests {
    use sounder_model::InstrumentKind;

    use super::*;

    #[test]
    fn a_launch_tells_the_source_and_an_empty_scene_does_not_start() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }));
        c.add_scene("Intro");
        let source = |agent: &mut Agent, c: &mut Controller| {
            let Answer::Json(info) = call(agent, c, "project_info", json!({})) else {
                panic!("project_info gives JSON");
            };
            info.get("result").unwrap_or(&info)["source"].clone()
        };
        assert_eq!(source(&mut agent, &mut c), "arrangement");
        let empty = call(&mut agent, &mut c, "launch", json!({ "scene": 1 }));
        assert!(format!("{empty:?}").contains("has no clips"), "{empty:?}");
        c.report_source_for_tests(sounder_engine::Source::Grid, true, 0.0);
        assert_eq!(source(&mut agent, &mut c), "session");
    }

    /// Phase 157: the agent sees and edits the song without the sound that a person
    /// tries, and its step does not hold it.
    #[test]
    fn an_agent_call_ends_a_try() {
        use crate::controller::{Place, TryRequest, TrySound, TryView};
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        c.try_sound(TryRequest {
            sound: TrySound::Default,
            name: "Default MIDI track".into(),
            place: Place::NewTrack,
            view: TryView::Window,
            chord: false,
        })
        .unwrap();
        assert_eq!(c.project().tracks().len(), 1);
        // The candidates are not in the song: the person goes on with the try.
        let add = json!({ "action": "add", "keys": ["effect:eq"] });
        call(&mut agent, &mut c, "candidates", add);
        assert_eq!(c.candidates().keys(), ["effect:eq"]);
        // The text notes are not in the song either. The track of the try has no note.
        let add = json!({ "action": "add", "text": "too loud", "track": 1 });
        let answer = call(&mut agent, &mut c, "notes", add);
        assert!(matches!(answer, Answer::Error(_)), "{answer:?}");
        let add = json!({ "action": "add", "text": "too loud", "bar": 3 });
        call(&mut agent, &mut c, "notes", add);
        assert_eq!(c.open_notes(), 1);
        assert!(c.trying().is_some());
        call(&mut agent, &mut c, "track_add", json!({ "kind": "audio" }));
        assert!(c.trying().is_none());
        assert_eq!(c.project().tracks().len(), 1, "only the track of the agent");
        assert!(!c.project().tracks()[0].is_midi());
        assert_eq!(c.history_depth(), 1);
    }

    /// L-4 to L-6: the order, the song from the scenes, and a scene from a section.
    #[test]
    fn scenes_play_in_order_and_go_into_the_arrangement_and_back() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }));
        let none = json!({ "in_order": true });
        let empty = call(&mut agent, &mut c, "launch", none);
        assert!(matches!(empty, Answer::Error(_)), "{empty:?}");
        for (row, name) in ["Intro", "Verse"].into_iter().enumerate() {
            c.add_scene(name);
            c.insert_midi_clip(TrackId(1), row, Some(2)).unwrap();
        }
        let mut json =
            |c: &mut Controller, tool: &str, args: Value| match call(&mut agent, c, tool, args) {
                Answer::Json(answer) => answer.get("result").unwrap_or(&answer).clone(),
                other => panic!("{tool}: {other:?}"),
            };
        json(&mut c, "launch", json!({ "in_order": true, "scene": 2 }));
        assert!(c.sent.join(" ").contains("PlayLines(Some(1))"));
        json(&mut c, "launch", json!({ "in_order": false }));
        assert!(c.sent.join(" ").contains("LeaveOrder"));
        json(&mut c, "scene_set", json!({ "scene": 2, "repeats": 2 }));
        let song = json(&mut c, "scenes_to_arrangement", json!({}));
        assert_eq!(song["end_beat"], 24.0, "{song}");
        assert_eq!(song["sections"][1]["name"], "Verse", "{song}");
        assert_eq!(song["clips"].as_array().unwrap().len(), 2, "{song}");
        let args = json!({ "scenes": [2], "tracks": [1], "bar": 9 });
        let cell = json(&mut c, "scenes_to_arrangement", args);
        assert_eq!(
            (&cell["start_beat"], &cell["end_beat"]),
            (&json!(32.0), &json!(40.0))
        );
        assert_eq!(cell["copy"], Value::Null, "nothing goes away: {cell}");
        let song = json(&mut c, "scenes_to_arrangement", json!({ "replace": true }));
        assert_eq!(c.project().tracks()[0].clips.len(), 2);
        let copy = std::path::Path::new(song["copy"].as_str().unwrap());
        assert!(copy.is_file(), "the copy from before the replace: {song}");
        let scene = json(&mut c, "section_to_scene", json!({ "section": 2 }));
        assert_eq!((&scene["scene"], &scene["bars"]), (&json!(3), &json!(4)));
        assert_eq!(scene["name"], "Verse 2");
        // One call is one undo step.
        json(&mut c, "undo", json!({}));
        assert_eq!(c.project().scenes().len(), 2);
    }

    #[test]
    fn a_preset_on_an_instrument_names_the_device_and_the_changes() {
        // An agent cannot hear a preset: before, `device_add` gave an empty
        // list for a preset that went into the instrument of a track.
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }));
        let path = crate::presets::factory_root()
            .expect("the factory presets")
            .join("builtin.synth2")
            .join("Kick.sounderpreset");
        let key = format!("preset:{}", path.display());
        let answer = call(
            &mut agent,
            &mut c,
            "device_add",
            json!({ "key": key, "track": 1 }),
        );
        let Answer::Json(answer) = answer else {
            panic!("device_add gives JSON: {answer:?}");
        };
        let preset = &answer.get("result").unwrap_or(&answer)["preset"];
        assert_eq!(preset["name"], "Kick", "{answer}");
        assert_eq!(preset["track"], 1, "{answer}");
        assert_eq!(preset["device"], "Synth", "{answer}");
        let changed = preset["changed"].as_array().expect("a list of changes");
        assert!(!changed.is_empty() && changed.len() <= 20, "{answer}");
        assert!(
            changed
                .iter()
                .all(|p| p["param"].is_string() && p["old"] != p["new"])
        );
        assert!(preset["changed_count"].as_u64().unwrap() >= changed.len() as u64);
    }

    #[test]
    fn params_read_gives_the_used_knobs_of_a_patch_with_their_names() {
        // D113: a Sounder Patch effect gave "Knob 1" to "Knob 16".
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }));
        call(
            &mut agent,
            &mut c,
            "device_add",
            json!({ "key": "effect:patchfx", "track": 1 }),
        );
        let device = c.project().track(TrackId(1)).unwrap().devices[0].id;
        let owner = crate::controller::PatchOwner::Device(device);
        c.load_patch(owner, "factory:Spectral smear").unwrap();
        let Answer::Json(read) = call(
            &mut agent,
            &mut c,
            "params_read",
            json!({ "device": device.0 }),
        ) else {
            panic!("params_read gives JSON");
        };
        let read = read.get("result").unwrap_or(&read);
        let names: Vec<&str> = read
            .as_array()
            .expect("a list")
            .iter()
            .filter_map(|p| p["name"].as_str())
            .collect();
        assert_eq!(
            names,
            ["Blur", "Shift", "Freeze", "Whisper", "Mix"],
            "{read}"
        );
        // param_set takes the knob names.
        let Answer::Json(set) = call(
            &mut agent,
            &mut c,
            "param_set",
            json!({ "device": device.0, "param": "Mix", "value": 0.25 }),
        ) else {
            panic!("param_set gives JSON");
        };
        let set = set.get("result").unwrap_or(&set);
        assert_eq!(set["param"], 5, "{set}");
    }

    /// RP-2: the texts of an amount. A number stays the stored value.
    #[test]
    fn param_set_reads_percent_and_stored_values() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        let mut ask = |tool: &str, args: Value| json_of(call(&mut agent, &mut c, tool, args));
        ask("track_add", json!({ "kind": "midi" }));
        ask("device_add", json!({ "key": "effect:reverb", "track": 1 }));
        for (value, wanted, text) in [
            (json!("50 %"), 0.5, "50 %"),
            (json!("0.8"), 0.8, "80 %"),
            (json!("50"), 0.5, "50 %"),
            (json!("30%"), 0.3, "30 %"),
            (json!("0.5"), 0.5, "50 %"),
            (json!("1"), 1.0, "100 %"),
            (json!("1 %"), 0.01, "1 %"),
            (json!(0.5), 0.5, "50 %"),
            (json!(50), 1.0, "100 %"),
        ] {
            let set = ask(
                "param_set",
                json!({ "device": 1, "param": "Mix", "value": value }),
            );
            assert_eq!(set["text"], text, "{value}: {set}");
            let got = set["value"].as_f64().unwrap();
            assert!((got - wanted).abs() < 1e-6, "{value}: {set}");
        }
        // The same texts are points of a lane.
        let index = sounder_engine::device_params(sounder_engine::DeviceKind::Reverb)
            .iter()
            .position(|info| info.name == "Mix")
            .unwrap();
        let written = ask(
            "automation_write",
            json!({ "owner": "1", "target": format!("d1:{}", index + 1),
                "points": [{ "beat": 0, "value": "40 %" }, { "beat": 4, "value": "0.7" }] }),
        );
        let points = written["points"].as_array().unwrap();
        let values: Vec<f64> = points.iter().filter_map(|p| p["value"].as_f64()).collect();
        assert!(
            (values[0] - 0.4).abs() < 1e-6 && (values[1] - 0.7).abs() < 1e-6,
            "{written}"
        );
    }

    /// RP-3: an agent reaches each parameter, and reads why it does nothing now.
    #[test]
    fn a_band_that_does_not_run_tells_the_reason() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        let mut ask = |tool: &str, args: Value| json_of(call(&mut agent, &mut c, tool, args));
        ask("track_add", json!({ "kind": "midi" }));
        ask(
            "device_add",
            json!({ "key": "effect:distortion", "track": 1 }),
        );
        let mut idle = |name: &str| {
            let read = ask("params_read", json!({ "device": 1 }));
            let list = read.as_array().expect("a list").clone();
            assert_eq!(list.len(), sounder_dsp::effects::distortion::PARAMS.len());
            let param = list.into_iter().find(|p| p["name"] == name).unwrap();
            param.get("idle").cloned()
        };
        assert_eq!(idle("Band 2 drive"), None);
        let reason = json!("Band 3 does not run: `Bands` is 2. Set `Bands` to 3 or more.");
        assert_eq!(idle("Band 3 drive"), Some(reason.clone()));
        let set = ask(
            "param_set",
            json!({ "device": 1, "param": "Band 3 drive", "value": "20 dB" }),
        );
        assert_eq!((&set["text"], &set["idle"]), (&json!("20.0 dB"), &reason));
        ask(
            "param_set",
            json!({ "device": 1, "param": "Bands", "value": "3" }),
        );
        let set = ask(
            "param_set",
            json!({ "device": 1, "param": "Band 3 drive", "value": 10 }),
        );
        assert_eq!(set.get("idle"), None);
    }

    #[test]
    fn project_info_names_a_group_track_a_group() {
        // D114: a group track had `kind: "audio"`.
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        call(&mut agent, &mut c, "track_add", json!({ "kind": "audio" }));
        call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }));
        let group = c.group_tracks(&[TrackId(1), TrackId(2)]).unwrap();
        let Answer::Json(info) = call(&mut agent, &mut c, "project_info", json!({})) else {
            panic!("project_info gives JSON");
        };
        let info = info.get("result").unwrap_or(&info);
        let kind = |id: TrackId| {
            info["tracks"]
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["track"] == id.0)
                .map(|t| t["kind"].clone())
        };
        assert_eq!(kind(group), Some(json!("group")), "{info}");
        assert_eq!(kind(TrackId(1)), Some(json!("audio")));
        assert_eq!(kind(TrackId(2)), Some(json!("midi")));
    }

    #[test]
    fn the_plugins_category_gives_the_plugin_instruments_too() {
        // D88: the Sounder synths are in the instruments of the browser, so the
        // category `plugins` was empty.
        let entry = browser::Entry {
            name: "Mono".into(),
            detail: String::new(),
            group: "Sounder synths".into(),
            category: Category::Instruments,
            item: browser::BrowserItem::Instrument(crate::controller::InstrumentChoice::Plugin(
                "org.sounder.mono".into(),
            )),
            tags: Vec::new(),
            badge: "",
        };
        assert!(in_category(&entry, Category::Plugins));
        assert!(in_category(&entry, Category::Instruments));
        assert!(!in_category(&entry, Category::AudioEffects));
    }

    #[test]
    fn a_device_of_an_older_project_shows_and_sets_its_new_parameters() {
        // The live companion run of phase 90: the limiter of a project from
        // before phase 87 has 4 values, so `params_read` hid "True peak".
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        let Answer::Json(added) = call(
            &mut agent,
            &mut c,
            "device_add",
            json!({ "key": "effect:limiter", "channel": "master" }),
        ) else {
            panic!("a limiter");
        };
        let added = added.get("result").unwrap_or(&added).clone();
        let id = added["new_devices"][0]["device"].as_u64().unwrap() as u32;
        c.truncate_device_params_for_tests(sounder_model::DeviceId(id), 4);
        let Answer::Json(params) = call(&mut agent, &mut c, "params_read", json!({ "device": id }))
        else {
            panic!("the parameters");
        };
        let params = params.as_array().unwrap();
        assert_eq!(params.len(), 5, "{params:?}");
        assert_eq!(params[4]["name"], "True peak");
        let answer = call(
            &mut agent,
            &mut c,
            "param_set",
            json!({ "device": id, "param": "True peak", "value": "On" }),
        );
        assert!(matches!(answer, Answer::Json(_)), "{answer:?}");
        assert_eq!(
            c.project()
                .device(sounder_model::DeviceId(id))
                .unwrap()
                .params[4],
            1.0
        );
    }

    #[test]
    fn an_agent_adds_and_reads_mod_kit_routes_with_the_console() {
        let mut c = crate::controller::offline_controller();
        let track = c
            .add_track(
                crate::controller::NewTrack::Midi(Some(
                    crate::controller::InstrumentChoice::Builtin(InstrumentKind::Synth2),
                )),
                None,
            )
            .unwrap();
        let mut agent = Agent::new(Roots::default());
        let line = format!(r#"mod {track} add "LFO 1" "Filter 1 cutoff" 0.4 bipolar"#);
        let answer = call(&mut agent, &mut c, "console", json!({ "line": line }));
        let Answer::Json(Value::String(text)) = answer else {
            panic!("a text: {answer:?}");
        };
        assert_eq!(text, "1: LFO 1 → Filter 1 cutoff +40 %, bipolar");
        let routes = c
            .mods(crate::controller::mods::ModOwner::Track(track))
            .unwrap()
            .mods
            .into_owned()
            .routes;
        assert_eq!(routes.len(), 1);
        assert!(routes[0].bipolar);
    }

    /// RP-9: the tools and the console give each modulator its own name, which stays.
    #[test]
    fn the_modulators_have_the_same_names_in_the_tools_and_the_console() {
        let mut c = crate::controller::offline_controller();
        let track = c.add_track(crate::controller::NewTrack::Audio, None);
        let track = track.unwrap();
        let mut agent = Agent::new(Roots::default());
        let mut console = |c: &mut Controller, line: &str| -> String {
            match call(&mut agent, c, "console", json!({ "line": line })) {
                Answer::Json(Value::String(text)) => text,
                other => panic!("a text: {other:?}"),
            }
        };
        let first = c.project().next_device_id();
        assert!(console(&mut c, &format!("addfx {track} lfo")).contains("LFO 1 on"));
        let second = c.project().next_device_id();
        assert!(console(&mut c, &format!("addfx {track} lfo")).contains("LFO 2 on"));
        console(&mut c, &format!("removefx {first}"));
        let list = console(&mut c, &format!("fx {track}"));
        assert!(list.contains(&format!("1. {second} LFO 2")), "{list}");
        assert!(console(&mut c, "mixer").contains(&format!("{second} LFO 2")));

        let info = project_info(&c);
        assert_eq!(info["tracks"][0]["devices"][0]["name"], "LFO 2");
        let args = json!({ "device": second.0, "target": "volume", "amount": 0.4 });
        let mut agent = Agent::new(Roots::default());
        let answer = call(&mut agent, &mut c, "modulation_set", args);
        assert!(format!("{answer:?}").contains("LFO 2 moves"), "{answer:?}");
        let groups = c.automation_groups(ChannelTarget::Track(track));
        assert!(groups.iter().any(|g| g.name == "LFO 2"));
    }

    /// RP-11: the tool sets the depth and the directions of a target in one undo step.
    #[test]
    fn the_modulation_tool_sets_the_directions() {
        let mut c = crate::controller::offline_controller();
        let track = c.add_track(crate::controller::NewTrack::Audio, None);
        let mut agent = Agent::new(Roots::default());
        let lfo = c.project().next_device_id().0;
        let line = json!({ "line": format!("addfx {} lfo", track.unwrap()) });
        call(&mut agent, &mut c, "console", line);
        let bipolar = |c: &Controller| {
            project_info(c)["tracks"][0]["devices"][0]["modulation"][0]["bipolar"].clone()
        };
        let mut set = |c: &mut Controller, args: Value| {
            format!("{:?}", call(&mut agent, c, "modulation_set", args))
        };
        set(
            &mut c,
            json!({ "device": lfo, "target": "volume", "amount": 0.4 }),
        );
        assert_eq!(bipolar(&c), json!(true));
        let steps = c.history_labels().0.len();
        let args = json!({ "device": lfo, "target": "volume", "amount": 0.3, "bipolar": false });
        set(&mut c, args);
        assert_eq!(bipolar(&c), json!(false));
        assert_eq!(c.history_labels().0.len(), steps + 1);
        // A call without `bipolar` keeps the directions.
        set(
            &mut c,
            json!({ "device": lfo, "target": "volume", "amount": 0.2 }),
        );
        assert_eq!(bipolar(&c), json!(false));
        let answer = set(
            &mut c,
            json!({ "device": lfo, "target": "volume", "bipolar": true }),
        );
        assert!(answer.contains("Give the amount"), "{answer}");
        assert_eq!(bipolar(&c), json!(false));
    }

    /// Run one tool call and give its answer.
    pub(crate) fn call(agent: &mut Agent, c: &mut Controller, tool: &str, args: Value) -> Answer {
        let (reply, answer) = tokio::sync::oneshot::channel();
        let Value::Object(args) = args else {
            panic!("the input is an object");
        };
        agent.handle(
            c,
            Call {
                tool: tool.into(),
                args,
                client: Some("Test agent".into()),
                reply,
                progress: Arc::default(),
            },
        );
        super::super::unwrap_answer(raw_answer(answer))
    }

    /// D-5: `track_set` with `pad` sets the mute and the solo of a drum pad,
    /// `project_info` lists them, and one call is one undo step.
    #[test]
    fn track_set_mutes_and_solos_a_drum_pad() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        let args = json!({ "kind": "midi", "instrument": "drums" });
        call(&mut agent, &mut c, "track_add", args);
        let track = c.project().tracks().last().unwrap().id;
        let depth = c.history_depth();
        let args = json!({ "track": track.0, "pad": 3, "mute": true, "solo": true });
        json_of(call(&mut agent, &mut c, "track_set", args));
        assert_eq!(c.history_depth(), depth + 1);
        let project = json_of(call(&mut agent, &mut c, "project_info", json!({})));
        let info = project["tracks"].as_array().unwrap().last().unwrap();
        assert_eq!(info["muted_pads"], json!([3]), "{info}");
        assert_eq!(info["soloed_pads"], json!([3]));
        assert_eq!(info["mute"], json!(false), "the track plays");
        for wrong in [
            json!({ "track": track.0, "pad": 17, "mute": true }),
            json!({ "track": track.0, "pad": 0, "mute": true }),
            json!({ "track": track.0, "pad": 3 }),
            json!({ "track": track.0, "pad": 3, "mute": true, "pan": 0.5 }),
        ] {
            let answer = call(&mut agent, &mut c, "track_set", wrong.clone());
            assert!(matches!(answer, Answer::Error(_)), "{wrong}: {answer:?}");
        }
        // The parameter name works too.
        let args = json!({ "track": track.0, "param": "Pad 3 Mute", "value": "Off" });
        json_of(call(&mut agent, &mut c, "param_set", args));
        assert!(!c.pad_mutes(track).unwrap().muted[2]);
        c.clear_pad_mutes(track).unwrap();
        let project = json_of(call(&mut agent, &mut c, "project_info", json!({})));
        let info = project["tracks"].as_array().unwrap().last().unwrap();
        assert!(info.get("muted_pads").is_none());
    }

    /// Wait for an answer in its envelope.
    fn raw_answer(answer: tokio::sync::oneshot::Receiver<Answer>) -> Answer {
        answer.blocking_recv().expect("an answer")
    }

    #[test]
    fn log_keeps_the_undo_depth_and_pause_blocks_calls() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        let start = c.history_depth();
        let answer = call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }));
        assert!(matches!(answer, Answer::Json(_)), "{answer:?}");
        call(&mut agent, &mut c, "project_info", json!({}));
        let lines: Vec<_> = agent.log().collect();
        assert_eq!(
            lines[0].undo_mark.and_then(|m| c.history_steps_to(m)),
            Some(1)
        );
        // A call that reads only makes no undo step.
        assert_eq!(lines[1].undo_mark, None);
        assert_eq!(agent.client(), Some("Test agent"));

        agent.set_paused(true);
        let answer = call(&mut agent, &mut c, "track_add", json!({ "kind": "audio" }));
        assert_eq!(answer, Answer::Error(PAUSED.into()));
        assert_eq!(c.history_depth(), start + 1);
        assert!(agent.log().last().unwrap().failed);
        agent.set_paused(false);
        assert!(matches!(
            call(&mut agent, &mut c, "project_info", json!({})),
            Answer::Json(_)
        ));
    }

    /// D69: the call count goes on after the log is full.
    #[test]
    fn the_call_count_goes_past_the_log_length() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        for _ in 0..LOG_LINES + 5 {
            call(&mut agent, &mut c, "project_info", json!({}));
        }
        assert_eq!(agent.log().count(), LOG_LINES);
        // Before phase 73 the status bar showed the log length: 20.
        assert_eq!(agent.calls(), LOG_LINES + 5);
    }

    #[test]
    fn clip_warp_sets_bars_and_quantizes_a_timeline_clip() {
        use sounder_model::{ClipModel, ClipParams, ClipSource};
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        // Four seconds with a click a little after each beat of 120 BPM.
        let mut samples = vec![0.0_f32; 192_000];
        for beat in 0..8 {
            let at = beat * 24_000 + if beat > 0 { 900 } else { 0 };
            for (i, sample) in samples[at..at + 200].iter_mut().enumerate() {
                *sample = 0.9 * (-(i as f32) / 40.0).exp();
            }
        }
        let buffer = sounder_core::buffer::AudioBuffer::new(48_000, vec![samples]);
        let id = c.add_audio_clip_for_test(ClipModel {
            source: ClipSource::Memory(Arc::new(buffer)),
            sample_rate: 48_000,
            params: ClipParams::full(192_000, 0.0, 48_000.0),
        });
        let args = json!({ "clip": id.0, "bars": 2.0, "quantize": "1/4", "strength": 100.0 });
        let answer = call(&mut agent, &mut c, "clip_warp", args);
        let Answer::Json(answer) = answer else {
            panic!("clip_warp gives JSON: {answer:?}");
        };
        assert_eq!(answer["warp_bpm"], 120.0, "{answer}");
        assert_eq!(answer["quantized_hits"], 7);
        let Answer::Json(info) = call(&mut agent, &mut c, "project_info", json!({})) else {
            panic!("project_info gives JSON");
        };
        assert_eq!(
            info["tracks"][0]["clips"][0]["warp"],
            "Warp 120.0 BPM, Beats"
        );
        let args = json!({ "clip": id.0, "warp": false, "bars": 2.0 });
        let answer = call(&mut agent, &mut c, "clip_warp", args);
        assert!(matches!(answer, Answer::Error(_)), "{answer:?}");
        let args = json!({ "clip": id.0, "strength": 50.0 });
        let answer = call(&mut agent, &mut c, "clip_warp", args);
        assert!(matches!(answer, Answer::Error(_)), "{answer:?}");
        let args = json!({ "clip": id.0, "quantize": "1/16", "strength": 150.0 });
        let answer = call(&mut agent, &mut c, "clip_warp", args);
        assert!(matches!(answer, Answer::Error(_)), "{answer:?}");
    }

    #[test]
    fn clip_warp_sets_the_warp_of_a_slot_and_project_info_gives_it() {
        use sounder_model::{ClipModel, ClipParams, ClipSource, SlotModel};
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        call(&mut agent, &mut c, "track_add", json!({ "kind": "audio" }));
        let track = c.project().tracks()[0].id;
        c.add_scene("one");
        let buffer = sounder_core::buffer::AudioBuffer::new(48_000, vec![vec![0.0; 96_000]]);
        let clip = ClipModel {
            source: ClipSource::Memory(Arc::new(buffer)),
            sample_rate: 48_000,
            params: ClipParams::full(96_000, 0.0, 48_000.0),
        };
        let slot = SlotModel::new("loop", None, SlotClip::Audio(clip.into()));
        c.set_slot_for_test(track, 0, slot);
        let args = json!({ "track": track.0, "scene": 1, "bpm": 100.0, "mode": "complex" });
        let answer = call(&mut agent, &mut c, "clip_warp", args);
        assert!(matches!(answer, Answer::Json(_)), "{answer:?}");
        let Answer::Json(info) = call(&mut agent, &mut c, "project_info", json!({})) else {
            panic!("project_info gives JSON");
        };
        let slot = &info["tracks"][0]["slots"][0];
        assert_eq!(slot["warp_bpm"], 100.0);
        assert_eq!(slot["warp_mode"], "Complex");
        // 2 s of audio at its original tempo of 100 BPM.
        assert_eq!(slot["length_beats"], 3.333);
        let args = json!({ "track": track.0, "scene": 1, "warp": false, "bpm": 90.0 });
        let answer = call(&mut agent, &mut c, "clip_warp", args);
        assert!(matches!(answer, Answer::Error(_)), "{answer:?}");
        let args = json!({ "track": track.0, "scene": 1, "warp": false });
        call(&mut agent, &mut c, "clip_warp", args);
        assert_eq!(
            c.project()
                .slot(track, 0)
                .and_then(|s| s.clip.audio())
                .unwrap()
                .warp,
            None
        );
    }

    #[test]
    fn project_info_lists_the_control_surfaces() {
        let mut c = crate::controller::offline_controller();
        let _port = c.add_fake_surface(sounder_io::surface::Protocol::LaunchpadX);
        let info = project_info(&c);
        assert_eq!(info["surfaces"][0]["protocol"], "Launchpad X");
        assert_eq!(info["surfaces"][0]["first_track"], 1);
    }

    #[test]
    fn project_info_lists_a_buffer_of_two_clips_one_time() {
        let mut c = crate::controller::offline_controller();
        let track = c
            .add_track(crate::controller::NewTrack::Audio, None)
            .unwrap();
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("demo/audio/vocal_word_up.wav");
        for start in [0.0, 7_680.0] {
            c.add_clip_from_file(track, path.clone(), start).unwrap();
        }
        assert!(c.wait_for_imports(std::time::Duration::from_secs(20)));
        assert_eq!(c.project().track(track).unwrap().clips.len(), 2);
        let buffers = &project_info(&c)["audio_buffers"];
        assert_eq!(buffers["count"], 1, "{buffers}");
        assert_eq!(buffers["buffers"][0]["uses"], 2, "{buffers}");
        assert_eq!(buffers["buffers"][0]["file"], path.display().to_string());
    }

    #[test]
    fn scene_set_sampler_warp_and_clip_envelopes() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        c.add_scene("one");
        let args = json!({ "scene": 1, "tempo": 128.0, "signature": "3/4" });
        let Answer::Json(scene) = call(&mut agent, &mut c, "scene_set", args) else {
            panic!("scene_set gives JSON");
        };
        assert_eq!(scene["tempo"], 128.0);
        assert_eq!(scene["signature"], "3/4");
        assert_eq!(scene["bars"], 4);
        assert_eq!(scene["bars_auto"], true);
        for (bars, length, auto) in [(8, 8, false), (0, 4, true)] {
            let args = json!({ "scene": 1, "bars": bars });
            let Answer::Json(scene) = call(&mut agent, &mut c, "scene_set", args) else {
                panic!("scene_set gives JSON");
            };
            assert_eq!(
                (&scene["bars"], &scene["bars_auto"]),
                (&json!(length), &json!(auto))
            );
        }
        let Answer::Json(info) = call(&mut agent, &mut c, "project_info", json!({})) else {
            panic!("project_info gives JSON");
        };
        assert_eq!(info["scenes"][0]["tempo"], 128.0);
        let args = json!({ "scene": 1, "repeats": 3 });
        let Answer::Json(scene) = call(&mut agent, &mut c, "scene_set", args) else {
            panic!("scene_set gives JSON");
        };
        assert_eq!(scene["repeats"], 3);
        let answer = call(
            &mut agent,
            &mut c,
            "scene_set",
            json!({ "scene": 9, "tempo": 90.0 }),
        );
        assert!(matches!(answer, Answer::Error(_)), "{answer:?}");

        call(
            &mut agent,
            &mut c,
            "track_add",
            json!({ "kind": "midi", "instrument": "sampler" }),
        );
        let track = c.project().tracks()[0].id;
        let buffer = sounder_core::buffer::AudioBuffer::new(48_000, vec![vec![0.0; 96_000]]);
        c.set_sample_for_test(
            track,
            0,
            sounder_model::SamplerSample::new(Arc::new(buffer), Some("/x/pad_90.wav".into())),
        );
        let args = json!({ "track": track.0, "on": true });
        let answer = call(&mut agent, &mut c, "sampler_warp", args);
        let Answer::Json(warp) = answer else {
            panic!("sampler_warp gives JSON: {answer:?}");
        };
        assert_eq!(warp["warp"]["bpm"], 90.0, "the tempo of the name: {warp}");
        let args = json!({ "track": track.0, "bpm": 100.0, "mode": "beats" });
        let Answer::Json(warp) = call(&mut agent, &mut c, "sampler_warp", args) else {
            panic!("sampler_warp gives JSON");
        };
        assert_eq!(warp["warp"], json!({ "bpm": 100.0, "mode": "Beats" }));
        let args = json!({ "track": track.0, "on": false });
        let Answer::Json(warp) = call(&mut agent, &mut c, "sampler_warp", args) else {
            panic!("sampler_warp gives JSON");
        };
        assert_eq!(warp["warp"], Value::Null);

        // The envelopes of a timeline clip: the owner `TRACK:cCLIP`.
        call(
            &mut agent,
            &mut c,
            "clip_create",
            json!({ "track": track.0, "bar": 1 }),
        );
        let clip = c.project().tracks()[0].clips[0].id;
        let owner = format!("{}:c{}", track.0, clip.0);
        let args = json!({
            "owner": owner,
            "target": "volume",
            "points": [{ "beat": 0.0, "value": 0.0 }, { "beat": 4.0, "value": 1.0 }],
        });
        let answer = call(&mut agent, &mut c, "automation_write", args);
        assert!(matches!(answer, Answer::Json(_)), "{answer:?}");
        let clip = &c.project().tracks()[0].clips[0];
        assert_eq!(clip.envelopes.len(), 1);
        assert_eq!(clip.envelopes[0].envelope.points().len(), 2);
    }

    #[test]
    fn automation_write_takes_the_parameter_texts_of_param_set() {
        // D115: `"value": "200 Hz"` on an instrument parameter failed.
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }));
        let Answer::Json(params) = call(&mut agent, &mut c, "params_read", json!({ "track": 1 }))
        else {
            panic!("params_read gives JSON");
        };
        let params = params.get("result").unwrap_or(&params);
        let cutoff = params
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["unit"] == "Hertz")
            .expect("a parameter in Hz");
        let target = format!("inst:{}", cutoff["param"]);
        let args = json!({
            "owner": "1",
            "target": target,
            "points": [{ "beat": 0.0, "value": "200 Hz" }, { "beat": 4.0, "value": 2000 }],
        });
        let Answer::Json(answer) = call(&mut agent, &mut c, "automation_write", args) else {
            panic!("automation_write takes `200 Hz`");
        };
        let answer = answer.get("result").unwrap_or(&answer);
        let first = answer["points"][0]["value"].as_f64().unwrap();
        assert!((first - 200.0).abs() < 0.5, "{answer}");
        // A wrong text names the parameter.
        let args = json!({
            "owner": "1",
            "target": target,
            "points": [{ "beat": 0.0, "value": "loud" }],
        });
        let Answer::Error(error) = call(&mut agent, &mut c, "automation_write", args) else {
            panic!("`loud` is not a frequency");
        };
        assert!(error.contains("is not a value of"), "{error}");
    }

    #[test]
    fn automation_read_names_the_target_and_gives_its_value() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        call(&mut agent, &mut c, "track_add", json!({ "kind": "audio" }));
        let track = c.project().tracks()[0].id;
        c.set_channel(
            sounder_engine::ChannelTarget::Track(track),
            sounder_engine::ChannelParam::Volume(0.5),
        )
        .unwrap();
        let args = json!({ "owner": track.0.to_string(), "target": "volume" });
        let Answer::Json(read) = call(&mut agent, &mut c, "automation_read", args) else {
            panic!("automation_read gives JSON");
        };
        assert_eq!(read["target"], "Volume");
        assert_eq!(read["value"], 0.5);
        assert_eq!(read["value_text"], "-6.0 dB");
        assert_eq!(read["points"], json!([]));
    }

    #[test]
    fn console_paths_are_the_checked_paths() {
        // A relative path resolves against the project folder (here the
        // agent folder), not the working folder of the process.
        let c = crate::controller::offline_controller();
        let agent = Agent::new(Roots::default());
        let command = agent.console_command(&c, "exportmidi 1 notes").unwrap();
        let Some(ConsoleCommand::ExportMidi(_, path)) = command else {
            panic!("exportmidi gives ExportMidi: {command:?}");
        };
        assert_eq!(path, agent_dir().join("notes"));
    }

    /// D104: a console `export` answers when the file is done.
    #[test]
    fn console_export_answers_when_the_file_is_done() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        two_bar_song(&mut agent, &mut c);
        let name = format!("console-export-{}.wav", std::process::id());
        let answer = json_of(call(
            &mut agent,
            &mut c,
            "console",
            json!({ "line": format!("export {name}") }),
        ));
        let file = agent_dir().join(&name);
        assert!(answer.as_str().unwrap().starts_with("Exported"), "{answer}");
        assert!(file.is_file(), "{}", file.display());
        let temporary = std::fs::read_dir(agent_dir()).unwrap().flatten().any(|e| {
            e.file_name()
                .to_string_lossy()
                .contains(&format!("{name}."))
        });
        assert!(!temporary);
        std::fs::remove_file(file).unwrap();
        assert!(c.export_progress().is_none());

        // The console of a person: the export runs in the background, and
        // Sounder waits for its end before it stops.
        let dir = sounder_test_dir::TestDir::new("wait-export");
        let file = dir.join("song.wav");
        let Ok(Some(ConsoleCommand::Export(request))) =
            console::parse(&format!("export {}", file.display()))
        else {
            panic!("export parses");
        };
        c.start_export(request).unwrap();
        c.wait_export(false);
        assert!(c.export_progress().is_none());
        assert!(file.is_file());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    }

    #[test]
    fn huge_and_negative_numbers_are_refused() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }));
        let track = c.project().tracks()[0].id.0;
        let max = u64::MAX;
        for (tool, args) in [
            (
                "transport",
                json!({ "loop_start_bar": max, "loop_bars": 1 }),
            ),
            (
                "transport",
                json!({ "loop_start_bar": 1, "loop_bars": max }),
            ),
            ("transport", json!({ "bar": max })),
            ("render", json!({ "range": format!("1-{max}") })),
            (
                "clip_create",
                json!({ "track": track, "bar": 1, "bars": 1e300 }),
            ),
            (
                "clip_create",
                json!({ "track": track, "bar": 1, "bars": -5.0 }),
            ),
            ("clip_create", json!({ "track": track, "bar": max })),
        ] {
            let answer = call(&mut agent, &mut c, tool, args.clone());
            assert!(
                matches!(answer, Answer::Error(_)),
                "{tool} {args}: {answer:?}"
            );
        }
        assert!(c.project().tracks()[0].clips.is_empty());
    }

    #[test]
    fn long_session_clips_are_refused_before_the_render() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }));
        c.add_scene("A");
        let track = c.project().tracks()[0].id.0;
        let args = json!({ "track": track, "scene": 1, "bars": 1024.0 });
        let answer = call(&mut agent, &mut c, "clip_create", args);
        assert!(matches!(answer, Answer::Json(_)), "{answer:?}");
        let result = check_render_length(
            &c,
            ExportRange::Arrangement,
            ExportContent::SessionClips,
            0.0,
        );
        assert!(result.is_err(), "1024 bars at 120 BPM are 2048 s");
    }

    #[test]
    fn an_agent_does_not_take_the_transport_while_the_person_plays() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        // The person starts the play in the window.
        c.play();
        c.set_playing_for_tests(true);
        for (tool, args) in [
            ("transport", json!({ "action": "stop" })),
            ("transport", json!({ "bar": 5 })),
            ("stop_clips", json!({})),
            ("console", json!({ "line": "stop" })),
            ("console", json!({ "line": "goto 3" })),
        ] {
            let answer = call(&mut agent, &mut c, tool, args);
            assert!(
                matches!(&answer, Answer::Error(e) if e == PERSON_PLAYS),
                "{tool}: {answer:?}"
            );
        }
        // A tempo change does not take the transport.
        let answer = call(&mut agent, &mut c, "transport", json!({ "tempo": 128.0 }));
        assert!(matches!(answer, Answer::Json(_)), "{answer:?}");
        // After the stop of the person, the agent can play.
        c.set_playing_for_tests(false);
        let answer = call(&mut agent, &mut c, "transport", json!({ "action": "play" }));
        assert!(matches!(answer, Answer::Json(_)), "{answer:?}");
        // The agent owns its own play and can stop it.
        c.set_playing_for_tests(true);
        let answer = call(&mut agent, &mut c, "transport", json!({ "action": "stop" }));
        assert!(matches!(answer, Answer::Json(_)), "{answer:?}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_agent_render_thread_has_a_low_priority() {
        let nice = std::thread::spawn(|| {
            lower_this_thread();
            // SAFETY: `getpriority` reads the nice value of the calling thread.
            unsafe { libc::getpriority(libc::PRIO_PROCESS, libc::gettid() as libc::id_t) }
        })
        .join()
        .unwrap();
        assert!(nice >= 10, "nice {nice}");
    }

    #[test]
    fn without_a_person_the_agent_takes_the_transport() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default()).without_person();
        c.play();
        c.set_playing_for_tests(true);
        let answer = call(&mut agent, &mut c, "transport", json!({ "action": "stop" }));
        assert!(matches!(answer, Answer::Json(_)), "{answer:?}");
    }

    #[test]
    fn agent_calls_mark_what_they_change() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        let answer = call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }));
        assert!(matches!(answer, Answer::Json(_)), "{answer:?}");
        let track = c.project().tracks()[0].id;
        assert!(c.agent_changed_track(track));
        call(
            &mut agent,
            &mut c,
            "clip_create",
            json!({ "track": track.0, "bar": 1 }),
        );
        let clip = c.project().tracks()[0].clips[0].id;
        assert!(c.agent_changed_clip(clip));
        // A read changes nothing and keeps the marks.
        call(&mut agent, &mut c, "project_info", json!({}));
        assert!(c.agent_changed_clip(clip));
        // An edit of the person clears the marks.
        c.rename_track(track, "Mine").unwrap();
        assert!(!c.agent_changed_track(track));
        assert!(!c.agent_changed_clip(clip));
    }

    /// Make a project with a synth track that plays a chord in bar 1 and a
    /// second synth track that plays in bar 2. Give the JSON of a tool.
    fn two_bar_song(agent: &mut Agent, c: &mut Controller) {
        for (bar, pitches) in [(1, [57, 64, 69]), (2, [45, 52, 57])] {
            let Answer::Json(track) = call(agent, c, "track_add", json!({ "kind": "midi" })) else {
                panic!("track_add");
            };
            let Answer::Json(clip) = call(
                agent,
                c,
                "clip_create",
                json!({ "track": track["track"], "bar": bar, "bars": 1 }),
            ) else {
                panic!("clip_create");
            };
            let notes: Vec<Value> = pitches
                .iter()
                .map(|p| json!({ "pitch": p, "start": 0.0, "length": 3.5 }))
                .collect();
            call(
                agent,
                c,
                "notes_write",
                json!({ "clip": clip["clip"], "notes": notes }),
            );
        }
    }

    pub(crate) fn json_of(answer: Answer) -> Value {
        match answer {
            Answer::Json(value) | Answer::Pictures(value, _) => {
                value.get("result").cloned().unwrap_or(value)
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn render_diff_of_a_bypassed_device_gives_its_change_and_keeps_the_project() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        two_bar_song(&mut agent, &mut c);
        let added = json_of(call(
            &mut agent,
            &mut c,
            "device_add",
            json!({ "key": "effect:eq", "track": 1 }),
        ));
        let eq = added["new_devices"][0]["device"].as_u64().unwrap();
        for (param, value) in [("Low freq", "500 Hz"), ("Low gain", "12 dB")] {
            call(
                &mut agent,
                &mut c,
                "param_set",
                json!({ "device": eq, "param": param, "value": value }),
            );
        }
        let depth = c.history_depth();
        let answer = call(
            &mut agent,
            &mut c,
            "render_diff",
            json!({ "range": "1-1", "bypass_device": eq }),
        );
        assert!(
            matches!(&answer, Answer::Pictures(_, pictures) if pictures.len() == 1),
            "{answer:?}"
        );
        let diff = json_of(answer);
        let bands = diff["difference"]["bands_db"].as_array().unwrap();
        let bass = bands
            .iter()
            .find(|b| b["band"] == "bass 60-250 Hz")
            .unwrap();
        // The A notes (110 Hz to 440 Hz) get the low shelf of the EQ.
        assert!(bass["db"].as_f64().unwrap() > 3.0, "{diff}");
        assert!(
            diff["difference"]["loudness_lu"].as_f64().unwrap() > 0.5,
            "{diff}"
        );
        assert!(
            diff["summary"].as_str().unwrap().starts_with("Louder"),
            "{diff}"
        );
        // The copy had the bypass: the project of the person did not change.
        assert_eq!(c.history_depth(), depth);
        assert!(!c.project().device(DeviceId(eq as u32)).unwrap().bypass);
        let undo = json_of(call(
            &mut agent,
            &mut c,
            "render_diff",
            json!({ "range": "1-1", "undo_steps": 1 }),
        ));
        assert!(
            undo["compared"]
                .as_str()
                .unwrap()
                .contains("Agent: param_set"),
            "{undo}"
        );
        let none = call(&mut agent, &mut c, "render_diff", json!({ "range": "1-1" }));
        assert!(matches!(none, Answer::Error(_)), "{none:?}");
    }

    /// Phase 95: three values of an EQ gain in one call, on copies.
    #[test]
    fn render_variants_compares_values_without_a_change() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        two_bar_song(&mut agent, &mut c);
        let added = json_of(call(
            &mut agent,
            &mut c,
            "device_add",
            json!({ "key": "effect:eq", "track": 1 }),
        ));
        let eq = added["new_devices"][0]["device"].as_u64().unwrap();
        call(
            &mut agent,
            &mut c,
            "param_set",
            json!({ "device": eq, "param": "Low freq", "value": "500 Hz" }),
        );
        let depth = c.history_depth();
        let before = c
            .project()
            .device(DeviceId(eq as u32))
            .unwrap()
            .params
            .clone();
        let answer = call(
            &mut agent,
            &mut c,
            "render_variants",
            json!({ "range": "1-2", "change": "param", "device": eq, "param": "Low gain",
                    "values": ["0 dB", "6 dB", "12 dB"] }),
        );
        let Answer::Pictures(value, pictures) = answer else {
            panic!("{answer:?}");
        };
        assert_eq!(pictures.len(), 1);
        let variants = value["variants"].as_array().unwrap();
        assert_eq!(variants.len(), 3, "{value}");
        let lu = |i: usize| variants[i]["vs_now"]["loudness_lu"].as_f64().unwrap();
        // The EQ is flat now: 0 dB is the current state.
        assert!(lu(0).abs() < 0.1, "{value}");
        assert!(lu(1) > 0.5 && lu(2) > lu(1), "{value}");
        // The old name in the call finds the parameter; the answer has its name.
        assert!(
            variants[0]["label"]
                .as_str()
                .unwrap()
                .contains("Point 1 gain")
        );
        assert!(variants[2]["track_audible_percent"].as_f64().unwrap() > 0.0);
        assert!(
            value["summary"]
                .as_str()
                .unwrap()
                .contains("did not change")
        );
        assert_eq!(c.history_depth(), depth);
        assert_eq!(
            c.project().device(DeviceId(eq as u32)).unwrap().params,
            before
        );
        // A volume change, and an incorrect input.
        let volume = json_of(call(
            &mut agent,
            &mut c,
            "render_variants",
            json!({ "range": "1-2", "change": "volume", "track": 2,
                    "values": [-12, "0 dB"], "images": false }),
        ));
        let quieter = volume["variants"][0]["vs_now"]["loudness_lu"]
            .as_f64()
            .unwrap();
        assert!(quieter < -1.0, "{volume}");
        assert_eq!(c.project().track(TrackId(2)).unwrap().channel.volume, 1.0);
        let one = call(
            &mut agent,
            &mut c,
            "render_variants",
            json!({ "change": "volume", "track": 2, "values": [0] }),
        );
        assert!(matches!(one, Answer::Error(_)), "{one:?}");
    }

    /// D99: a volume variant moves the volume automation, and a change
    /// without an effect gives a note.
    #[test]
    fn render_variants_moves_volume_automation_and_tells_about_no_effect() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        two_bar_song(&mut agent, &mut c);
        call(
            &mut agent,
            &mut c,
            "automation_write",
            json!({ "owner": "2", "target": "volume",
                    "points": [{ "beat": 0.0, "value": 1.0 }, { "beat": 8.0, "value": 1.0 }] }),
        );
        let volume = json_of(call(
            &mut agent,
            &mut c,
            "render_variants",
            json!({ "range": "1-2", "change": "volume", "track": 2,
                    "values": [-12, "0 dB"], "images": false }),
        ));
        let lu = |i: usize| {
            volume["variants"][i]["vs_now"]["loudness_lu"]
                .as_f64()
                .unwrap()
        };
        assert!(lu(0) < -1.0, "{volume}");
        assert!(lu(1).abs() < 0.1, "{volume}");
        assert!(
            volume["note"]
                .as_str()
                .unwrap()
                .contains("automation points"),
            "{volume}"
        );
        let lane = &c.project().track(TrackId(2)).unwrap().automation[0];
        assert_eq!(lane.envelope.points()[0].value, 1.0);

        // A bypassed EQ: no gain value changes the sound.
        let added = json_of(call(
            &mut agent,
            &mut c,
            "device_add",
            json!({ "key": "effect:eq", "track": 1 }),
        ));
        let eq = added["new_devices"][0]["device"].as_u64().unwrap();
        call(
            &mut agent,
            &mut c,
            "device_bypass",
            json!({ "device": eq, "bypass": true }),
        );
        let none = json_of(call(
            &mut agent,
            &mut c,
            "render_variants",
            json!({ "range": "1-2", "change": "param", "device": eq, "param": "Low gain",
                    "values": ["6 dB", "12 dB"], "images": false }),
        ));
        assert!(
            none["note"].as_str().unwrap().contains("no effect"),
            "{none}"
        );
        assert!(
            !volume["note"].as_str().unwrap().contains("no effect"),
            "{volume}"
        );
    }

    /// Phase 95: the audit names each part, and the summary answers for one track.
    #[test]
    fn mix_audit_tells_if_each_part_is_heard() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        two_bar_song(&mut agent, &mut c);
        let depth = c.history_depth();
        let audit = json_of(call(
            &mut agent,
            &mut c,
            "mix_audit",
            json!({ "range": "1-2", "track": 2 }),
        ));
        let parts = audit["parts"].as_array().unwrap();
        assert_eq!(parts.len(), 2, "{audit}");
        let name = c.project().track(TrackId(2)).unwrap().name.clone();
        assert!(
            audit["summary"].as_str().unwrap().starts_with(&name),
            "{audit}"
        );
        for part in parts {
            assert!(part["audible_percent"].as_f64().unwrap() > 0.0, "{audit}");
            assert!(part["mark"].is_string(), "{audit}");
        }
        assert_eq!(c.history_depth(), depth);
    }

    /// Phase 96: the rhythm check finds the hits of a part on the beats.
    #[test]
    fn rhythm_check_times_the_hits_of_a_drum_part() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        two_bar_song(&mut agent, &mut c);
        let depth = c.history_depth();
        let none = call(
            &mut agent,
            &mut c,
            "rhythm_check",
            json!({ "range": "1-2" }),
        );
        assert!(
            matches!(&none, Answer::Error(m) if m.contains("`tracks`")),
            "{none:?}"
        );
        let Answer::Json(track) = call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }))
        else {
            panic!("track_add");
        };
        let Answer::Json(clip) = call(
            &mut agent,
            &mut c,
            "clip_create",
            json!({ "track": track["track"], "bar": 1, "bars": 2 }),
        ) else {
            panic!("clip_create");
        };
        let notes: Vec<Value> = (0..8)
            .map(|beat| json!({ "pitch": 48, "start": beat, "length": 0.1 }))
            .collect();
        call(
            &mut agent,
            &mut c,
            "notes_write",
            json!({ "clip": clip["clip"], "notes": notes }),
        );
        let check = json_of(call(
            &mut agent,
            &mut c,
            "rhythm_check",
            json!({ "range": "1-2", "tracks": [track["track"]] }),
        ));
        let part = &check["parts"][0];
        assert!(part["hits"].as_u64().unwrap() >= 7, "{check}");
        // The synth has an attack of a few ms: it is heard a little later.
        assert!(part["mean_ms"].as_f64().unwrap().abs() < 6.0, "{check}");
        assert!(part["punch_db"].is_number(), "{check}");
        let summary = check["summary"].as_str().unwrap();
        assert!(summary.starts_with("The beat is on the grid"), "{check}");
        // The same notes 30 ms (0.06 beats) late drag.
        let late: Vec<Value> = (0..8)
            .map(|beat| json!({ "pitch": 48, "start": f64::from(beat) + 0.06, "length": 0.1 }))
            .collect();
        call(
            &mut agent,
            &mut c,
            "notes_write",
            json!({ "clip": clip["clip"], "notes": late }),
        );
        let depth_now = c.history_depth();
        let check = json_of(call(
            &mut agent,
            &mut c,
            "rhythm_check",
            json!({ "range": "1-2", "tracks": [track["track"]] }),
        ));
        let mean = check["parts"][0]["mean_ms"].as_f64().unwrap();
        assert!((28.0..40.0).contains(&mean), "{check}");
        let summary = check["summary"].as_str().unwrap();
        assert!(summary.starts_with("The beat drags"), "{check}");
        assert_eq!(c.history_depth(), depth_now);
        assert!(depth_now > depth);
    }

    /// Phase 96: the repetition check names the changes and draws a picture.
    #[test]
    fn repetition_check_finds_the_changes_of_the_song() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        two_bar_song(&mut agent, &mut c);
        let depth = c.history_depth();
        let answer = call(
            &mut agent,
            &mut c,
            "repetition_check",
            json!({ "range": "1-4" }),
        );
        let Answer::Pictures(value, pictures) = answer else {
            panic!("{answer:?}");
        };
        let value = value.get("result").cloned().unwrap_or(value);
        assert_eq!(pictures.len(), 1);
        assert_eq!(value["novelty"].as_array().unwrap().len(), 4, "{value}");
        let moments = value["moments"].as_array().unwrap();
        let what: Vec<&str> = moments
            .iter()
            .flat_map(|m| m["what"].as_array().unwrap())
            .filter_map(Value::as_str)
            .collect();
        assert!(what.iter().any(|w| w.ends_with("comes in")), "{value}");
        assert!(what.iter().any(|w| w.ends_with("stops")), "{value}");
        assert!(
            value["table"].as_str().unwrap().lines().count() == 5,
            "{value}"
        );
        assert_eq!(c.history_depth(), depth);
    }

    /// Phase 95: a stem whose tracks did not change comes from the cache.
    #[test]
    fn stems_of_unchanged_tracks_come_from_the_render_cache() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        two_bar_song(&mut agent, &mut c);
        let files = |agent: &mut Agent, c: &mut Controller| -> Vec<String> {
            let render = json_of(call(
                agent,
                c,
                "render",
                json!({ "range": "1-2", "stems": "leaf" }),
            ));
            render["stems"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s["file"].as_str().unwrap().to_owned())
                .collect()
        };
        let first = files(&mut agent, &mut c);
        assert_eq!(first, files(&mut agent, &mut c));
        call(
            &mut agent,
            &mut c,
            "track_set",
            json!({ "track": 2, "volume_db": -6 }),
        );
        let changed = files(&mut agent, &mut c);
        assert_eq!(changed[0], first[0]);
        assert_ne!(changed[1], first[1]);
    }

    #[test]
    fn music_check_and_pattern_view_read_the_parts_of_the_song() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        two_bar_song(&mut agent, &mut c);
        let check = json_of(call(
            &mut agent,
            &mut c,
            "music_check",
            json!({ "range": "1-2" }),
        ));
        // A3 E4 A4 is an A chord without a third: the check names A as the root.
        let chord = check["bars"][0]["chord"].as_str().unwrap();
        assert!(chord.starts_with("A "), "{check}");
        assert_eq!(check["clashes"]["count"], 0, "{check}");
        // The audio of the synth plays the notes as written.
        let audio = &check["audio"];
        assert_eq!(audio["compared_bars"], 2, "{check}");
        assert_eq!(audio["differing_bars"], 0, "{check}");
        assert!(
            audio["bars"][0]["audio"]
                .as_str()
                .unwrap()
                .starts_with("A "),
            "{check}"
        );
        for part in audio["parts"].as_array().unwrap() {
            assert_eq!(part["shift_semitones"], 0, "{check}");
        }
        let notes_only = json_of(call(
            &mut agent,
            &mut c,
            "music_check",
            json!({ "range": "1-2", "audio": false }),
        ));
        assert!(notes_only.get("audio").is_none(), "{notes_only}");
        let view = json_of(call(
            &mut agent,
            &mut c,
            "pattern_view",
            json!({ "track": 1 }),
        ));
        let grid = view["grid"].as_str().unwrap();
        assert!(grid.contains("A4 |8"), "{grid}");
        assert_eq!(view["first_bar"], 1);
        let notes = json_of(call(&mut agent, &mut c, "notes_read", json!({ "clip": 1 })));
        assert!(notes["grid"].as_str().unwrap().contains("E4 |8"), "{notes}");
        let bad = call(
            &mut agent,
            &mut c,
            "pattern_view",
            json!({ "track": 1, "step": "1/5" }),
        );
        assert!(matches!(bad, Answer::Error(_)), "{bad:?}");
    }

    #[test]
    fn sound_check_masking_and_presets_answer_without_a_change() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        two_bar_song(&mut agent, &mut c);
        let depth = c.history_depth();
        let check = json_of(call(
            &mut agent,
            &mut c,
            "sound_check",
            json!({ "track": 1, "range": "1-1" }),
        ));
        assert_eq!(check["drums"], false, "{check}");
        assert_eq!(check["notes"], 3, "{check}");
        let masking = json_of(call(
            &mut agent,
            &mut c,
            "masking",
            json!({ "range": "1-2" }),
        ));
        assert!(
            masking["shares"].as_array().unwrap().len() >= 2,
            "{masking}"
        );
        assert!(masking["summary"].is_string(), "{masking}");
        // A factory preset of the built-in synth: facts, a description and a preview.
        let key = agent
            .catalog(&c)
            .entries
            .iter()
            .find(|e| e.name == "Kick" && e.item.key().contains("builtin.synth2"))
            .map(|e| e.item.key())
            .unwrap();
        let info = json_of(call(
            &mut agent,
            &mut c,
            "preset_info",
            json!({ "preset": key }),
        ));
        assert_eq!(info["device"], "synth2", "{info}");
        assert!(info["changed_count"].as_u64().unwrap() > 3, "{info}");
        assert!(
            info["description"]
                .as_str()
                .unwrap()
                .contains("sharp attack"),
            "{info}"
        );
        let preview = json_of(call(
            &mut agent,
            &mut c,
            "preset_preview",
            json!({ "preset": key }),
        ));
        assert_eq!(preview["played"]["note"], "C2", "{preview}");
        let sound = &preview["sound"];
        assert!(sound["attack_ms"].as_f64().unwrap() <= 15.0, "{preview}");
        assert!(sound["sustain_db"].as_f64().unwrap() < -24.0, "{preview}");
        let effect = agent
            .catalog(&c)
            .entries
            .iter()
            .find(|e| e.item.key().contains("builtin.reverb"))
            .map(|e| e.item.key())
            .unwrap();
        let refused = call(
            &mut agent,
            &mut c,
            "preset_preview",
            json!({ "preset": effect }),
        );
        assert!(
            matches!(&refused, Answer::Error(m) if m.contains("preset_info")),
            "{refused:?}"
        );
        // Nothing of this changed the project of the person.
        assert_eq!(c.history_depth(), depth);
    }

    #[test]
    fn reference_compare_gives_the_difference_and_two_curves() {
        let mut c = crate::controller::offline_controller();
        let dir = sounder_test_dir::TestDir::new("reference");
        let mut agent = Agent::new(Roots {
            allowed: vec![dir.to_path_buf()],
        });
        two_bar_song(&mut agent, &mut c);
        // The reference: the same song, 6 dB louder.
        let Answer::Json(first) = call(
            &mut agent,
            &mut c,
            "render",
            json!({ "range": "1-2", "tail_seconds": 0 }),
        ) else {
            panic!("render");
        };
        let file = std::path::PathBuf::from(first["files"][0]["file"].as_str().unwrap());
        let options = c.import_options(48_000);
        let buffer = super::super::analysis::read_file(&file, &options).unwrap();
        let reference = dir.join("reference.wav");
        let spec = hound::WavSpec {
            channels: buffer.channel_count() as u16,
            sample_rate: buffer.sample_rate(),
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut writer = hound::WavWriter::create(&reference, spec).unwrap();
        for i in 0..buffer.frames() {
            for ch in 0..buffer.channel_count() {
                writer
                    .write_sample(buffer.channel(ch).unwrap()[i] * 2.0)
                    .unwrap();
            }
        }
        writer.finalize().unwrap();
        let answer = call(
            &mut agent,
            &mut c,
            "reference_compare",
            json!({ "path": reference, "range": "1-2" }),
        );
        let Answer::Pictures(value, pictures) = answer else {
            panic!("{answer:?}");
        };
        assert_eq!(pictures.len(), 1);
        let loud = value["difference"]["loudness_lu"].as_f64().unwrap();
        assert!((loud + 6.0).abs() < 0.3, "{value}");
        for band in value["difference"]["bands_db"].as_array().unwrap() {
            assert!(band["db"].as_f64().unwrap().abs() < 0.5, "{value}");
        }
    }

    #[test]
    fn timbre_compare_measures_a_track_and_a_preset_against_a_sample() {
        let mut c = crate::controller::offline_controller();
        let dir = sounder_test_dir::TestDir::new("timbre");
        let mut agent = Agent::new(Roots {
            allowed: vec![dir.to_path_buf()],
        });
        two_bar_song(&mut agent, &mut c);
        // The sample: the render of track 1 alone.
        let render = json_of(call(
            &mut agent,
            &mut c,
            "render",
            json!({ "range": "1-1", "track": 1, "tail_seconds": 0 }),
        ));
        let sample = dir.join("sample.wav");
        std::fs::copy(render["files"][0]["file"].as_str().unwrap(), &sample).unwrap();
        let depth = c.history_depth();
        let answer = call(
            &mut agent,
            &mut c,
            "timbre_compare",
            json!({ "path": sample, "track": 1, "range": "1-1" }),
        );
        let Answer::Pictures(same, pictures) = answer else {
            panic!("{answer:?}");
        };
        let same = same.get("result").cloned().unwrap_or(same);
        assert_eq!(pictures.len(), 1);
        assert!(
            same["difference"]["mfcc_distance"].as_f64().unwrap() < 1.0,
            "{same}"
        );
        assert!(
            same["words"].as_str().unwrap().contains("is close to"),
            "{same}"
        );
        // A kick preset against the chord of the synth: another sound.
        let key = agent
            .catalog(&c)
            .entries
            .iter()
            .find(|e| e.name == "Kick" && e.item.key().contains("builtin.synth2"))
            .map(|e| e.item.key())
            .unwrap();
        let kick = json_of(call(
            &mut agent,
            &mut c,
            "timbre_compare",
            json!({ "path": sample, "preset": key, "image": false }),
        ));
        assert_eq!(kick["subject"]["name"], "Kick", "{kick}");
        assert!(kick["words"].as_str().unwrap().contains("darker"), "{kick}");
        assert!(
            kick["difference"]["mfcc_distance"].as_f64().unwrap() > 8.0,
            "{kick}"
        );
        let both = call(
            &mut agent,
            &mut c,
            "timbre_compare",
            json!({ "path": sample, "preset": key, "track": 1 }),
        );
        assert!(matches!(both, Answer::Error(_)), "{both:?}");
        assert_eq!(c.history_depth(), depth);
    }

    #[test]
    fn a_profile_of_references_in_an_allowed_folder_measures_the_song() {
        let mut c = crate::controller::offline_controller();
        let dir = sounder_test_dir::TestDir::new("profile");
        let mut agent = Agent::new(Roots {
            allowed: vec![dir.to_path_buf()],
        });
        two_bar_song(&mut agent, &mut c);
        // Three references: 4 quiet seconds, then 8 loud seconds with a hit on each beat.
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        for k in 0..3 {
            let mut writer =
                hound::WavWriter::create(dir.join(format!("ref{k}.wav")), spec).unwrap();
            for i in 0..12 * 48_000 {
                let t = f64::from(i) / 48_000.0;
                let gain = if t < 4.0 { 0.05 } else { 0.5 };
                let hit = (-(t % 0.5) * 30.0).exp() * (t * 7_919.0).sin().signum();
                let pad = 0.3 * (std::f64::consts::TAU * (220.0 + f64::from(k)) * t).sin();
                for _ in 0..2 {
                    writer.write_sample((gain * (hit + pad)) as f32).unwrap();
                }
            }
            writer.finalize().unwrap();
        }
        let name = format!("test-{}", std::process::id());
        let build = |agent: &mut Agent, c: &mut Controller, args: Value| {
            call(agent, c, "profile_build", args)
        };
        let two = json!({ "name": name, "paths": [dir.join("ref0.wav"), dir.join("ref1.wav")] });
        let refused = build(&mut agent, &mut c, two);
        assert!(
            matches!(&refused, Answer::Error(m) if m.contains("3 to 10")),
            "{refused:?}"
        );
        let outside = json!({ "name": name, "paths": ["/etc/passwd", "/etc/hosts", "/etc/group"] });
        let refused = build(&mut agent, &mut c, outside);
        assert!(
            matches!(&refused, Answer::Error(m) if m.contains("does not let")),
            "{refused:?}"
        );
        // A file over the size limit of the analysis is refused before the work.
        let large = dir.join("large").join("big.wav");
        std::fs::create_dir_all(large.parent().unwrap()).unwrap();
        std::fs::File::create(&large)
            .unwrap()
            .set_len(super::super::analysis::MAX_FILE_BYTES + 1)
            .unwrap();
        let big = json!({ "name": name,
            "paths": [dir.join("ref0.wav"), dir.join("ref1.wav"), large] });
        let refused = build(&mut agent, &mut c, big);
        assert!(
            matches!(&refused, Answer::Error(m) if m.contains("too large")),
            "{refused:?}"
        );
        let built = json_of(build(
            &mut agent,
            &mut c,
            json!({ "name": name, "folder": &*dir }),
        ));
        assert_eq!(built["references"].as_array().unwrap().len(), 3, "{built}");
        let file = std::path::PathBuf::from(built["file"].as_str().unwrap());
        assert!(std::fs::metadata(&file).unwrap().len() < 32_000);
        assert!(built["table"].as_str().unwrap().contains("drop"), "{built}");
        let depth = c.history_depth();
        let answer = call(
            &mut agent,
            &mut c,
            "profile_compare",
            json!({ "profile": name }),
        );
        let Answer::Pictures(compared, pictures) = answer else {
            panic!("{answer:?}");
        };
        let compared = compared.get("result").cloned().unwrap_or(compared);
        assert_eq!(pictures.len(), 1);
        assert_eq!(compared["references"], 3, "{compared}");
        let differences = compared["differences"].as_array().unwrap();
        assert!(!differences.is_empty(), "{compared}");
        assert!(differences[0]["text"].is_string() && differences[0]["hint"].is_string());
        assert!(!compared["song"]["sections"].as_array().unwrap().is_empty());
        let unknown = call(
            &mut agent,
            &mut c,
            "profile_compare",
            json!({ "profile": "no such profile" }),
        );
        assert!(
            matches!(&unknown, Answer::Error(m) if m.contains(&name)),
            "{unknown:?}"
        );
        assert_eq!(c.history_depth(), depth);
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn the_song_map_names_the_tracks_of_each_bar_and_draws_them() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        two_bar_song(&mut agent, &mut c);
        let answer = call(
            &mut agent,
            &mut c,
            "arrangement_map",
            json!({ "range": "1-2" }),
        );
        let Answer::Pictures(map, pictures) = answer else {
            panic!("{answer:?}");
        };
        assert_eq!(pictures.len(), 1);
        let bars = map["bars"].as_array().unwrap();
        assert_eq!(bars.len(), 2, "{map}");
        let names = c
            .project()
            .tracks()
            .iter()
            .map(|t| t.name.clone())
            .collect::<Vec<_>>();
        assert_eq!(bars[0]["tracks"], json!([names[0]]), "{map}");
        assert_eq!(bars[1]["tracks"], json!([names[1]]), "{map}");
        assert_eq!(bars[0]["notes"], json!(3));
        assert!(bars[0]["loudness_lufs"].as_f64().unwrap() > -60.0, "{map}");
        assert!(map["table"].as_str().unwrap().lines().count() == 3, "{map}");
        // Phase 96: the second bar has other notes and another sound.
        assert!(bars[0]["novelty_percent"].is_null(), "{map}");
        assert!(bars[1]["novelty_percent"].as_f64().unwrap() > 40.0, "{map}");
    }

    #[test]
    fn stems_add_up_and_a_track_render_plays_only_that_track() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        two_bar_song(&mut agent, &mut c);
        let solo_before = c.project().tracks()[0].channel.solo;
        let answer = json_of(call(
            &mut agent,
            &mut c,
            "render",
            json!({ "range": "1-2", "tail_seconds": 0, "stems": true }),
        ));
        let stems = answer["stems"].as_array().unwrap();
        assert_eq!(stems.len(), 2, "{answer}");
        // The first track plays in bar 1 only, the second in bar 2 only:
        // both have about the same share.
        for stem in stems {
            let share = stem["share_percent"].as_f64().unwrap();
            assert!((20.0..80.0).contains(&share), "{answer}");
        }
        assert_eq!(c.project().tracks()[0].channel.solo, solo_before);
        let one = json_of(call(
            &mut agent,
            &mut c,
            "render",
            json!({ "range": "2-2", "tail_seconds": 0, "track": 1 }),
        ));
        // Track 1 has no note in bar 2.
        let peak = one["files"][0]["analysis"]["peak_dbfs"].as_f64().unwrap();
        assert!(peak < -60.0, "{one}");
        let bad = call(&mut agent, &mut c, "render", json!({ "track": 99 }));
        assert!(matches!(bad, Answer::Error(_)), "{bad:?}");
    }

    #[test]
    fn an_agent_render_goes_to_the_agent_folder_and_changes_nothing_in_the_window() {
        let dir = sounder_test_dir::TestDir::new("agent-folder");
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }));
        let track = c.project().tracks()[0].id;
        c.set_channel(ChannelTarget::Track(track), ChannelParam::Solo(true))
            .unwrap();
        c.save_project(Some(dir.join("song.sounder"))).unwrap();
        let depth = c.history_depth();
        let position = c.settings().position;
        let answer = call(
            &mut agent,
            &mut c,
            "render",
            json!({ "range": "1-1", "tail_seconds": 0 }),
        );
        let Answer::Json(value) = answer else {
            panic!("{answer:?}");
        };
        let file = value["files"][0]["file"].as_str().unwrap().to_owned();
        assert!(
            Path::new(&file).starts_with(dir.join(AGENT_FOLDER).join(RENDER_FOLDER)),
            "{file}"
        );
        // The render works on a copy: no undo step, the solo and the play
        // position of the person stay.
        assert_eq!(c.history_depth(), depth);
        assert!(c.project().track(track).unwrap().channel.solo);
        assert_eq!(c.settings().position, position);
        assert_eq!(agent.renders_running(), 0);
    }

    #[test]
    fn old_renders_are_removed_and_other_files_stay() {
        let dir = sounder_test_dir::TestDir::new("agent-renders");
        for n in 0..25 {
            std::fs::write(dir.join(format!("render-100-{n:02}.wav")), b"").unwrap();
        }
        std::fs::write(dir.join("my mix.wav"), b"").unwrap();
        // Another render can read its new files now.
        remove_old_files(&dir, "render-", ".wav", 19);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 26);
        let old = SystemTime::now() - 2 * FRESH;
        for entry in std::fs::read_dir(&dir).unwrap() {
            let file = std::fs::File::options()
                .write(true)
                .open(entry.unwrap().path())
                .unwrap();
            file.set_modified(old).unwrap();
        }
        remove_old_files(&dir, "render-", ".wav", 19);
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names.len(), 20);
        assert!(names.contains(&"my mix.wav".to_owned()));
        assert!(names.contains(&"render-100-24.wav".to_owned()));
        assert!(!names.contains(&"render-100-05.wav".to_owned()));
    }

    #[test]
    fn clip_refs_need_one_form() {
        let mut c = crate::controller::offline_controller();
        let track = c
            .add_track(crate::controller::NewTrack::Midi(None), None)
            .unwrap();
        let other = c
            .add_track(crate::controller::NewTrack::Midi(None), None)
            .unwrap();
        let made = c.insert_timeline_midi_clip(track, 0.0, 3_840.0).unwrap();
        let c = &c;
        // A clip with its own track, as `project_info` shows them.
        assert_eq!(
            clip_ref(c, Some(made.0), Some(track.0), None),
            Ok(ClipRef::Timeline(made))
        );
        assert!(clip_ref(c, Some(made.0), Some(other.0), None).is_err());
        assert_eq!(
            clip_ref(c, Some(3), None, None),
            Ok(ClipRef::Timeline(ClipId(3)))
        );
        assert_eq!(
            clip_ref(c, None, Some(2), Some(1)),
            Ok(ClipRef::Slot(TrackId(2), 0))
        );
        assert!(clip_ref(c, None, Some(2), Some(0)).is_err());
        assert!(clip_ref(c, Some(3), Some(2), Some(1)).is_err());
        assert!(clip_ref(c, None, None, None).is_err());
    }

    #[test]
    fn notes_check_their_values() {
        let good = NoteArgs {
            pitch: 60,
            start: 1.5,
            length: 0.5,
            velocity: None,
            chance: Some(50),
            muted: None,
            pitch_offset: Some(-7),
            pan_offset: None,
            decay_offset: Some(50),
        };
        let made = note(&good).unwrap();
        assert_eq!(made.start, 1.5 * f64::from(TICKS_PER_QUARTER));
        assert_eq!((made.velocity, made.chance), (100, 50));
        let offsets = made.offsets;
        assert_eq!((offsets.pitch, offsets.pan, offsets.decay), (-7, 0, 50));
        for bad in [
            NoteArgs {
                pitch: 128,
                ..good.clone()
            },
            NoteArgs {
                velocity: Some(0),
                ..good.clone()
            },
            NoteArgs {
                length: 0.0,
                ..good.clone()
            },
            NoteArgs {
                start: -1.0,
                ..good.clone()
            },
            NoteArgs {
                chance: Some(0),
                ..good.clone()
            },
            NoteArgs {
                pitch_offset: Some(25),
                ..good.clone()
            },
        ] {
            assert!(note(&bad).is_err(), "{bad:?}");
        }
    }

    /// Make a MIDI track with a one-bar timeline clip. Give the track and the clip input.
    fn midi_clip(agent: &mut Agent, c: &mut Controller) -> (u32, Value) {
        let Answer::Json(track) = call(agent, c, "track_add", json!({ "kind": "midi" })) else {
            panic!("track_add failed");
        };
        let track = track["track"].as_u64().unwrap() as u32;
        let answer = call(
            agent,
            c,
            "clip_create",
            json!({ "track": track, "bar": 1, "bars": 1 }),
        );
        let Answer::Json(mut clip) = answer else {
            panic!("clip_create failed: {answer:?}");
        };
        assert!(clip["clip"].is_u64(), "{clip}");
        // The clip reference is the input of the next tools.
        clip.as_object_mut().map(|m| m.remove("summary"));
        (track, clip)
    }

    #[test]
    fn typed_tools_generate_and_transform_notes() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        let (_, slot) = midi_clip(&mut agent, &mut c);
        let answer = call(
            &mut agent,
            &mut c,
            "scale_set",
            json!({ "root": "A", "scale": "minor" }),
        );
        assert_eq!(answer, Answer::Json(json!("Project scale: A minor.")));
        let mut args = slot.clone();
        args["generate"] = json!({ "kind": "euclid", "steps": 16, "pulses": 5, "pitch": 36 });
        let made = call(&mut agent, &mut c, "notes_generate", args);
        let Answer::Json(made) = made else {
            panic!("notes_generate failed: {made:?}");
        };
        assert_eq!(made["new_notes"].as_array().unwrap().len(), 5);
        let mut args = slot.clone();
        args["transform"] = json!({ "kind": "velocity_ramp", "from": 20, "to": 120 });
        args["indices"] = json!([0, 4]);
        let Answer::Json(changed) = call(&mut agent, &mut c, "notes_transform", args) else {
            panic!("notes_transform failed");
        };
        let velocities: Vec<u64> = changed["changed"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["velocity"].as_u64().unwrap())
            .collect();
        assert_eq!(velocities, [20, 120]);
        // Each tool call is one undo step, and the log line can undo it.
        let mark = agent.log().last().unwrap().undo_mark.unwrap();
        assert_eq!(c.history_steps_to(mark), Some(1));
    }

    #[test]
    fn typed_tools_check_their_values() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        let (track, clip) = midi_clip(&mut agent, &mut c);
        for (tool, extra) in [
            (
                "notes_transform",
                json!({ "transform": { "kind": "chop", "parts": 1 } }),
            ),
            (
                "notes_transform",
                json!({ "transform": { "kind": "stretch", "factor": 100.0 } }),
            ),
            (
                "notes_transform",
                json!({ "indices": [9], "transform": { "kind": "invert" } }),
            ),
            (
                "notes_generate",
                json!({ "generate": { "kind": "euclid", "steps": 4, "pulses": 9, "pitch": 36 } }),
            ),
            (
                "notes_generate",
                json!({ "generate": { "kind": "chords", "degrees": [] } }),
            ),
            (
                "notes_generate",
                json!({ "generate": { "kind": "melody", "low": 70, "high": 60 } }),
            ),
        ] {
            let mut args = clip.clone();
            for (key, value) in extra.as_object().unwrap() {
                args[key] = value.clone();
            }
            let answer = call(&mut agent, &mut c, tool, args.clone());
            assert!(
                matches!(answer, Answer::Error(_)),
                "{tool} {args}: {answer:?}"
            );
        }
        let answer = call(&mut agent, &mut c, "scale_set", json!({ "root": "C" }));
        assert!(matches!(answer, Answer::Error(_)), "{answer:?}");
        let answer = call(&mut agent, &mut c, "track_input", json!({ "track": track }));
        assert!(matches!(answer, Answer::Error(_)), "{answer:?}");
    }

    #[test]
    fn params_by_name_or_number() {
        let infos = sounder_engine::instrument_params(InstrumentKind::Synth);
        assert_eq!(param_index(infos, "cutoff"), Ok(3));
        assert_eq!(param_index(infos, "4"), Ok(3));
        assert!(param_index(infos, "0").is_err());
        assert!(param_index(infos, "nothing").is_err());
        assert!(
            param_index(infos, "e")
                .unwrap_err()
                .contains("more than one")
        );
    }

    #[test]
    fn device_places() {
        let args = |track, channel: Option<&str>, scene, pad| DeviceAddArgs {
            key: String::new(),
            track,
            channel: channel.map(str::to_owned),
            position: None,
            scene,
            pad,
            replace_device: None,
        };
        assert_eq!(
            device_place(&args(Some(2), None, Some(1), None)),
            Ok(Place::Slot(TrackId(2), 0))
        );
        assert_eq!(
            device_place(&args(Some(2), None, None, Some(3))),
            Ok(Place::Pad(TrackId(2), 2))
        );
        assert_eq!(
            device_place(&args(None, Some("master"), None, None)),
            Ok(Place::Chain(ChannelTarget::Master, None))
        );
        assert_eq!(
            device_place(&args(None, Some("r2"), None, None)),
            Ok(Place::Chain(ChannelTarget::Return(ReturnId(2)), None))
        );
        assert!(device_place(&args(None, Some("x"), None, None)).is_err());
        assert!(device_place(&args(Some(1), Some("master"), None, None)).is_err());
    }

    /// Give the input of a tool call: the required fields with values that
    /// exist in the project of [`extreme_numbers_in_each_tool_argument_change_nothing_bad`],
    /// and `field` with `value`.
    fn extreme_args(tool: &rmcp::model::Tool, ids: &Value, field: &str, value: &Value) -> Value {
        let mut args = Map::new();
        let required = tool
            .input_schema
            .get("required")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for name in required.iter().filter_map(Value::as_str) {
            let base = match name {
                "track" | "device" | "chain" | "clip" => ids[name].clone(),
                "scene" => json!(1),
                "kind" => json!("midi"),
                "key" => json!("effect:eq"),
                "param" => json!("0"),
                "value" => json!(0.5),
                "owner" => json!("master"),
                "target" => json!("volume"),
                "instrument" => json!("instrument:synth"),
                "transform" => json!({ "transpose": { "semitones": 1 } }),
                "generate" => json!({ "euclid": { "steps": 16, "pulses": 5 } }),
                _ => json!(""),
            };
            args.insert(name.to_owned(), base);
        }
        if args.get("track").is_none() && ["notes_read", "notes_write"].contains(&&*tool.name) {
            args.insert("track".into(), ids["track"].clone());
            args.insert("scene".into(), json!(1));
        }
        args.insert(field.to_owned(), value.clone());
        Value::Object(args)
    }

    #[test]
    fn extreme_numbers_in_each_tool_argument_change_nothing_bad() {
        // The tools that use files, the window or the renders have their own tests.
        // `task_next` waits for a task of the person: the tests of `companion` check it.
        const SKIP: [&str; 12] = [
            "task_next",
            "project_open",
            "project_save",
            "render",
            "analyze_file",
            "screenshot",
            "ui_find",
            "ui_click",
            "ui_drag",
            "ui_key",
            "console",
            "project_new",
        ];
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }));
        let track = c.project().tracks()[0].id.0;
        c.insert_scene(0).unwrap();
        call(
            &mut agent,
            &mut c,
            "clip_create",
            json!({ "track": track, "scene": 1, "bars": 1 }),
        );
        call(
            &mut agent,
            &mut c,
            "clip_create",
            json!({ "track": track, "bar": 1, "bars": 1 }),
        );
        call(
            &mut agent,
            &mut c,
            "device_add",
            json!({ "key": "effect:eq", "track": track }),
        );
        let device = c.project().tracks()[0].devices.last().map_or(0, |d| d.id.0);
        let clip = c.project().tracks()[0]
            .clips
            .first()
            .map_or(0, |cl| cl.id.0);
        assert!(device > 0 && clip > 0, "the setup made no device or clip");
        assert!(c.project().tracks()[0].slots[0].is_some());
        let ids = json!({ "track": track, "device": device, "clip": clip, "chain": 0 });
        let extremes = [
            json!(u64::MAX),
            json!(i64::MIN),
            json!(-1),
            json!(0),
            json!(1e300),
            json!(-1e300),
            json!(4.0e9),
            json!("NaN"),
            json!(""),
        ];
        let mut calls = 0;
        for tool in tools::definitions() {
            if SKIP.contains(&&*tool.name) {
                continue;
            }
            let Some(properties) = tool
                .input_schema
                .get("properties")
                .and_then(Value::as_object)
            else {
                continue;
            };
            for (field, schema) in properties {
                let kind = schema
                    .get("type")
                    .map(ToString::to_string)
                    .unwrap_or_default();
                if !kind.contains("integer") && !kind.contains("number") {
                    continue;
                }
                for value in &extremes {
                    let args = extreme_args(&tool, &ids, field, value);
                    let answer = call(&mut agent, &mut c, &tool.name, args.clone());
                    assert!(
                        !matches!(answer, Answer::Error(ref e) if e.is_empty()),
                        "{} {args}",
                        tool.name
                    );
                    calls += 1;
                    c.tick();
                    let settings = c.settings();
                    assert!(
                        settings.tempo.is_finite()
                            && settings.loop_range.start().is_finite()
                            && settings.loop_range.end().is_finite(),
                        "{} {args}",
                        tool.name
                    );
                    let text = c.project_file_text();
                    if let Err(error) = sounder_model::ProjectFile::from_text(&text) {
                        panic!("{} {args}: {error}", tool.name);
                    }
                }
            }
        }
        // The notes and the automation points carry numbers too.
        for value in [json!(1e300), json!(-1e300), json!(u64::MAX), json!(-1)] {
            for note in [
                json!({ "start": value, "length": 1.0, "pitch": 60 }),
                json!({ "start": 0.0, "length": value, "pitch": 60 }),
                json!({ "start": 0.0, "length": 1.0, "pitch": value }),
                json!({ "start": 0.0, "length": 1.0, "pitch": 60, "velocity": value }),
            ] {
                call(
                    &mut agent,
                    &mut c,
                    "notes_write",
                    json!({ "track": track, "scene": 1, "notes": [note] }),
                );
            }
            call(
                &mut agent,
                &mut c,
                "automation_write",
                json!({ "owner": "master", "target": "volume",
                        "points": [{ "beat": value, "value": 0.5 }, { "beat": 1.0, "value": value }] }),
            );
            c.tick();
            let text = c.project_file_text();
            if let Err(error) = sounder_model::ProjectFile::from_text(&text) {
                panic!("notes or points with {value}: {error}");
            }
        }
        assert!(calls > 200, "{calls}");
    }

    /// Phase 94: each tool answers in the one envelope `{"summary",
    /// "result", "messages"}` with a summary, and the stems are a list of
    /// objects with RMS and peak.
    #[test]
    fn each_tool_answers_in_one_envelope() {
        // The window tools answer in the window (the server wraps them, see
        // `server::tests`). `task_next` waits for a task of the person.
        // `project_new` would clear the project of the other tools.
        const SKIP: [&str; 11] = [
            "task_next",
            "track_remove",
            "freeze_all",
            "project_save",
            "project_open",
            "screenshot",
            "ui_find",
            "ui_click",
            "ui_drag",
            "ui_key",
            "project_new",
        ];
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        two_bar_song(&mut agent, &mut c);
        let track = c.project().tracks()[0].id.0;
        call(
            &mut agent,
            &mut c,
            "device_add",
            json!({ "key": "effect:eq", "track": track }),
        );
        let device = c.project().tracks()[0].devices.last().map_or(0, |d| d.id.0);
        let clip = c.project().tracks()[0].clips[0].id.0;
        c.add_scene("one");
        // Sections after the content: their edits do not change the other tools.
        for bar in [100.0, 104.0, 108.0] {
            c.add_locator(bar * 3_840.0, "Part");
        }
        let preset = agent
            .catalog(&c)
            .entries
            .iter()
            .find(|e| e.name == "Kick" && e.item.key().contains("builtin.synth2"))
            .map(|e| e.item.key())
            .unwrap();
        let ids = json!({ "track": track, "device": device, "clip": clip, "chain": 0 });
        // The inputs of the tools with no useful required fields only.
        let inputs = json!({
            "clip_create": { "track": track, "bar": 3, "bars": 1 },
            "notes_read": { "clip": clip },
            "notes_write": { "clip": clip, "notes": [{ "start": 0, "length": 1, "pitch": 60 }] },
            "launch": { "scene": 1 },
            "params_read": { "device": device },
            "param_set": { "device": device, "param": "0", "value": 0.5 },
            "notes_transform": { "clip": clip, "transform": { "kind": "invert" } },
            "notes_generate": { "clip": clip,
                "generate": { "kind": "euclid", "steps": 16, "pulses": 5, "pitch": 36 } },
            "scene_set": { "scene": 1, "tempo": 120 },
            "track_input": { "track": track, "monitor": "auto" },
            "clip_groove": { "clip": clip },
            "render_diff": { "undo_steps": 1 },
            "render_variants": { "change": "volume", "track": track, "values": [-6, 0] },
            "pattern_view": { "track": track },
            "sound_check": { "track": track },
            "preset_info": { "preset": preset },
            "preset_preview": { "preset": preset },
            "clip_warp": { "clip": clip, "bars": 1 },
            "clip_stretch": { "clip": clip, "factor": 2.0 },
            "section_move": { "section": 1 },
            "section_duplicate": { "section": 1 },
            "section_delete": { "section": 1 },
            "section_to_scene": { "section": 1 },
            "scenes_to_arrangement": { "scenes": [1] },
            "synth_patch_read": { "track": track, "only_changed": true },
            "synth_patch_write": { "track": track,
                "patch": { "params": { "Filter 1 cutoff": "900 Hz" } } },
            "mod_route": { "track": track, "source": "LFO 3", "target": "Filter 1 cutoff" },
            "wavetable_make": { "track": track, "osc": 1, "factory": "Basic Shapes" },
        });
        // The renders of a track run last: they change the track.
        let mut list = tools::definitions();
        list.sort_by_key(|t| {
            (t.name.starts_with("track_") && t.name != "track_add") || t.name == "device_remove"
        });
        let mut answers = 0;
        for tool in list {
            if SKIP.contains(&&*tool.name) {
                continue;
            }
            let mut args = match inputs.get(&*tool.name) {
                Some(input) => input.clone(),
                None => extreme_args(&tool, &ids, "_", &Value::Null),
            };
            args.as_object_mut().map(|m| m.remove("_"));
            let (reply, answer) = tokio::sync::oneshot::channel();
            let Value::Object(args) = args else {
                panic!("an object");
            };
            agent.handle(
                &mut c,
                Call {
                    tool: tool.name.to_string(),
                    args,
                    client: None,
                    reply,
                    progress: Arc::default(),
                },
            );
            let value = match raw_answer(answer) {
                Answer::Json(value) | Answer::Pictures(value, _) => value,
                Answer::Image(_) => panic!("{}: a picture alone", tool.name),
                Answer::Error(e) => {
                    if std::env::var_os("SOUNDER_PRINT_FIELDS").is_some() {
                        println!("ERR {} | {e}", tool.name);
                    }
                    continue;
                }
            };
            let keys: Vec<&String> = value
                .as_object()
                .map(|m| m.keys().collect())
                .unwrap_or_default();
            assert!(super::super::is_envelope(&value), "{}: {value}", tool.name);
            assert!(
                !value["summary"].as_str().unwrap_or_default().is_empty(),
                "{}: {value}",
                tool.name
            );
            assert_eq!(keys.len(), 3);
            if std::env::var_os("SOUNDER_PRINT_FIELDS").is_some() {
                let fields: Vec<&String> = value["result"].as_object().unwrap().keys().collect();
                println!("{} | {} | {fields:?}", tool.name, value["summary"]);
            }
            answers += 1;
            c.tick();
        }
        assert!(answers >= 40, "{answers} tools answered");

        // The stems are a list of objects, also each track inside a group.
        let group = c
            .group_tracks(&[c.project().tracks()[0].id, c.project().tracks()[1].id])
            .unwrap();
        for (stems, count) in [(json!(true), 0), (json!("leaf"), 2)] {
            let (reply, answer) = tokio::sync::oneshot::channel();
            let Value::Object(args) = json!({ "range": "1-2", "tail_seconds": 0, "stems": stems })
            else {
                panic!("an object");
            };
            agent.handle(
                &mut c,
                Call {
                    tool: "render".into(),
                    args,
                    client: None,
                    reply,
                    progress: Arc::default(),
                },
            );
            let Answer::Json(value) = raw_answer(answer) else {
                panic!("render gives JSON");
            };
            let list = value["result"]["stems"].as_array().expect("a list");
            let name = json!(c.project().track(group).unwrap().name);
            let members = list.iter().filter(|s| s["group"] == name).count();
            let groups = list.iter().filter(|s| s["kind"] == "group").count();
            assert_eq!(
                (members, groups),
                (count, usize::from(count == 0)),
                "{stems}: {value}"
            );
            for stem in list {
                assert!(stem.is_object());
                assert!(stem["rms_dbfs"].is_number() && stem["peak_dbfs"].is_number());
                assert!(stem["under_100hz_percent"].is_number());
            }
        }
    }

    /// Phase 94: `masking` never counts a track against its own group or
    /// its own return track: the parts are the tracks inside the groups,
    /// each with the sound of its sends in the return tracks.
    #[test]
    fn masking_parts_are_the_tracks_with_their_returns() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default());
        two_bar_song(&mut agent, &mut c);
        let (a, b) = (c.project().tracks()[0].id, c.project().tracks()[1].id);
        let group = c.group_tracks(&[a, b]).unwrap();
        let reverb = c.add_return("Verb");
        c.set_send(a, reverb, 1.0, false).unwrap();
        let masking = json_of(call(
            &mut agent,
            &mut c,
            "masking",
            json!({ "range": "1-2" }),
        ));
        let parts: Vec<&str> = masking["shares"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|s| s["part"].as_str())
            .collect();
        let names = |id| c.project().track(id).unwrap().name.clone();
        assert!(parts.contains(&names(a).as_str()) && parts.contains(&names(b).as_str()));
        assert!(!parts.contains(&names(group).as_str()), "{masking}");
        assert!(!parts.contains(&"Verb"), "{masking}");
        for pair in masking["pairs"].as_array().unwrap() {
            let pair = pair["parts"].to_string();
            assert!(
                !pair.contains("Verb") && !pair.contains(&names(group)),
                "{pair}"
            );
        }
    }
}
