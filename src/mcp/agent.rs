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
pub(super) mod tests;
