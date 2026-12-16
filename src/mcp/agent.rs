//! The tools on the thread that owns the controller.
//!
//! [`Agent::handle`] runs one tool call: it reads the input, makes the same
//! controller calls as the window and the console, and sends the answer. The
//! changes of one call become one undo step with the name "Agent: <tool>".
//! A render runs in a worker thread and answers later.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicU32;
use std::thread;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use sounder_core::level::{db_to_gain, gain_to_db};
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_dsp::param::{ParamInfo, note_name};
use sounder_engine::{ChannelParam, ChannelTarget, DeviceId, ReturnId, TrackId};
use sounder_io::export::{FileType, WavFormat};
use sounder_model::{AutomationTarget, ClipId, Note, SlotClip, TimelineContent};
use sounder_plugin::Owner;

use super::analysis::{self, Analysis};
use super::paths::{Roots, agent_dir};
use super::tools::{self, *};
use super::{Answer, Call};
use crate::browser::{self, Catalog, Category, ScanInput};
use crate::console::{self, ConsoleCommand};
use crate::controller::{
    ClipRef, Controller, InstrumentChoice, NewTrack, Notice, NoticeKind, Place,
};
use crate::project_io::{ExportContent, ExportRange, ExportRequest, range_ticks};

/// The most lines in the agent log.
const LOG_LINES: usize = 20;

/// The longest tail of a render in seconds.
const MAX_TAIL_SECONDS: f64 = 10.0;

/// The folder for renders in the project folder.
const RENDER_FOLDER: &str = "Renders";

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
    /// The number of undo steps before the call, if the call made an undo
    /// step. Undo to this depth puts back the project before the call.
    pub undo_depth: Option<usize>,
}

/// The message to an agent while the user pauses it.
pub const PAUSED: &str = "The user paused the agent in Sounder. Do not call more tools. \
Wait until the user tells you to go on.";

/// What [`Agent::handle`] did with a call.
#[derive(Debug)]
pub struct Handled {
    /// The messages of Sounder during the call. The window shows them too.
    pub notices: Vec<Notice>,
    /// A call that only the window can answer (`screenshot`), or `None`.
    pub window_call: Option<Call>,
}

/// The output of the console commands: the standard output in the `--mcp` mode.
pub trait ConsoleOutput {
    /// Run `run` and give the text that it printed.
    fn collect(&self, run: &mut dyn FnMut()) -> String;
}

/// The state of the tools on the controller thread.
pub struct Agent {
    roots: Roots,
    output: Option<Box<dyn ConsoleOutput>>,
    log: VecDeque<LogLine>,
    last_call: Option<Instant>,
    catalog: Option<Catalog>,
    renders: usize,
    /// The agent program from the last call, or `None`.
    client: Option<String>,
    /// Tells if the user blocks new tool calls.
    paused: bool,
}

impl Agent {
    /// Make the agent state. `roots` gives the allowed folders, `output`
    /// collects the printed answers of console commands (`None`: they go to
    /// the terminal).
    pub fn new(roots: Roots, output: Option<Box<dyn ConsoleOutput>>) -> Self {
        Self {
            roots,
            output,
            log: VecDeque::new(),
            last_call: None,
            catalog: None,
            renders: 0,
            client: None,
            paused: false,
        }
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
        if call.tool == "screenshot" {
            self.add_log(&call.tool, Ok(()), None);
            return Handled {
                notices: Vec::new(),
                window_call: Some(call),
            };
        }
        let depth = controller.history_depth();
        let Call {
            tool, args, reply, ..
        } = call;
        let result = if tool == "render" {
            // The render answers from its worker thread.
            match self.render(controller, args) {
                Ok(task) => {
                    thread::spawn(move || {
                        // The agent is gone if the receiver is gone: no answer is needed.
                        let _ = reply.send(Answer::of(task()));
                    });
                    self.add_log(&tool, Ok(()), None);
                    return Handled {
                        notices: controller.take_notices(),
                        window_call: None,
                    };
                }
                Err(message) => Err(message),
            }
        } else {
            self.run(controller, &tool, args)
        };
        controller.squash_history(depth, &format!("Agent: {tool}"));
        let notices = controller.take_notices();
        let changed = (controller.history_depth() > depth).then_some(depth);
        self.add_log(
            &tool,
            result.as_ref().map(|_| ()).map_err(Clone::clone),
            changed,
        );
        let answer = match result {
            Ok(value) if notices.is_empty() => Answer::Json(value),
            Ok(value) => Answer::Json(json!({ "result": value, "messages": messages(&notices) })),
            Err(message) => Answer::Error(message),
        };
        // The agent is gone if the receiver is gone: no answer is needed.
        let _ = reply.send(answer);
        Handled {
            notices,
            window_call: None,
        }
    }

    fn add_log(&mut self, tool: &str, result: Result<(), String>, undo_depth: Option<usize>) {
        if self.log.len() == LOG_LINES {
            self.log.pop_front();
        }
        self.log.push_back(LogLine {
            tool: tool.to_owned(),
            failed: result.is_err(),
            result: result.err().unwrap_or_else(|| "done".into()),
            at: Instant::now(),
            undo_depth,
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
            "track_remove" => {
                c.remove_track(TrackId(input::<TrackArgs>(args)?.track))?;
                Ok(json!("The track is removed."))
            }
            "track_set" => track_set(c, input(args)?),
            "clip_create" => clip_create(c, input(args)?),
            "notes_read" => {
                let ClipArgs { clip, track, scene } = input(args)?;
                notes_read(c, clip_ref(clip, track, scene)?)
            }
            "notes_write" => notes_write(c, input(args)?),
            "launch" => launch(c, input(args)?),
            "stop_clips" => {
                c.stop_clips(input::<StopArgs>(args)?.track.map(TrackId));
                Ok(json!("The clips stop at the next grid step."))
            }
            "browser_search" => self.browser_search(c, input(args)?),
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
            "automation_read" => automation_read(c, &input(args)?),
            "automation_write" => automation_write(c, input(args)?),
            "analyze_file" => {
                let path = self.path(c, &input::<PathArgs>(args)?.path)?;
                let options =
                    c.import_options(c.sample_rate().unwrap_or(crate::project_io::EXPORT_RATE));
                analysis::analyze_file(&path, &options).map(|a| json!(a))
            }
            "console" => self.console(c, &input::<ConsoleArgs>(args)?.line),
            _ => Err(format!("Sounder has no tool `{tool}`.")),
        }
    }

    /// Check a path of the input.
    fn path(&self, c: &Controller, path: &str) -> Result<PathBuf, String> {
        self.roots.check(path, c.project_path())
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
            .filter(|e| category.is_none_or(|k| e.category == k))
            .filter(|e| e.matches(&args.query))
            .take(limit)
            .map(|e| {
                json!({
                    "key": e.item.key(),
                    "name": e.name,
                    "category": e.category.title(),
                    "group": e.group,
                    "detail": e.detail,
                    "tags": e.tags,
                })
            })
            .collect();
        Ok(json!(entries))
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
        Ok(json!({ "new_devices": devices, "new_tracks": new_tracks }))
    }

    /// Prepare a render: check the input and give the task for a worker thread.
    fn render(
        &mut self,
        c: &mut Controller,
        args: Map<String, Value>,
    ) -> Result<impl FnOnce() -> Result<Value, String> + Send + 'static, String> {
        let args: RenderArgs = input(args)?;
        let text = args.range.as_deref().unwrap_or("all");
        let range = ExportRange::parse(text).ok_or_else(|| {
            format!("`{text}` is not a range. Use all, loop or bars such as 5-8.")
        })?;
        let tail = args.tail_seconds.unwrap_or(2.0);
        if !(0.0..=MAX_TAIL_SECONDS).contains(&tail) {
            return Err(format!("The tail must be 0 to {MAX_TAIL_SECONDS} seconds."));
        }
        let content = match args.content {
            RenderContent::Mix => ExportContent::Mix,
            RenderContent::SessionClips => ExportContent::SessionClips,
        };
        check_render_length(c, range, content, tail)?;
        let dir = match c.project_path().and_then(Path::parent) {
            Some(folder) => folder.join(RENDER_FOLDER),
            None => agent_dir().join(RENDER_FOLDER),
        };
        std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot make {}: {e}", dir.display()))?;
        self.renders += 1;
        let request = ExportRequest {
            path: dir.join(format!("render-{}-{}.wav", unix_seconds(), self.renders)),
            file_type: FileType::Wav,
            format: WavFormat::Float32,
            dither: false,
            range,
            tail_seconds: tail,
            content,
        };
        let options = c.import_options(c.sample_rate().unwrap_or(crate::project_io::EXPORT_RATE));
        let task = c.export_task(request, Arc::new(AtomicU32::new(0)));
        Ok(move || {
            let summary = task()?;
            let files: Vec<Value> = summary
                .files
                .iter()
                .map(|file| {
                    let analysis: Result<Analysis, String> = analysis::analyze_file(file, &options);
                    match analysis {
                        Ok(a) => json!({ "file": file, "analysis": a }),
                        Err(e) => json!({ "file": file, "error": e }),
                    }
                })
                .collect();
            Ok(json!({ "seconds": summary.seconds, "files": files }))
        })
    }

    /// Run a console line. Paths must be in the allowed folders. No plugin scan.
    fn console(&mut self, c: &mut Controller, line: &str) -> Result<Value, String> {
        let Some(command) = console::parse(line)? else {
            return Ok(json!(""));
        };
        match &command {
            ConsoleCommand::Quit => return Err("Agents cannot stop Sounder.".into()),
            ConsoleCommand::Rescan => {
                return Err("Agents cannot start a plugin scan. Ask the user.".into());
            }
            _ => {}
        }
        for path in command.paths() {
            self.path(c, &path.to_string_lossy())?;
        }
        let mut result = Ok(());
        let mut command = Some(command);
        let mut run = || {
            if let Some(command) = command.take() {
                result = crate::console_app::execute(c, command);
            }
        };
        let printed = match &self.output {
            Some(output) => output.collect(&mut run),
            None => {
                run();
                String::new()
            }
        };
        result.map(|()| json!(printed.trim_end()))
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
            NoticeKind::Info => n.text.clone(),
            NoticeKind::Error => format!("Error: {}", n.text),
        })
        .collect()
}

/// Give the seconds since 1970 for file names.
fn unix_seconds() -> u64 {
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
fn project_info(c: &Controller) -> Value {
    let project = c.project();
    let settings = c.settings();
    let tempo = settings.tempo;
    let devices = |list: &[sounder_model::DeviceModel]| -> Vec<Value> {
        list.iter()
            .map(|d| json!({ "device": d.id.0, "name": d.name(), "bypass": d.bypass }))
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
                        SlotClip::Audio(_) => ("audio", None, None),
                    };
                    Some(json!({
                        "scene": scene + 1,
                        "name": slot.name,
                        "kind": kind,
                        "length_beats": length,
                        "notes": notes,
                        "state": format!("{:?}", c.slot_state(t.id, scene)).to_lowercase(),
                    }))
                })
                .collect();
            let clips: Vec<Value> = t
                .clips
                .iter()
                .map(|clip| {
                    let (kind, notes) = match &clip.content {
                        TimelineContent::Midi(midi) => ("midi", Some(midi.clip.notes().len())),
                        TimelineContent::Audio(_) => ("audio", None),
                    };
                    json!({
                        "clip": clip.id.0,
                        "name": clip.name,
                        "kind": kind,
                        "start_beat": beats(clip.start()),
                        "length_beats": beats(clip.length(tempo)),
                        "notes": notes,
                    })
                })
                .collect();
            let instrument = t.instrument.as_ref().map(|i| match &i.plugin {
                Some(plugin) => plugin.name.clone(),
                None => browser::instrument_name(i.kind).to_owned(),
            });
            json!({
                "track": t.id.0,
                "name": t.name,
                "kind": if t.is_midi() { "midi" } else { "audio" },
                "instrument": instrument,
                "armed": t.armed,
                "mute": t.channel.mute,
                "solo": t.channel.solo,
                "volume_db": db(t.channel.volume),
                "pan": t.channel.pan,
                "devices": devices(&t.devices),
                "slots": slots,
                "clips": clips,
            })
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
        .map(|(i, s)| json!({ "scene": i + 1, "name": s.name }))
        .collect();
    let (undo, redo) = c.history_labels();
    json!({
        "file": c.project_path(),
        "name": c.project_name(),
        "tempo": tempo,
        "time_signature": settings.time_signature.to_string(),
        "playing": settings.playing,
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
        "scenes": scenes,
        "undo": undo.iter().rev().take(10).collect::<Vec<_>>(),
        "redo": redo.iter().take(10).collect::<Vec<_>>(),
    })
}

fn transport(c: &mut Controller, args: TransportArgs) -> Result<Value, String> {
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

fn track_add(c: &mut Controller, args: TrackAddArgs) -> Result<Value, String> {
    let new = match args.kind {
        TrackKind::Audio if args.instrument.is_some() => {
            return Err("An audio track has no instrument.".into());
        }
        TrackKind::Audio => NewTrack::Audio,
        TrackKind::Midi => NewTrack::Midi(Some(instrument_choice(args.instrument.as_deref())?)),
    };
    let id = c.add_track(new, None)?;
    if let Some(name) = &args.name {
        c.rename_track(id, name)?;
    }
    Ok(json!({ "track": id.0 }))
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
        .ok_or_else(|| format!("No track {track}."))?;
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

/// Give a clip reference from the input: a timeline clip, or a track and a scene.
fn clip_ref(
    clip: Option<u32>,
    track: Option<u32>,
    scene: Option<usize>,
) -> Result<ClipRef, String> {
    match (clip, track, scene) {
        (Some(id), None, None) => Ok(ClipRef::Timeline(ClipId(id))),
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
    let bar_ticks = f64::from(c.settings().time_signature.ticks_per_bar());
    let length = args.bars.unwrap_or(1.0) * bar_ticks;
    let clip = match (args.scene, args.bar) {
        (Some(scene), None) if scene >= 1 => {
            let scene = scene - 1;
            if scene >= c.project().scenes().len() {
                return Err(format!(
                    "The project has {} scenes. Add one with the console command `addscene`.",
                    c.project().scenes().len()
                ));
            }
            c.insert_midi_clip(track, scene)?;
            let clip = ClipRef::Slot(track, scene);
            c.set_midi_clip_length(clip, length)?;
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
    let (_, midi) = c
        .midi_clip(clip)
        .ok_or("The clip does not exist or is not a MIDI clip.")?;
    let notes: Vec<Value> = midi
        .notes()
        .iter()
        .enumerate()
        .map(|(index, n)| {
            json!({
                "index": index,
                "pitch": n.pitch,
                "note": note_name(n.pitch),
                "start": beats(n.start),
                "length": beats(n.length),
                "velocity": n.velocity,
                "chance": n.chance,
                "muted": n.muted,
            })
        })
        .collect();
    Ok(json!({
        "clip": clip_json(clip),
        "length_beats": beats(midi.length()),
        "loop_start_beat": beats(midi.loop_start()),
        "looped": midi.looped,
        "notes": notes,
    }))
}

fn notes_write(c: &mut Controller, args: NotesWriteArgs) -> Result<Value, String> {
    let clip = clip_ref(args.clip, args.track, args.scene)?;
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
    Ok(note)
}

fn launch(c: &mut Controller, args: LaunchArgs) -> Result<Value, String> {
    let scenes = c.project().scenes().len();
    if args.scene == 0 || args.scene > scenes {
        return Err(format!("The scene must be 1 to {scenes}."));
    }
    match args.track {
        Some(track) => {
            c.project()
                .track(TrackId(track))
                .ok_or_else(|| format!("No track {track}."))?;
            c.press_slot(TrackId(track), args.scene - 1);
            c.release_slot(TrackId(track), args.scene - 1);
        }
        None => c.launch_scene(args.scene - 1)?,
    }
    Ok(json!("Launched. The transport plays."))
}

/// Read a browser category.
fn parse_category(text: &str) -> Result<Category, String> {
    Ok(match text {
        "instruments" => Category::Instruments,
        "midi_effects" => Category::MidiEffects,
        "audio_effects" => Category::AudioEffects,
        "plugins" => Category::Plugins,
        "presets" => Category::Presets,
        "kits" => Category::Kits,
        "samples" => Category::Samples,
        _ => {
            return Err(format!(
                "`{text}` is not a category. Use instruments, midi_effects, audio_effects, plugins, presets, kits or samples."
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
                .map(|d| (d.id, channel.clone(), d.name().to_owned())),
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
#[derive(Debug, Clone, Copy)]
enum ParamOwner {
    Device(DeviceId),
    Instrument(TrackId),
}

fn param_owner(device: Option<u32>, track: Option<u32>) -> Result<ParamOwner, String> {
    match (device, track) {
        (Some(device), None) => Ok(ParamOwner::Device(DeviceId(device))),
        (None, Some(track)) => Ok(ParamOwner::Instrument(TrackId(track))),
        _ => Err("Give `device`, or `track` for the instrument of a track.".into()),
    }
}

/// Give the parameter descriptions and the values of an owner.
fn params_of(
    c: &Controller,
    owner: ParamOwner,
) -> Result<(&'static [ParamInfo], Vec<f32>), String> {
    match owner {
        ParamOwner::Device(id) => {
            let device = c
                .project()
                .device(id)
                .ok_or_else(|| format!("No device {id}."))?;
            Ok((sounder_engine::model_params(device), device.params.clone()))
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
    let list: Vec<Value> = infos
        .iter()
        .zip(values)
        .enumerate()
        .map(|(i, (info, value))| {
            json!({
                "param": i + 1,
                "name": info.name,
                "section": info.group,
                "value": value,
                "text": info.format(value),
                "min": info.min,
                "max": info.max,
                "default": info.default,
                "unit": format!("{:?}", info.unit),
                "steps": info.steps,
            })
        })
        .collect();
    Ok(json!(list))
}

fn param_set(c: &mut Controller, args: ParamSetArgs) -> Result<Value, String> {
    let owner = param_owner(args.device, args.track)?;
    let (infos, _) = params_of(c, owner)?;
    let index = param_index(infos, &args.param)?;
    let info = infos[index];
    let value = match &args.value {
        Value::Number(n) => n
            .as_f64()
            .map(|v| info.clamp(v as f32))
            .ok_or("The value is not a number.")?,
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
        })?,
        Value::Bool(on) => f32::from(u8::from(*on)),
        _ => return Err("The value must be a number or a text.".into()),
    };
    let set = match owner {
        ParamOwner::Device(id) => c.set_device_param(id, index, value)?,
        ParamOwner::Instrument(track) => c.set_instrument_param(track, index, value)?,
    };
    Ok(json!({ "param": index + 1, "name": info.name, "value": set, "text": info.format(set) }))
}

/// Find a parameter by number (1 is the first) or by name (case is ignored).
fn param_index(infos: &[ParamInfo], param: &str) -> Result<usize, String> {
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
    Ok(json!({ "points": points }))
}

fn automation_write(c: &mut Controller, args: AutomationArgs) -> Result<Value, String> {
    let (owner, target) = automation_owner(&args)?;
    if args.points.len() > MAX_NOTES {
        return Err(format!("At most {MAX_NOTES} points in one call."));
    }
    let points = args
        .points
        .iter()
        .map(|p| {
            let value = match &p.value {
                Value::Number(n) => n
                    .as_f64()
                    .map(|v| v as f32)
                    .ok_or("The value is not a number.")?,
                Value::String(text) => console::parse_automation_value(text)?,
                Value::Bool(on) => f32::from(u8::from(*on)),
                _ => return Err("A value must be a number or a text.".to_owned()),
            };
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

/// Check that a render is at most [`tools::MAX_RENDER_SECONDS`] long.
fn check_render_length(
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
            0.0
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

#[cfg(test)]
mod tests {
    use sounder_model::InstrumentKind;

    use super::*;

    /// Run one tool call and give its answer.
    fn call(agent: &mut Agent, c: &mut Controller, tool: &str, args: Value) -> Answer {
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
            },
        );
        answer.blocking_recv().expect("an answer")
    }

    #[test]
    fn log_keeps_the_undo_depth_and_pause_blocks_calls() {
        let mut c = crate::controller::offline_controller();
        let mut agent = Agent::new(Roots::default(), None);
        let start = c.history_depth();
        let answer = call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }));
        assert!(matches!(answer, Answer::Json(_)), "{answer:?}");
        call(&mut agent, &mut c, "project_info", json!({}));
        let lines: Vec<_> = agent.log().collect();
        assert_eq!(lines[0].undo_depth, Some(start));
        // A call that reads only makes no undo step.
        assert_eq!(lines[1].undo_depth, None);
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

    #[test]
    fn clip_refs_need_one_form() {
        assert_eq!(
            clip_ref(Some(3), None, None),
            Ok(ClipRef::Timeline(ClipId(3)))
        );
        assert_eq!(
            clip_ref(None, Some(2), Some(1)),
            Ok(ClipRef::Slot(TrackId(2), 0))
        );
        assert!(clip_ref(None, Some(2), Some(0)).is_err());
        assert!(clip_ref(Some(3), Some(2), Some(1)).is_err());
        assert!(clip_ref(None, None, None).is_err());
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
        };
        let made = note(&good).unwrap();
        assert_eq!(made.start, 1.5 * f64::from(TICKS_PER_QUARTER));
        assert_eq!((made.velocity, made.chance), (100, 50));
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
        ] {
            assert!(note(&bad).is_err(), "{bad:?}");
        }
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
}
