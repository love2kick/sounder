//! The console mode: reads text commands, calls the controller and prints the results.

use std::io::{BufRead, IsTerminal};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use sounder_core::level::gain_to_db;
use sounder_dsp::ParamInfo;
use sounder_engine::{ChannelParam, ChannelTarget, TrackId};
use sounder_model::{InstrumentKind, MidiInputRoute, MidiOutputRoute, SlotState};

use crate::audio_edit::SliceMode;
use crate::browser;
use crate::candidates::MAX_CANDIDATES;
use crate::console::{
    self, ConsoleCommand, EditCommand, PortChoice, SceneChoice, SliceSpec, SongCommand,
};
use crate::controller::{
    self, ArrangeError, Controller, DeviceChoice, InstrumentChoice, NewTrack, NoticeKind, Place,
    RecordLength, percent,
};
use crate::stop_watch::{self, Stage};
use crate::views;

/// The time between two runs of the control loop.
const TICK: Duration = Duration::from_millis(50);
/// The time between two runs of the control loop while a plugin window is open.
const WINDOW_TICK: Duration = Duration::from_millis(5);
/// The longest wait for the import of a patch sample.
const SAMPLE_WAIT: Duration = Duration::from_secs(60);

/// The longest wait for the signal of a closed terminal after the end of its input.
const HANGUP_WAIT: Duration = Duration::from_millis(500);

/// Open the window of a plugin on the desktop. Only this command opens a window.
fn open_window(controller: &mut Controller, owner: sounder_plugin::Owner) -> Result<(), String> {
    controller.set_plugin_desktop(Some(sounder_plugin::Desktop::default()));
    controller.open_plugin_window(owner)
}

/// Run the console until the user types `quit` or closes the console input.
pub fn run(mut controller: Controller) {
    let terminal = std::io::stdin().is_terminal();
    // The loop below looks for the stop in each tick.
    stop_watch::start(|| {});
    let lines = spawn_console_reader();
    say!("Type `help` to see the commands.");
    if let Some(autosave) = controller.recovery() {
        say!(
            "Sounder did not stop correctly. An autosave exists: {}. Type `recover` to open it, or `discard` to delete it.",
            autosave.display()
        );
    }
    let mut quit_warned = false;
    loop {
        if stop_watch::take_request() {
            stop_for_system(controller);
            return;
        }
        sounder_plugin::pump_messages();
        let tick = if controller.pump_plugin_windows().open {
            WINDOW_TICK
        } else {
            TICK
        };
        match lines.recv_timeout(tick) {
            Ok(line) => {
                if !handle_line(&mut controller, &line, &mut quit_warned) {
                    break;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                if terminal && stop_watch::take_request_within(HANGUP_WAIT) {
                    stop_for_system(controller);
                    return;
                }
                break;
            }
        }
        controller.tick();
        print_notices(&mut controller);
    }
    // The console input can close right after `export`: the file is done first (D104).
    if controller.export_progress().is_some() {
        say!("Waiting for the export to end.");
        controller.wait_export(false);
        print_notices(&mut controller);
    }
    controller.shutdown();
}

/// Stop at the word of the system: write the autosave of unsaved changes. It prints
/// nothing, because the terminal can be gone.
fn stop_for_system(mut controller: Controller) {
    controller.autosave_now();
    stop_watch::reach(Stage::Saved);
    controller.shutdown();
    stop_watch::reach(Stage::Stopped);
}

fn print_notices(controller: &mut Controller) {
    for notice in controller.take_notices() {
        match notice.kind {
            NoticeKind::Info | NoticeKind::Log => say!("{}", notice.text),
            NoticeKind::Error => say!("Error: {}", notice.text),
        }
    }
}

/// Handle one console line. Give `false` if the user wants to stop.
fn handle_line(controller: &mut Controller, line: &str, quit_warned: &mut bool) -> bool {
    let command = match console::parse(line) {
        Ok(Some(command)) => command,
        Ok(None) => return true,
        Err(message) => {
            say!("{message}");
            return true;
        }
    };
    if matches!(command, ConsoleCommand::Quit) {
        if controller.is_dirty() && !*quit_warned {
            *quit_warned = true;
            say!(
                "The project has unsaved changes. Type `save`, or `quit` again to stop without a save."
            );
            return true;
        }
        return false;
    }
    if let Err(message) = execute(controller, command) {
        say!("{message}");
    }
    true
}

/// Run one console line from the command palette of the window.
///
/// Gives the printed answer of the command (empty for most commands). The
/// notices of the controller show in the window.
///
/// # Errors
///
/// Gives the text of a parse error or of a failed command. `quit` is an
/// error: the window closes Sounder.
pub fn run_window_line(controller: &mut Controller, line: &str) -> Result<String, String> {
    match console::parse(line)? {
        None => Ok(String::new()),
        Some(ConsoleCommand::Quit) => Err("Close the window to stop Sounder.".to_owned()),
        Some(command) => {
            let (result, text) = crate::console_out::capture(|| execute(controller, command));
            result.map(|()| text)
        }
    }
}

/// Run one console command. The caller handles `quit`.
pub fn execute(controller: &mut Controller, command: ConsoleCommand) -> Result<(), String> {
    match command {
        ConsoleCommand::Play => {
            controller.play();
            Ok(())
        }
        ConsoleCommand::Stop => {
            controller.stop();
            Ok(())
        }
        ConsoleCommand::Goto(bar) => {
            controller.locate_bar(bar);
            Ok(())
        }
        ConsoleCommand::Position => {
            controller.tick();
            views::print_position(controller);
            Ok(())
        }
        ConsoleCommand::Tempo(bpm) => {
            controller.set_tempo(bpm);
            Ok(())
        }
        ConsoleCommand::Signature(signature) => {
            controller.set_signature(signature);
            Ok(())
        }
        ConsoleCommand::Loop { start_bar, bars } => controller.set_loop_bars(start_bar, bars),
        ConsoleCommand::LoopEnabled(enabled) => {
            controller.set_loop_enabled(enabled);
            Ok(())
        }
        ConsoleCommand::Metronome(enabled) => {
            controller.set_metronome(enabled);
            Ok(())
        }
        ConsoleCommand::Load(path) => {
            let text = format!("Loading {} ...", path.display());
            controller.load(path).map(|()| say!("{text}"))
        }
        ConsoleCommand::Tracks => {
            views::print_tracks(
                controller.project(),
                controller.settings().time_signature,
                controller.pending_imports(),
            );
            Ok(())
        }
        ConsoleCommand::Remove(id) => controller.remove_track(id),
        ConsoleCommand::AudioTrack(after) => controller
            .add_track(NewTrack::Audio, after)
            .map(|id| say!("Track {id}: audio.")),
        ConsoleCommand::DuplicateTrack(id) => controller.duplicate_track(id).map(|copy| {
            let track = controller.project().track(copy);
            let name = track.map_or("", |t| t.name.as_str());
            say!("Track {copy}: {name}, a copy of track {id}.");
        }),
        ConsoleCommand::Rename(id, name) => controller.rename_track(id, &name),
        ConsoleCommand::GroupTracks(tracks) => controller
            .group_tracks(&tracks)
            .map(|id| say!("Track {id}: a group track.")),
        ConsoleCommand::Ungroup(group) => controller.ungroup(group),
        ConsoleCommand::Fold(group, folded) => controller.set_folded(group, folded),
        ConsoleCommand::Output(track, output) => controller.set_track_output(track, output),
        ConsoleCommand::Input(track, None) => controller
            .set_audio_input(track, None)
            .and_then(|()| controller.set_resample(track, false)),
        ConsoleCommand::Input(track, input) => controller.set_audio_input(track, input),
        ConsoleCommand::Resample(track, on) => controller.set_resample(track, on),
        ConsoleCommand::Sidechain(device, sidechain) => controller.set_sidechain(device, sidechain),
        ConsoleCommand::TrackDelay(track, ms) => controller.set_track_delay(track, ms),
        ConsoleCommand::Crossfade(track, side) => controller.set_crossfade(track, side),
        ConsoleCommand::Crossfader(position) => {
            controller.set_crossfader(position);
            Ok(())
        }
        ConsoleCommand::MoveTrack(track, position) => controller.move_track(track, position),
        ConsoleCommand::Render(track, mode) => controller.render_track(track, mode),
        ConsoleCommand::BounceRange(tracks, range, in_place, tail) => controller
            .bounce_export_range(&tracks, range, in_place, tail)
            .map(|_| ()),
        ConsoleCommand::Unfreeze(track) => controller.unfreeze(track),
        ConsoleCommand::Routing => {
            print_routing(controller);
            Ok(())
        }
        ConsoleCommand::Instrument(track, kind) => {
            controller.set_instrument(track, kind.map(InstrumentChoice::Builtin))
        }
        ConsoleCommand::ConvertSynth(track) => controller.convert_synth(track),
        ConsoleCommand::Session => {
            controller.tick();
            views::print_session(controller);
            Ok(())
        }
        ConsoleCommand::LaunchSlot(track, scene) => {
            if !controller.launch_slot(track, scene) {
                say!("The clip plays already. `stopclip {track}` stops it.");
            }
            Ok(())
        }
        ConsoleCommand::ReleaseSlot(track, scene) => {
            controller.release_slot(track, scene);
            Ok(())
        }
        ConsoleCommand::LaunchScene(Some(scene)) => controller.launch_scene(scene),
        ConsoleCommand::LaunchScene(None) => controller.launch_selected_scene(),
        ConsoleCommand::SelectScene(choice) => {
            match choice {
                SceneChoice::Index(scene) => controller.select_scene(scene),
                SceneChoice::Selected => {}
                SceneChoice::Up => controller.move_scene_selection(-1),
                SceneChoice::Down => controller.move_scene_selection(1),
            }
            say!("Scene {} is selected.", controller.selected_scene() + 1);
            Ok(())
        }
        ConsoleCommand::InsertScene(scene) => controller
            .insert_scene(scene)
            .map(|index| say!("Scene {} inserted.", index + 1)),
        ConsoleCommand::DuplicateScene(scene) => controller
            .duplicate_scene(scene)
            .map(|copy| say!("Scene {}: a copy of scene {}.", copy + 1, scene + 1)),
        ConsoleCommand::MoveScene(from, to) => controller.move_scene(from, to),
        ConsoleCommand::RemoveScene(scene) => controller.remove_scene(scene),
        ConsoleCommand::RenameScene(scene, name) => controller.rename_scene(scene, &name),
        ConsoleCommand::CaptureScene => controller
            .capture_scene()
            .map(|scene| say!("Scene {} has the clips that play.", scene + 1)),
        ConsoleCommand::Scenes => {
            views::print_scenes(controller);
            Ok(())
        }
        ConsoleCommand::SceneBars(scene, bars) => controller.set_scene_bars(scene, bars),
        ConsoleCommand::SceneRepeats(scene, times) => controller.set_scene_repeats(scene, times),
        ConsoleCommand::PlayLines(scene) => controller.play_lines(scene),
        ConsoleCommand::LeaveLineOrder => {
            controller.leave_line_order();
            Ok(())
        }
        ConsoleCommand::ToSong(part, place) => controller
            .copy_to_arrangement(&part, place)
            .map(|made| {
                say!("{}", made.text);
                if let Some(copy) = made.copy {
                    say!(
                        "`undo` takes it back. A copy of the project from before: {}",
                        copy.display()
                    );
                }
            })
            .map_err(|error| match &error {
                ArrangeError::NoCopy(_) => format!(
                    "{} Repair the folder, or type `replace nocopy` in place of `replace`.",
                    String::from(error)
                ),
                ArrangeError::Other(_) => error.into(),
            }),
        ConsoleCommand::SectionToLine(section) => controller
            .section_to_line(section)
            .map(|line| say!("{}", line.text)),
        ConsoleCommand::SceneTempo(scene, tempo) => controller.set_scene_tempo(scene, tempo),
        ConsoleCommand::SampleWarp(track, tempo) => {
            let mode = controller
                .project()
                .track(track)
                .and_then(|t| t.instrument.as_ref())
                .and_then(|i| i.sample(0))
                .and_then(|s| s.warp)
                .map(|w| w.mode)
                .unwrap_or_default();
            let warp = tempo.map(|tempo| sounder_model::SampleWarp { tempo, mode });
            controller.set_sample_warp(track, 0, warp)
        }
        ConsoleCommand::SampleWarpOn(track) => controller
            .turn_sample_warp_on(track, 0)
            .map(|bpm| say!("The sample follows the tempo. Its own tempo: {bpm:.2} BPM.")),
        ConsoleCommand::Cue(db) => {
            controller.set_cue(db);
            match db {
                Some(db) if controller.cue_active() => {
                    say!("Cue output on: {db:.1} dB on the outputs 3 and 4.")
                }
                Some(_) => say!(
                    "Cue output on. The output device has fewer than 4 channels: the preview plays in the master."
                ),
                None => say!("Cue output off."),
            }
            Ok(())
        }
        ConsoleCommand::Dim(on) => {
            controller.set_dim(on);
            say_dim(controller);
            Ok(())
        }
        ConsoleCommand::DimLevel(db) => {
            controller.set_dim_db(db);
            controller.set_dim(true);
            say_dim(controller);
            Ok(())
        }
        ConsoleCommand::Mono(on) => {
            controller.set_mono(on);
            if on {
                say!("You hear the sum of left and right on both sides.");
            } else {
                say!("You hear stereo.");
            }
            Ok(())
        }
        ConsoleCommand::ReferenceFile(path) => {
            if path.is_file() {
                say!("{} loads. `ref on` plays it.", path.display());
                controller.choose_reference(path);
                Ok(())
            } else {
                Err(format!("There is no file {}.", path.display()))
            }
        }
        ConsoleCommand::Reference(on) => controller.hear_reference(on).map(|()| {
            if on && controller.reference_loads() {
                say!("The file loads. You hear the reference when it is ready.");
            } else if on {
                say!(
                    "You hear the reference. {}",
                    controller.reference_loudness_text()
                );
            } else {
                say!("You hear the mix.");
            }
        }),
        ConsoleCommand::SceneSignature(scene, signature) => {
            controller.set_scene_signature(scene, signature)
        }
        ConsoleCommand::SceneFollow(scene, spec) => {
            let signature = controller.settings().time_signature;
            controller.set_scene_follow(scene, spec.map(|spec| spec.action(signature)))
        }
        ConsoleCommand::SlotFollow(track, scene, spec) => {
            let signature = controller.settings().time_signature;
            change_launch(controller, track, scene, |launch| {
                launch.follow = spec.map(|spec| spec.action(signature));
            })
        }
        ConsoleCommand::SlotGrid(track, scene, grid) => {
            change_launch(controller, track, scene, |launch| {
                launch.quantization = grid
            })
        }
        ConsoleCommand::SlotLegato(track, scene, legato) => {
            change_launch(controller, track, scene, |launch| launch.legato = legato)
        }
        ConsoleCommand::SlotVelocity(track, scene, amount) => {
            change_launch(controller, track, scene, |launch| launch.velocity = amount)
        }
        ConsoleCommand::CopySlot(track, scene) => controller.copy_slot(track, scene),
        ConsoleCommand::PasteSlot(track, scene) => controller.paste_slot(track, scene),
        ConsoleCommand::DuplicateSlot(track, scene) => controller
            .duplicate_slot(track, scene)
            .map(|copy| say!("The copy is in scene {}.", copy + 1)),
        ConsoleCommand::MoveSlot(from, to, copy) => controller.move_slot(from, to, copy),
        ConsoleCommand::LearnScene(choice) => {
            let target = match choice {
                SceneChoice::Index(scene) => controller::LearnTarget::LaunchScene(scene),
                SceneChoice::Selected => controller::LearnTarget::LaunchSelectedScene,
                SceneChoice::Up => controller::LearnTarget::SceneUp,
                SceneChoice::Down => controller::LearnTarget::SceneDown,
            };
            controller.start_learn(target);
            say!(
                "Press a MIDI button for the {}.",
                controller.control_name(target)
            );
            Ok(())
        }
        ConsoleCommand::StopClip(track) => {
            controller.stop_clips(track);
            Ok(())
        }
        ConsoleCommand::BackToArrangement => {
            controller.back_to_arrangement();
            Ok(())
        }
        ConsoleCommand::Quantization(quantization) => {
            controller.set_launch_quantization(quantization);
            Ok(())
        }
        ConsoleCommand::AddScene(name) => {
            let scene = controller.add_scene(&name);
            say!("Scene {} added.", scene + 1);
            Ok(())
        }
        ConsoleCommand::LoadSlot(track, scene, path) => {
            let text = format!("Loading {} ...", path.display());
            controller
                .load_into_slot(path, track, scene, true)
                .map(|()| say!("{text}"))
        }
        ConsoleCommand::SlotMode(track, scene, mode) => {
            controller.set_slot_mode(track, scene, mode)
        }
        ConsoleCommand::SlotLoop(track, scene, looped) => {
            controller.set_slot_looped(track, scene, looped)
        }
        ConsoleCommand::Clips => {
            views::print_clips(controller.project(), controller.settings());
            Ok(())
        }
        ConsoleCommand::AddClip(track, position, path) => {
            let start = position.ticks(controller.settings().time_signature);
            let text = format!("Loading {} ...", path.display());
            controller
                .add_clip_from_file(track, path, start)
                .map(|()| say!("{text}"))
        }
        ConsoleCommand::Move(id, position, track) => {
            let start = position.ticks(controller.settings().time_signature);
            controller.move_clip(id, start, track)
        }
        ConsoleCommand::Trim(id, start, position) => {
            let at = position.ticks(controller.settings().time_signature);
            if start {
                controller.trim_clip_start(id, at)
            } else {
                controller.trim_clip_end(id, at)
            }
        }
        ConsoleCommand::Split(id, position) => {
            let at = position.ticks(controller.settings().time_signature);
            controller
                .split_clip(id, at)
                .map(|right| say!("New clip {right}."))
        }
        ConsoleCommand::Duplicate(id) => controller
            .duplicate_clip(id)
            .map(|copy| say!("New clip {copy}.")),
        ConsoleCommand::Copy(id) => controller.copy_clip(id),
        ConsoleCommand::Paste(track, position) => {
            let at = position.ticks(controller.settings().time_signature);
            controller.paste_clip(track, at).map(|copies| {
                for copy in copies {
                    say!("New clip {copy}.");
                }
            })
        }
        ConsoleCommand::Delete(id) => controller.delete_clip(id),
        ConsoleCommand::ClipLoop(id, bars) => {
            let ticks_per_bar = f64::from(controller.settings().time_signature.ticks_per_bar());
            controller.set_clip_loop(id, bars.map(|bars| bars as f64 * ticks_per_bar))
        }
        ConsoleCommand::Warp(id, bpm) => controller.set_warp(id, bpm),
        ConsoleCommand::Edit(edit) => run_edit(controller, edit),
        ConsoleCommand::Song(song) => run_song(controller, song),
        ConsoleCommand::Notes(clip) => show_notes(controller, clip),
        ConsoleCommand::Transform(clip, tool, numbers) => {
            transform(controller, clip, tool, numbers)
        }
        ConsoleCommand::Generate(clip, generator, from, to, add) => {
            generate(controller, clip, &generator, from, to, add)
        }
        ConsoleCommand::Scale(None) => {
            match controller.project().song().scale {
                Some(scale) => say!("Project scale: {}", scale.name()),
                None => say!("The project has no scale. The tools use C major."),
            }
            Ok(())
        }
        ConsoleCommand::Scale(Some(scale)) => {
            controller.set_project_scale(scale);
            Ok(())
        }
        ConsoleCommand::MidiLoop(clip, start, end) => {
            let signature = controller.settings().time_signature;
            controller.set_midi_clip_loop(clip, start.ticks(signature), end.ticks(signature))
        }
        ConsoleCommand::CropClip(clip) => controller.crop_midi_clip(clip),
        ConsoleCommand::CaptureMidiToSlot(track, scene) => {
            controller.capture_midi_to_slot(track, scene)
        }
        // A second `recslot` on the slot that records or waits ends it, like a second click.
        ConsoleCommand::RecordSlot(track, scene, length) => {
            if controller.project().slot(track, scene).is_none()
                && controller.slot_state(track, scene) != SlotState::Empty
            {
                controller.press_slot(track, scene);
                Ok(())
            } else {
                controller.record_cell(track, scene, length)
            }
        }
        ConsoleCommand::OverdubClip(track, scene) => controller.toggle_clip_overdub(track, scene),
        ConsoleCommand::KeysTrack(track) => controller.set_keys_track(track),
        ConsoleCommand::CancelRecord(track) => {
            controller.cancel_slot_record(track);
            Ok(())
        }
        ConsoleCommand::DuplicateLoop(clip) => controller.duplicate_midi_loop(clip),
        ConsoleCommand::ShiftTime(clip, at, ticks) => {
            let at = at.ticks(controller.settings().time_signature);
            controller.shift_midi_time(clip, at, ticks)
        }
        ConsoleCommand::AddNote {
            clip,
            start,
            length,
            pitch,
            velocity,
        } => {
            let note = sounder_model::Note {
                start: start.ticks(controller.settings().time_signature),
                length,
                pitch,
                velocity,
                chance: sounder_model::FULL_CHANCE,
                ..Default::default()
            };
            edit_notes(controller, clip, "Add note", |notes| {
                notes.push(note);
                Ok(())
            })
        }
        ConsoleCommand::DeleteNote(clip, index) => {
            edit_notes(controller, clip, "Delete note", |notes| {
                if index >= notes.len() {
                    return Err(format!("No note {}.", index + 1));
                }
                notes.remove(index);
                Ok(())
            })
        }
        ConsoleCommand::Quantize(clip, grid, strength, swing, ends) => {
            controller.quantize_clip(clip, grid, strength, swing, ends)
        }
        ConsoleCommand::Legato(clip) => controller.legato_clip(clip),
        ConsoleCommand::Humanize(clip, ticks, velocity) => {
            controller.humanize_clip(clip, ticks, velocity)
        }
        ConsoleCommand::ExportMidi(clip, path) => controller
            .export_midi_clip(clip, &path)
            .map(|path| say!("Saved {}.", path.display())),
        ConsoleCommand::ExportSong(path) => controller
            .export_arrangement_midi(&path)
            .map(|path| say!("Saved {}.", path.display())),
        ConsoleCommand::LoadKit(track, path) => controller.load_kit(track, &path),
        ConsoleCommand::SaveKit(track, path) => controller.save_kit(track, &path),
        ConsoleCommand::NewClip(track, scene, bars) => {
            controller.insert_midi_clip(track, scene, bars)
        }
        ConsoleCommand::Step(clip, pad, index, velocity) => {
            controller.set_step(clip, pad, index, velocity)
        }
        ConsoleCommand::Steps(clip) => views::print_steps(controller, clip),
        ConsoleCommand::NoteRepeat(track, rate) => controller.set_note_repeat(track, rate),
        ConsoleCommand::Automation(owner) => views::print_automation(controller, owner),
        ConsoleCommand::AutoPoint(owner, target, position, value) => {
            let tick = position.ticks(controller.settings().time_signature);
            let info = controller.target_info(owner.channel(), target);
            let value = match info.map(|info| info.scale) {
                Some(controller::ValueScale::Param(info)) => {
                    console::parse_param_value(info, &value)
                        .or_else(|_| console::parse_automation_value(&value))
                }
                _ => console::parse_automation_value(&value),
            };
            value.and_then(|value| {
                controller
                    .add_automation_point(owner, target, tick, value)
                    .map(|_| ())
            })
        }
        ConsoleCommand::AutoDelete(owner, target, index) => {
            controller.remove_automation_point(owner, target, index)
        }
        ConsoleCommand::AutoClear(owner, target) => controller.clear_automation(owner, target),
        ConsoleCommand::AutoRecord(on) => {
            controller.set_automation_write(on);
            Ok(())
        }
        ConsoleCommand::Reenable => {
            controller.reenable_automation();
            Ok(())
        }
        ConsoleCommand::Undo => controller.undo().map(|label| say!("Undo: {label}.")),
        ConsoleCommand::Redo => controller.redo().map(|label| say!("Redo: {label}.")),
        ConsoleCommand::ArrangementRecord(on) => controller.set_arrangement_record(on),
        ConsoleCommand::Gain(target, gain) => {
            controller.set_channel(target, ChannelParam::Volume(gain))
        }
        ConsoleCommand::Pan(target, pan) => controller.set_channel(target, ChannelParam::Pan(pan)),
        ConsoleCommand::Mute(target, mute) => {
            controller.set_channel(target, ChannelParam::Mute(mute))
        }
        ConsoleCommand::Solo(target, solo) => {
            controller.set_channel(target, ChannelParam::Solo(solo))
        }
        ConsoleCommand::AddReturn(name) => {
            let id = controller.add_return(&name);
            let name = controller
                .project()
                .return_track(id)
                .map(|r| r.name.clone())
                .unwrap_or_default();
            say!("Return track {id}: {name}.");
            Ok(())
        }
        ConsoleCommand::RemoveReturn(id) => controller.remove_return(id),
        ConsoleCommand::Send {
            track,
            target,
            level,
            pre_fader,
        } => controller.set_send(track, target, level, pre_fader),
        ConsoleCommand::Fx(target) => views::print_fx(controller.project(), target),
        ConsoleCommand::AddFx(target, kind) => controller
            .insert_device(target, None, &DeviceChoice::Builtin(kind))
            .map(|id| say!("Device {id}: {} on {target}.", controller.device_label(id))),
        ConsoleCommand::RemoveFx(id) => controller.remove_device(id),
        ConsoleCommand::Rack(owner) => views::print_rack(controller.project(), owner),
        ConsoleCommand::AddChain(owner) => controller
            .add_rack_chain(owner)
            .map(|index| say!("Chain {} added.", index + 1)),
        ConsoleCommand::RemoveChain(owner, index) => controller.remove_rack_chain(owner, index),
        ConsoleCommand::ChainFx(owner, chain, kind) => controller
            .insert_chain_device(
                sounder_model::Project::rack_chain(owner, chain),
                None,
                &DeviceChoice::Builtin(kind),
            )
            .map(|id| {
                say!(
                    "Device {id}: {} in chain {}.",
                    controller.device_label(id),
                    chain + 1
                )
            }),
        ConsoleCommand::ChainSet(owner, chain, change) => {
            controller.change_rack_chain(owner, chain, change)
        }
        ConsoleCommand::ChainInstrument(track, chain, kind) => {
            controller.set_chain_instrument(track, chain, kind)
        }
        ConsoleCommand::ChainPlugin(track, chain, plugin) => {
            controller.set_chain_plugin(track, chain, &plugin)
        }
        ConsoleCommand::ChainSample(track, chain, path) => {
            controller.load_chain_sample(track, chain, path)
        }
        ConsoleCommand::Macro(owner, index, device, param) => controller
            .map_macro(
                owner,
                index,
                sounder_model::MacroTarget::Device(device, param),
            )
            .map(|()| {
                say!(
                    "Macro {} controls parameter {} of {device}.",
                    index + 1,
                    param + 1
                )
            }),
        ConsoleCommand::Group(id) => controller
            .group_into_rack(id)
            .map(|rack| say!("Rack {rack} holds {id}.")),
        ConsoleCommand::PadMute(track, pad, on) => controller.set_pad_mute(track, pad, on),
        ConsoleCommand::PadSolo(track, pad, on) => controller.set_pad_solo(track, pad, on),
        ConsoleCommand::PadClear(track) => controller.clear_pad_mutes(track),
        ConsoleCommand::PadFx(track, pad, kind) => controller
            .insert_chain_device(
                sounder_model::ChainRef::Pad(track, pad),
                None,
                &DeviceChoice::Builtin(kind),
            )
            .map(|id| {
                say!(
                    "Device {id}: {} on pad {}.",
                    controller.device_label(id),
                    pad + 1
                )
            }),
        ConsoleCommand::Browse(query) => {
            let catalog = browse_catalog(controller);
            let mut found = 0;
            for (number, entry) in catalog.entries.iter().enumerate() {
                if entry.matches(&query) {
                    found += 1;
                    let group = if entry.group.is_empty() {
                        String::new()
                    } else {
                        format!("{} / ", entry.group)
                    };
                    say!(
                        "{:>4}  {:<13} {group}{}",
                        number + 1,
                        category_name(&catalog, entry.category),
                        entry.name
                    );
                }
            }
            say!("{found} entries.");
            Ok(())
        }
        ConsoleCommand::AddItem(number, track) => {
            browse_item(controller, number).and_then(|item| {
                // The chain of the track: an instrument replaces the old one.
                let place = track.map_or(Place::NewTrack, |id| {
                    Place::Chain(ChannelTarget::Track(id), None)
                });
                controller
                    .use_item(&item, place)
                    .map(|()| say!("Done: {}.", item.key()))
            })
        }
        ConsoleCommand::PreviewItem(number) => {
            browse_item(controller, number).and_then(|item| controller.preview(&item))
        }
        ConsoleCommand::StopPreview => {
            controller.stop_preview();
            Ok(())
        }
        ConsoleCommand::Candidates => {
            let keys = controller.candidates().keys();
            for (number, key) in keys.iter().enumerate() {
                say!("{:>4}  {}  ({key})", number + 1, browser::key_name(key));
            }
            say!("{} of {MAX_CANDIDATES} candidates.", keys.len());
            Ok(())
        }
        ConsoleCommand::AddCandidate(entry) => candidate_key(controller, &entry).and_then(|key| {
            controller.candidates_mut().add(vec![key.clone()])?;
            say!("{} is a candidate.", browser::key_name(&key));
            Ok(())
        }),
        ConsoleCommand::RemoveCandidate(number) => {
            let keys = controller.candidates().keys();
            let key = keys.get(number - 1).cloned();
            key.ok_or_else(|| format!("There are {} candidates. `cand` shows them.", keys.len()))
                .and_then(|key| {
                    controller.candidates_mut().remove(&key)?;
                    say!("{} is not a candidate any more.", browser::key_name(&key));
                    Ok(())
                })
        }
        ConsoleCommand::ClearCandidates => controller
            .candidates_mut()
            .clear()
            .map(|old| say!("{} candidates removed.", old.len())),
        ConsoleCommand::PreviewLoudness(equal) => {
            controller.set_preview_loudness(equal);
            if equal {
                say!("All previews play at one loudness.");
            } else {
                say!("Each preview plays with its own level.");
            }
            Ok(())
        }
        ConsoleCommand::Plugins => {
            views::print_plugins(controller.plugin_catalog());
            Ok(())
        }
        ConsoleCommand::PluginFolders => {
            views::print_plugin_folders(controller);
            Ok(())
        }
        ConsoleCommand::Rescan => {
            controller.scan_plugins_now(true);
            views::print_plugins(controller.plugin_catalog());
            Ok(())
        }
        ConsoleCommand::AddPlugin(target, plugin) => {
            plugin_id(controller, &plugin).and_then(|id| {
                controller
                    .insert_device(target, None, &DeviceChoice::Plugin(id.clone()))
                    .map(|device| say!("Device {device}: {id} on {target}."))
            })
        }
        ConsoleCommand::PluginTrack(plugin, after) => {
            plugin_id(controller, &plugin).and_then(|id| {
                controller
                    .add_track(
                        NewTrack::Midi(Some(InstrumentChoice::Plugin(id.clone()))),
                        after,
                    )
                    .map(|track| say!("Track {track}: {id}. The keys play it."))
            })
        }
        ConsoleCommand::DeviceWindow(id) => {
            open_window(controller, sounder_plugin::Owner::Device(id))
        }
        ConsoleCommand::Isolate(owner, on) => controller.set_plugin_isolated(owner, on).map(|()| {
            let place = if on {
                "its own process"
            } else {
                "the Sounder process"
            };
            say!("The plugin runs in {place}.");
        }),
        ConsoleCommand::RestartPlugin(owner) => controller
            .restart_plugin(owner)
            .map(|()| say!("The plugin starts again.")),
        ConsoleCommand::Dropouts(owner) => match controller.plugin_dropouts(owner) {
            Some(count) => {
                say!("The plugin process had {count} dropouts.");
                Ok(())
            }
            None => Err("The plugin does not run in its own process.".into()),
        },
        ConsoleCommand::RestartPluginDefaults(owner) => controller
            .restart_plugin_defaults(owner)
            .map(|()| say!("The plugin starts again with the default values.")),
        ConsoleCommand::Presets(owner) => {
            let list = controller.presets(owner);
            if list.is_empty() {
                say!("The device has no presets.");
            }
            for (number, entry) in list.iter().enumerate() {
                let kind = if entry.factory { "factory" } else { "user" };
                say!("{:>3}  {} ({kind})", number + 1, entry.name);
            }
            Ok(())
        }
        ConsoleCommand::Preset(owner, number) => {
            let list = controller.presets(owner);
            match list.get(number - 1) {
                Some(entry) => controller
                    .load_preset(owner, &entry.path)
                    .map(|()| say!("Loaded the preset {}.", entry.name)),
                None => Err(format!("The device has {} presets.", list.len())),
            }
        }
        ConsoleCommand::SavePreset(owner, name) => controller
            .save_preset(owner, &name, Vec::new())
            .map(|path| say!("Saved {}.", path.display())),
        ConsoleCommand::ImportSysex(owner, path) => {
            controller.import_sysex(owner, &path).map(|count| {
                say!("Imported {count} voices as presets. The first voice is loaded.");
            })
        }
        ConsoleCommand::ExportSysex(owner, path) => controller
            .export_sysex(owner, &path)
            .map(|()| say!("Saved {}.", path.display())),
        ConsoleCommand::VstPreset(owner, true, path) => controller
            .import_vstpreset(owner, &path)
            .map(|()| say!("Loaded {}.", path.display())),
        ConsoleCommand::VstPreset(owner, false, path) => controller
            .export_vstpreset(owner, &path)
            .map(|()| say!("Saved {}.", path.display())),
        ConsoleCommand::InstrumentWindow(track) => {
            open_window(controller, sounder_plugin::Owner::Instrument(track))
        }
        ConsoleCommand::MoveFx(id, position) => controller.move_device(id, position),
        ConsoleCommand::MoveFxTo(id, target) => controller
            .move_device_to(id, target, None, false)
            .map(|new| say!("Device {new} on {target}.")),
        ConsoleCommand::DupFx(id) => controller
            .duplicate_device(id)
            .map(|new| say!("Device {new}: a copy of {id}.")),
        ConsoleCommand::CopyFx(id) => controller.copy_device(id).map(|()| say!("Copied {id}.")),
        ConsoleCommand::PasteFx(target) => controller
            .paste_device(target, None)
            .map(|new| say!("Device {new} on {target}.")),
        ConsoleCommand::Favorite(id, index) => controller
            .toggle_favorite(sounder_plugin::Owner::Device(id), index)
            .map(|on| {
                let state = if on { "a favorite" } else { "not a favorite" };
                say!("Parameter {} of {id} is {state} now.", index + 1);
            }),
        ConsoleCommand::Bypass(id, bypass) => controller.set_device_bypass(id, bypass),
        ConsoleCommand::FxParam(id, index, value) => controller
            .project()
            .device(id)
            .ok_or_else(|| format!("Device {id} is gone. Select another device."))
            .and_then(|device| param_of(sounder_engine::model_params(device), index))
            .and_then(|info| {
                let value = console::parse_param_value(info, &value)?;
                let value = controller.set_device_param(id, index, value)?;
                say!("{}: {}", info.name, info.format(value));
                Ok(())
            }),
        ConsoleCommand::LearnFx(id, index) => match controller.project().device(id) {
            Some(device) if index < sounder_engine::model_params(device).len() => {
                controller.start_learn(controller::LearnTarget::Device(id, index));
                say!("Move a MIDI controller. `learn off` stops the wait.");
                Ok(())
            }
            Some(_) => Err(format!("Device {id} has no parameter {}.", index + 1)),
            None => Err(format!("Device {id} is gone. Select another device.")),
        },
        ConsoleCommand::Mixer => {
            views::print_mixer(controller.project());
            Ok(())
        }
        ConsoleCommand::Meters => {
            controller.tick();
            views::print_meters(controller.project(), controller.meters());
            controller.clear_meter_hold();
            Ok(())
        }
        ConsoleCommand::MidiTrack(kind, after) => controller
            .add_track(NewTrack::Midi(kind.map(InstrumentChoice::Builtin)), after)
            .map(|id| {
                let (label, hint) = match kind {
                    Some(InstrumentKind::Sampler) => {
                        ("sampler", " Type `sample <TRACK> <PATH>` to load a sample.")
                    }
                    Some(kind) => (kind.label(), ""),
                    None => ("no instrument", ""),
                };
                say!("Track {id}: {label}. The keys play it.{hint}");
            }),
        ConsoleCommand::MidiDevices => views::print_midi_ports(controller),
        ConsoleCommand::MidiIn(port, open) => open_port(controller, port, open, true),
        ConsoleCommand::MidiOut(port, open) => open_port(controller, port, open, false),
        ConsoleCommand::Arm(track, armed) => controller.set_armed(track, armed),
        ConsoleCommand::Monitor(track, monitor) => controller.set_monitor(track, monitor),
        ConsoleCommand::InputRoute(track, port, channel, mpe) => {
            input_route(controller, track, port, channel, mpe)
        }
        ConsoleCommand::OutputRoute(track, port, channel, mpe) => {
            output_route(controller, track, port, channel, mpe)
        }
        ConsoleCommand::SendOut(track, enabled) => {
            controller.set_midi_output(track, enabled.then(MidiOutputRoute::default))
        }
        ConsoleCommand::Clock(index, on) => {
            port_name(index, false).map(|name| controller.set_clock_output(&name, on))
        }
        ConsoleCommand::Follow(index) => index
            .map(|i| port_name(i, true))
            .transpose()
            .map(|name| controller.set_clock_follow(name)),
        ConsoleCommand::Control(kind, value) => {
            controller.send_control(kind, value);
            Ok(())
        }
        ConsoleCommand::Overdub(on) => {
            controller.set_overdub(on);
            Ok(())
        }
        ConsoleCommand::Note(pitch, velocity) => {
            controller.play_note(pitch, velocity);
            Ok(())
        }
        ConsoleCommand::NoteOff(pitch) => {
            controller.release_note(pitch);
            Ok(())
        }
        ConsoleCommand::Record(track, scene, length) => {
            controller.record_cell(track, scene, length).map(|()| {
                let end = if length == RecordLength::Open {
                    ""
                } else {
                    "It ends by itself. "
                };
                say!(
                    "The recording waits for its start. {end}`launch {track} {}` ends it.",
                    scene + 1
                )
            })
        }
        ConsoleCommand::RecordQuantization(quantization) => {
            controller.set_record_quantization(quantization);
            Ok(())
        }
        ConsoleCommand::Params(track) => views::print_params(controller.project(), track),
        ConsoleCommand::Mod(track, command) => run_mod(controller, track, command),
        ConsoleCommand::Wavetable(track, command) => run_wavetable(controller, track, command),
        ConsoleCommand::Route(track, command) => run_route(controller, track, command),
        ConsoleCommand::SynthFx(track, command) => run_synth_fx(controller, track, command),
        ConsoleCommand::Patch(owner, command) => run_patch(controller, owner, command),
        ConsoleCommand::Param(track, index, value) => controller
            .project()
            .track(track)
            .and_then(|t| t.instrument.as_ref())
            .ok_or_else(|| format!("Track {track} has no instrument."))
            .and_then(|i| param_of(sounder_engine::instrument_model_params(i), index))
            .and_then(|info| {
                let value = console::parse_param_value(info, &value)?;
                let value = controller.set_instrument_param(track, index, value)?;
                say!("{}: {}", info.name, info.format(value));
                Ok(())
            }),
        ConsoleCommand::Sample(track, index, path) => {
            let text = format!("Loading {} ...", path.display());
            controller
                .load_sample(track, index, path)
                .map(|()| say!("{text}"))
        }
        ConsoleCommand::ToTimeline(track, scene, bar, times) => {
            controller.put_on_timeline(track, scene, bar, times)
        }
        ConsoleCommand::Learn(track, index) => {
            let target = controller::LearnTarget::Instrument(track, index);
            controller.start_learn(target);
            say!(
                "Move a MIDI controller for the {}.",
                controller.control_name(target)
            );
            Ok(())
        }
        ConsoleCommand::LearnOff => {
            controller.cancel_learn();
            Ok(())
        }
        ConsoleCommand::Learned => {
            if controller.learned().is_empty() {
                say!("No MIDI learn connections.");
            }
            for ((channel, cc), target) in controller.learned() {
                let name = controller.control_name(*target);
                say!("CC {cc} (channel {}) controls the {name}.", channel + 1);
            }
            Ok(())
        }
        ConsoleCommand::MapKey(key, target) => {
            controller.start_key_learn(target);
            controller.press_key(&key);
            Ok(())
        }
        ConsoleCommand::UnmapKey(key) => {
            let targets: Vec<_> = controller
                .key_mappings()
                .iter()
                .filter(|(k, _)| *k == key)
                .map(|(_, t)| *t)
                .collect();
            for target in &targets {
                controller.forget_key(*target);
            }
            if targets.is_empty() {
                Err(format!("The key {key} has no mapping."))
            } else {
                Ok(())
            }
        }
        ConsoleCommand::Keys => {
            if controller.key_mappings().is_empty() {
                say!("No key mappings.");
            }
            for (key, target) in controller.key_mappings() {
                say!(
                    "Key {key} controls the {}.",
                    controller.control_name(*target)
                );
            }
            Ok(())
        }
        ConsoleCommand::PressKey(key) => {
            if !controller.press_key(&key) {
                say!("The key {key} has no mapping.");
            }
            Ok(())
        }
        ConsoleCommand::Tap => {
            match controller.tap_tempo(std::time::Instant::now()) {
                Some(bpm) => say!("Tempo {bpm:.2} BPM."),
                None => say!("Tap again in the beat."),
            }
            Ok(())
        }
        ConsoleCommand::History(None) => {
            let (undo, redo) = controller.history_labels();
            if undo.is_empty() && redo.is_empty() {
                say!("The undo history is empty.");
            }
            // The number is the argument of `history` that goes to the state
            // before an undo step, or after a redo step.
            for (index, label) in undo.iter().enumerate() {
                say!("{:>4}  {label}", index as i64 - undo.len() as i64);
            }
            say!("   ▶  (now)");
            for (index, label) in redo.iter().enumerate() {
                say!("{:>+4}  {label} (redo)", index + 1);
            }
            Ok(())
        }
        ConsoleCommand::History(Some(steps)) => {
            let done = controller.step_history(steps);
            say!("{done} step(s).");
            Ok(())
        }
        ConsoleCommand::Templates => {
            let templates = crate::project_io::templates();
            if templates.is_empty() {
                say!("No templates. Use `savetemplate <NAME>`.");
            }
            for (index, path) in templates.iter().enumerate() {
                say!("{:>3}  {}", index + 1, path.display());
            }
            Ok(())
        }
        ConsoleCommand::SaveTrackPreset(track, name) => {
            controller.save_track_preset(track, &name).map(|_| ())
        }
        ConsoleCommand::SaveTemplate(name) => controller.save_template(&name).map(|_| ()),
        ConsoleCommand::Template(index) => match crate::project_io::templates().get(index) {
            Some(path) => controller.new_from_template(path),
            None => Err("No such template. Type `templates` to see them.".into()),
        },
        ConsoleCommand::Frequency(hz) => {
            controller.set_tone_frequency(hz);
            Ok(())
        }
        ConsoleCommand::Volume(gain) => {
            controller.set_tone_volume(gain);
            Ok(())
        }
        ConsoleCommand::Peak => {
            controller.tick();
            let (peak, limiter) = controller.take_peak();
            say!(
                "Peak: {:.1} dBFS, limiter: {:.1} dB",
                gain_to_db(peak),
                gain_to_db(limiter)
            );
            Ok(())
        }
        ConsoleCommand::Info => {
            print_info(controller);
            Ok(())
        }
        ConsoleCommand::Cpu => {
            print_cpu(controller);
            Ok(())
        }
        ConsoleCommand::Devices => {
            if let Err(error) = print_devices() {
                say!("Cannot read the devices: {error}");
            }
            Ok(())
        }
        ConsoleCommand::Help => {
            say!("{}", console::HELP);
            Ok(())
        }
        ConsoleCommand::ProjectInfo => {
            let file = controller
                .project_path()
                .map_or_else(|| "no file".to_owned(), |p| p.display().to_string());
            let state = if controller.is_dirty() {
                "unsaved changes"
            } else {
                "saved"
            };
            say!("Project: {} ({file}), {state}.", controller.project_name());
            Ok(())
        }
        ConsoleCommand::AddTextNote(text) => {
            // The start of the song is no place that a person chose.
            let position = controller.settings().position;
            let song = controller.source() == sounder_engine::Source::Arrangement;
            let stopped = (song && position > 0.0).then_some(position);
            let place = controller.note_place(stopped, None);
            let id = controller.add_note(&text, place)?;
            say!("Note {id} added.");
            Ok(())
        }
        ConsoleCommand::TextNotes => {
            views::print_text_notes(controller);
            Ok(())
        }
        ConsoleCommand::TextNoteDone(id) => {
            controller.set_note_done(id, true)?;
            say!("Note {id} is done.");
            Ok(())
        }
        ConsoleCommand::RemoveTextNote(id) => {
            controller.remove_note(id)?;
            say!("Note {id} removed.");
            Ok(())
        }
        ConsoleCommand::Save(path) => controller.save_project(path).map(|_| ()),
        ConsoleCommand::Open(path) => controller.open_project(&path),
        ConsoleCommand::New => {
            controller.new_default_project();
            say!("New project.");
            Ok(())
        }
        ConsoleCommand::Collect(path) => controller.collect_and_save(path).map(|_| ()),
        ConsoleCommand::Export(request) => controller.start_export(request),
        ConsoleCommand::Missing => {
            let missing = controller.missing_files();
            if missing.is_empty() {
                say!("No missing files.");
            }
            for (index, file) in missing.iter().enumerate() {
                say!("{:>3}  {}", index + 1, file.display());
            }
            Ok(())
        }
        ConsoleCommand::Relink(number, path) => {
            match controller.missing_files().get(number - 1).cloned() {
                Some(old) => controller.relink(&old, path),
                None => Err(format!(
                    "No missing file {number}. Type `missing` to see them."
                )),
            }
        }
        ConsoleCommand::Skip => {
            controller.skip_missing();
            Ok(())
        }
        ConsoleCommand::Recover => controller.recover(),
        ConsoleCommand::Discard => {
            controller.discard_recovery();
            Ok(())
        }
        ConsoleCommand::Quit => Ok(()),
    }
}

fn print_info(controller: &Controller) {
    let Some(device) = controller.device_info() else {
        say!("The audio output does not run.");
        return;
    };
    let block = device
        .block_size
        .map_or_else(|| "set by the driver".to_owned(), |f| format!("{f} frames"));
    let tone = controller.settings().tone;
    say!("Device:      {} ({})", device.name, device.id);
    say!("Sample rate: {} Hz", device.sample_rate);
    say!("Channels:    {}", device.channels);
    say!("Format:      {}", device.format);
    say!("Block size:  {block}");
    say!("Underruns:   {}", controller.xruns());
    say!(
        "Threads:     {} worker(s) + audio thread",
        controller.threads()
    );
    let (wanted, audio, workers) = controller.realtime();
    let audio = match audio {
        _ if sounder_io::realtime::demoted() => "taken back (ran too long without a pause)",
        Some(true) => "yes",
        Some(false) => "refused",
        None => "not asked",
    };
    say!(
        "Real-time:   {} (audio thread: {audio}, workers: {workers} of {})",
        if wanted { "on" } else { "off" },
        controller.threads()
    );
    say!(
        "Tone:        {} Hz, {:.1} dB",
        tone.frequency,
        gain_to_db(tone.volume)
    );
}

/// Show the CPU load of the engine (mean and peak over the last half second) and of each track.
fn print_cpu(controller: &Controller) {
    let load = controller.cpu_load();
    say!(
        "Engine: {} (peak {}), {} worker thread(s)",
        percent(load.average),
        percent(load.peak),
        controller.threads()
    );
    let project = controller.project();
    for track in project.tracks() {
        let id = track.id.to_string();
        let track_load = percent(load.track(track.id));
        say!("{id:>4}  {track_load:>7}  {}", track.name);
        if let (Some(instrument), Some(status)) =
            (&track.instrument, controller.instrument_status(track.id))
        {
            say!(
                "      {:>7}  {} (peak {}, {})",
                percent(status.load),
                instrument.name(),
                peak_text(status.peak),
                views::voices_text(status.voices)
            );
        }
        print_device_loads(controller, ChannelTarget::Track(track.id));
    }
    for ret in project.returns() {
        say!("{:>4}  {:>7}  {}", ret.id.to_string(), "", ret.name);
        print_device_loads(controller, ChannelTarget::Return(ret.id));
    }
    say!("{:>4}  {:>7}  Master", "", "");
    print_device_loads(controller, ChannelTarget::Master);
}

/// Show the CPU load, the output peak and the gain reduction of each device of a channel.
fn print_device_loads(controller: &Controller, target: ChannelTarget) {
    for device in controller.project().devices(target).unwrap_or_default() {
        let Some(status) = controller.device_status(device.id) else {
            continue;
        };
        let reduction = if status.reduction < 0.0 {
            format!(", reduction {:.1} dB", status.reduction)
        } else {
            String::new()
        };
        say!(
            "      {:>7}  {} {} (peak {}{reduction})",
            percent(status.load),
            device.id,
            device.name(),
            peak_text(status.peak)
        );
    }
}

/// Give a peak (a linear gain) as dB text, or "silence".
fn peak_text(peak: f32) -> String {
    if peak > 0.0 {
        format!("{:.1} dB", gain_to_db(peak))
    } else {
        "silence".to_owned()
    }
}

/// Show the output devices. `*` marks the default device.
pub fn print_devices() -> anyhow::Result<()> {
    let devices = controller::output_devices()?;
    if devices.is_empty() {
        say!("No output devices.");
    }
    for device in devices {
        let mark = if device.is_default { "*" } else { " " };
        say!("{mark} {}  {}", device.id, device.name);
    }
    Ok(())
}

/// Read console lines in a separate thread, because a read blocks.
///
/// The channel closes when the console input ends.
fn spawn_console_reader() -> Receiver<String> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    rx
}

/// Set the MIDI input route of a track.
fn input_route(
    controller: &mut Controller,
    track: TrackId,
    port: PortChoice,
    channel: Option<u8>,
    mpe: bool,
) -> Result<(), String> {
    let port = match port {
        PortChoice::All => None,
        PortChoice::Keyboard => Some(controller::KEYBOARD_PORT_NAME.to_owned()),
        PortChoice::Port(index) => Some(port_name(index, true)?),
    };
    controller.set_midi_input(
        track,
        MidiInputRoute {
            port,
            channel,
            mpe,
            track: None,
        },
    )
}

/// Set the MIDI output route of a track. `None` stops the MIDI output.
fn output_route(
    controller: &mut Controller,
    track: TrackId,
    port: Option<PortChoice>,
    channel: u8,
    mpe: bool,
) -> Result<(), String> {
    let route = match port {
        None => None,
        Some(PortChoice::Port(index)) => Some(MidiOutputRoute {
            port: Some(port_name(index, false)?),
            channel,
            mpe,
        }),
        Some(_) => Some(MidiOutputRoute {
            port: None,
            channel,
            mpe,
        }),
    };
    controller.set_midi_output(track, route)
}

/// Give the name of port number `index` (from 0) of the system input or output list.
fn port_name(index: usize, input: bool) -> Result<String, String> {
    let ports = if input {
        controller::midi_inputs()?
    } else {
        controller::midi_outputs()?
    };
    ports
        .get(index)
        .map(|p| p.name.clone())
        .ok_or_else(|| format!("No port {}. Type `mididevices`.", index + 1))
}

/// Open or close MIDI port number `port` (from 0) of the input or output
/// list. `None` closes all ports of the list.
fn open_port(
    controller: &mut Controller,
    port: Option<usize>,
    open: bool,
    input: bool,
) -> Result<(), String> {
    let Some(index) = port else {
        let open = if input {
            controller.midi_input_ports()
        } else {
            controller.midi_output_ports()
        };
        for port in open {
            if input {
                controller.close_midi_input(&port.id);
            } else {
                controller.close_midi_output(&port.id);
            }
        }
        return Ok(());
    };
    let ports = if input {
        controller::midi_inputs()?
    } else {
        controller::midi_outputs()?
    };
    let port = ports
        .get(index)
        .ok_or_else(|| format!("No port {}. Type `mididevices`.", index + 1))?;
    match (input, open) {
        (true, true) => controller.open_midi_input(&port.id)?,
        (true, false) => controller.close_midi_input(&port.id),
        (false, true) => controller.open_midi_output(&port.id)?,
        (false, false) => controller.close_midi_output(&port.id),
    }
    say!(
        "MIDI {} {}: {}.",
        if input { "input" } else { "output" },
        if open { "open" } else { "closed" },
        port.name
    );
    Ok(())
}

/// Show the notes of a MIDI clip.
fn show_notes(controller: &Controller, clip: controller::ClipRef) -> Result<(), String> {
    let (_, midi) = controller
        .midi_clip(clip)
        .ok_or("The clip is not a MIDI clip.")?;
    views::print_notes(&midi, controller.settings().time_signature);
    Ok(())
}

/// Fill a MIDI clip from `from` to `to` (default: the whole clip) with generated notes.
fn generate(
    controller: &mut Controller,
    clip: controller::ClipRef,
    generator: &controller::Generator,
    from: Option<crate::console::BarPosition>,
    to: Option<crate::console::BarPosition>,
    add: bool,
) -> Result<(), String> {
    let signature = controller.settings().time_signature;
    let (_, midi) = controller
        .midi_clip(clip)
        .ok_or("The clip is not a MIDI clip.")?;
    let start = from.map_or(0.0, |p| p.ticks(signature));
    let end = to.map_or(midi.length(), |p| p.ticks(signature));
    let notes = controller.generate_notes(clip, generator, start, end, !add)?;
    say!("{} new notes.", notes.len());
    Ok(())
}

/// Change notes of a MIDI clip with a tool: all notes, or the notes with
/// the indices `numbers` (from 0).
fn transform(
    controller: &mut Controller,
    clip: controller::ClipRef,
    tool: controller::NoteTool,
    numbers: Option<Vec<usize>>,
) -> Result<(), String> {
    let (_, midi) = controller
        .midi_clip(clip)
        .ok_or("The clip is not a MIDI clip.")?;
    let group = numbers
        .map(|numbers| {
            numbers
                .into_iter()
                .map(|i| {
                    midi.notes()
                        .get(i)
                        .copied()
                        .ok_or_else(|| format!("No note {}.", i + 1))
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?;
    // Each call gives other random amounts.
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |time| time.as_nanos() as u64);
    let changed = controller.apply_note_tool(clip, group.as_deref(), tool, seed)?;
    say!("{}: {} notes.", tool.label(), changed.len());
    Ok(())
}

/// Change the note list of a MIDI clip with `edit` and store it as one undo step.
fn edit_notes(
    controller: &mut Controller,
    clip: controller::ClipRef,
    label: &str,
    edit: impl FnOnce(&mut Vec<sounder_model::Note>) -> Result<(), String>,
) -> Result<(), String> {
    let (_, midi) = controller
        .midi_clip(clip)
        .ok_or("The clip is not a MIDI clip.")?;
    let mut notes = midi.notes().to_vec();
    edit(&mut notes)?;
    controller.set_notes(clip, notes, label)
}

/// Give the plugin ID for a plugin number of the `plugins` list or a plugin ID.
/// Make the browser catalog with the user folders of the settings file.
fn browse_catalog(controller: &Controller) -> browser::Catalog {
    let folders = crate::settings::settings_path()
        .and_then(|path| crate::settings::Settings::load(&path).ok())
        .map(|settings| settings.user_folders)
        .unwrap_or_default();
    browser::scan(&browser::ScanInput::new(controller, folders))
}

/// Give browser entry `number` (from 1) of the catalog.
fn browse_item(controller: &Controller, number: usize) -> Result<browser::BrowserItem, String> {
    let catalog = browse_catalog(controller);
    catalog
        .entries
        .get(number - 1)
        .map(|entry| entry.item.clone())
        .ok_or_else(|| format!("The browser has {} entries.", catalog.entries.len()))
}

/// Tell the state of "Dim".
fn say_dim(controller: &Controller) {
    if controller.dim() {
        let level = -controller.monitor_choices().dim_db;
        say!("The output is {level:.0} dB quieter. The meters and the export do not change.");
    } else {
        say!("The output has its full level.");
    }
}

/// Give the key of a browser entry from its number (from 1) or its key.
fn candidate_key(controller: &Controller, entry: &str) -> Result<String, String> {
    if let Ok(number @ 1..) = entry.parse() {
        return browse_item(controller, number).map(|item| item.key());
    }
    let catalog = browse_catalog(controller);
    let found = catalog.find(entry).map(|e| e.item.key());
    found.ok_or_else(|| format!("The browser has no entry with the key `{entry}`."))
}

/// The name of a browser category for the console: the folder name for a user folder.
fn category_name(catalog: &browser::Catalog, category: browser::Category) -> String {
    match category {
        browser::Category::Folder(index) => catalog.folders[index]
            .file_name()
            .map_or_else(|| "Folder".to_owned(), |n| n.to_string_lossy().into_owned()),
        other => other.title().to_owned(),
    }
}

fn plugin_id(controller: &Controller, text: &str) -> Result<String, String> {
    let catalog = controller.plugin_catalog();
    if let Ok(number) = text.parse::<usize>() {
        return number
            .checked_sub(1)
            .and_then(|index| catalog.plugins().get(index))
            .map(|p| p.id.clone())
            .ok_or_else(|| format!("No plugin {number}. Type `plugins` to see the list."));
    }
    catalog
        .find(text)
        .map(|p| p.id.clone())
        .ok_or_else(|| format!("No plugin `{text}`. Type `plugins` to see the list."))
}

/// Change the launch settings of a slot clip.
fn change_launch(
    controller: &mut Controller,
    track: sounder_engine::TrackId,
    scene: usize,
    change: impl FnOnce(&mut sounder_model::ClipLaunch),
) -> Result<(), String> {
    let mut launch = controller
        .project()
        .slot(track, scene)
        .map(|slot| slot.launch)
        .ok_or_else(|| format!("The slot of track {track} in scene {} is empty.", scene + 1))?;
    change(&mut launch);
    controller.set_slot_launch(track, scene, launch)
}

/// Print the routing of each track: group, output, input, delay, crossfader
/// side and the side-chains of its devices.
fn print_routing(controller: &Controller) {
    let project = controller.project();
    for track in project.tracks() {
        let routing = &track.routing;
        let output = routing
            .output
            .and_then(|id| project.track(id))
            .map_or_else(|| "master".to_owned(), |t| format!("{} {}", t.id, t.name));
        let mut line = format!(
            "{}{} {}{} -> {output}",
            "  ".repeat(project.group_depth(track.id)),
            track.id,
            track.name,
            if routing.group { " [group]" } else { "" },
        );
        if let Some(input) = routing.audio_input {
            line.push_str(&format!(", input {} ({})", input.track, input.tap.label()));
        }
        if routing.delay_ms != 0.0 {
            line.push_str(&format!(", delay {:+.1} ms", routing.delay_ms));
        }
        if routing.crossfade != sounder_model::Crossfade::None {
            line.push_str(&format!(", crossfader {}", routing.crossfade.label()));
        }
        for device in track.devices.iter().filter(|d| d.sidechain.is_some()) {
            if let Some(side) = device.sidechain {
                line.push_str(&format!(
                    ", {} {} side-chain from {} ({})",
                    device.id,
                    device.name(),
                    side.track,
                    side.tap.label()
                ));
            }
        }
        say!("{line}");
    }
    say!("Crossfader: {:+.2}", controller.crossfader());
}

/// Run an audio edit, a take command or a recording setting.
/// Run a song edit of the console.
fn run_song(controller: &mut Controller, command: SongCommand) -> Result<(), String> {
    let timeline = controller.tempo_timeline(48_000.0);
    let ticks = |position: console::BarPosition| {
        let state = timeline.state_at(timeline.bar_tick(position.bar));
        timeline.bar_tick(position.bar)
            + f64::from(position.beat.saturating_sub(1))
                * f64::from(state.signature.ticks_per_beat())
            + f64::from(position.tick)
    };
    match command {
        SongCommand::Locators => {
            let song = controller.project().song();
            if song.locators.is_empty() {
                say!("No locators. Type `loc <POSITION> [NAME]` to add one.");
            }
            for (n, locator) in song.locators.iter().enumerate() {
                say!(
                    "  {}: {} at {}",
                    n + 1,
                    locator.name,
                    timeline.position(locator.tick)
                );
            }
            Ok(())
        }
        SongCommand::AddLocator(position, name) => {
            let index = controller.add_locator(ticks(position), &name);
            say!("Locator {} added.", index + 1);
            Ok(())
        }
        SongCommand::RemoveLocator(index) => controller.remove_locator(index),
        SongCommand::RenameLocator(index, name) => controller.rename_locator(index, &name),
        SongCommand::GoTo(choice) => match choice {
            console::LocatorChoice::Index(index) => controller.locate_locator(index),
            console::LocatorChoice::Next => controller.jump_to_locator(true).map(|_| ()),
            console::LocatorChoice::Previous => controller.jump_to_locator(false).map(|_| ()),
        },
        SongCommand::AddTempo(position, bpm, ramp) => controller
            .add_tempo_point(ticks(position), bpm, ramp)
            .map(|_| ()),
        SongCommand::RemoveTempo(index) => controller.remove_tempo_point(index),
        SongCommand::AddSignature(position, signature) => controller
            .add_signature_change(ticks(position), signature)
            .map(|_| ()),
        SongCommand::RemoveSignature(index) => controller.remove_signature_change(index),
        SongCommand::TempoMap => {
            let song = controller.project().song();
            let settings = controller.settings();
            say!(
                "Start: {:.2} BPM, {}",
                settings.tempo,
                settings.time_signature
            );
            for (n, point) in song.tempo.iter().enumerate() {
                let ramp = if point.ramp { " (ramp to next)" } else { "" };
                say!(
                    "  tempo {}: {:.2} BPM at {}{ramp}",
                    n + 1,
                    point.tempo,
                    timeline.position(point.tick)
                );
            }
            for (n, change) in song.signatures.iter().enumerate() {
                say!(
                    "  signature {}: {}/{} at {}",
                    n + 1,
                    change.numerator,
                    change.denominator,
                    timeline.position(change.tick)
                );
            }
            say!(
                "Tempo at the play position: {:.2} BPM",
                controller.tempo_at_position()
            );
            Ok(())
        }
        SongCommand::CaptureMidi => {
            let count = controller.capture_midi()?.len();
            say!("Captured {count} clip(s).");
            Ok(())
        }
        SongCommand::Grooves => {
            let song = controller.project().song();
            say!("Groove pool:");
            if song.grooves.is_empty() {
                say!("  (empty)");
            }
            for (n, groove) in song.grooves.iter().enumerate() {
                say!(
                    "  {}: {} ({} steps)",
                    n + 1,
                    groove.name,
                    groove.timing.len()
                );
            }
            say!("Factory grooves (`groove add <N>`):");
            for (n, groove) in sounder_model::Groove::factory().iter().enumerate() {
                say!("  {}: {}", n + 1, groove.name);
            }
            Ok(())
        }
        SongCommand::AddGroove(index) => controller.add_factory_groove(index).map(|_| ()),
        SongCommand::RemoveGroove(index) => controller.remove_groove(index),
        SongCommand::ExtractGroove(clip, grid, steps) => {
            let index = controller.extract_groove(
                crate::controller::ClipRef::Timeline(clip),
                grid,
                steps,
            )?;
            say!("Groove {} added to the pool.", index + 1);
            Ok(())
        }
        SongCommand::CommitGroove(index, clip, amounts) => {
            controller.commit_groove(index, crate::controller::ClipRef::Timeline(clip), amounts)
        }
        SongCommand::LiveGroove(index, clip, amounts) => {
            controller.set_live_groove(crate::controller::ClipRef::Timeline(clip), index, amounts)
        }
        SongCommand::Curve(owner, target, point, curve) => {
            controller.set_automation_curve(owner, target, point, curve)
        }
        SongCommand::DuplicateClips(clips) => {
            let copies = controller.duplicate_clips(&clips);
            let names: Vec<String> = copies.iter().map(ToString::to_string).collect();
            say!("Copies: {}", names.join(" "));
            Ok(())
        }
        SongCommand::DeleteClips(clips) => {
            controller.delete_clips(&clips);
            Ok(())
        }
        SongCommand::MoveClips(ticks, rows, clips) => controller.move_clips(&clips, ticks, rows),
    }
}

fn run_edit(controller: &mut Controller, edit: EditCommand) -> Result<(), String> {
    let signature = controller.settings().time_signature;
    let quarter = f64::from(sounder_core::time::TICKS_PER_QUARTER);
    match edit {
        EditCommand::WarpMode(id, mode) => controller.set_warp_mode(id, mode),
        EditCommand::Markers(id) => {
            let (_, clip) = controller
                .project()
                .clip(id)
                .ok_or_else(|| format!("Clip {id} is gone. Select another clip."))?;
            let sounder_model::TimelineContent::Audio(audio) = &clip.content else {
                return Err("Warp markers are for audio clips only.".into());
            };
            let rate = f64::from(audio.clip.sample_rate);
            match (audio.warp, audio.markers.is_empty()) {
                (None, _) => say!("Warp is off. Mode {}.", audio.warp_mode.name()),
                (Some(bpm), true) => {
                    say!("Warp {bpm} BPM, {}, no markers.", audio.warp_mode.name())
                }
                (Some(bpm), false) => {
                    say!("Warp {bpm} BPM, {}:", audio.warp_mode.name());
                    for (n, marker) in audio.markers.iter().enumerate() {
                        say!(
                            "  {}: {:.3} s at beat {:.3}",
                            n + 1,
                            marker.frame as f64 / rate,
                            marker.tick / quarter
                        );
                    }
                }
            }
            Ok(())
        }
        EditCommand::AddMarker(id, seconds) => {
            let rate = controller
                .project()
                .clip(id)
                .and_then(|(_, c)| match &c.content {
                    sounder_model::TimelineContent::Audio(a) => Some(a.clip.sample_rate),
                    sounder_model::TimelineContent::Midi(_) => None,
                })
                .ok_or("Warp markers are for audio clips only.")?;
            let frame = (seconds.max(0.0) * f64::from(rate)).round() as u64;
            controller
                .add_warp_marker(id, frame)
                .map(|index| say!("Marker {}.", index + 1))
        }
        EditCommand::MoveMarker(id, index, beats) => {
            controller.move_warp_marker(id, index, beats * quarter)
        }
        EditCommand::RemoveMarker(id, index) => controller.remove_warp_marker(id, index),
        EditCommand::DetectTempo(id) => controller
            .detect_tempo(id)
            .map(|bpm| say!("Tempo {bpm} BPM. Warp is on.")),
        EditCommand::Transients(id) => {
            let rate = controller
                .project()
                .clip(id)
                .and_then(|(_, c)| match &c.content {
                    sounder_model::TimelineContent::Audio(a) => Some(f64::from(a.clip.sample_rate)),
                    sounder_model::TimelineContent::Midi(_) => None,
                })
                .ok_or("Transients are for audio clips only.")?;
            let found = controller.clip_transients(id);
            let times: Vec<String> = found
                .iter()
                .map(|&f| format!("{:.3}", f as f64 / rate))
                .collect();
            say!("{} transients (s): {}", found.len(), times.join(" "));
            Ok(())
        }
        EditCommand::Gain(id, db) => controller.set_clip_gain(id, db),
        EditCommand::Transpose(id, st) => controller.set_clip_transpose(id, st),
        EditCommand::Reverse(id, on) => controller.set_clip_reverse(id, on),
        EditCommand::Fades(id, fade_in, fade_out) => {
            controller.set_clip_fades(id, fade_in, fade_out)
        }
        EditCommand::SeamFade(id, ms) => controller.set_seam_fade(id, ms),
        EditCommand::Crossfade(id, beats) => controller.crossfade_next(id, beats * quarter),
        EditCommand::Consolidate(track, from, to) => {
            controller.consolidate(track, from.ticks(signature), to.ticks(signature))
        }
        EditCommand::Slice(id, spec) => {
            let mode = match spec {
                SliceSpec::Transients => SliceMode::Transients,
                SliceSpec::Quarters(q) => SliceMode::Grid(q * quarter),
                SliceSpec::Bar => SliceMode::Grid(f64::from(signature.ticks_per_bar())),
            };
            controller.slice_clip(id, mode).map(|_| ())
        }
        EditCommand::DrumsToMidi(id) => controller.drums_to_midi(id).map(|_| ()),
        EditCommand::Takes(track) => {
            let model = controller
                .project()
                .track(track)
                .ok_or_else(|| format!("Track {track} is gone. Select another track."))?;
            if model.takes.is_empty() {
                say!("Track {track} has no takes.");
            }
            let tempo = controller.settings().tempo;
            for (n, lane) in model.takes.iter().enumerate() {
                let clips: Vec<String> = lane
                    .clips
                    .iter()
                    .map(|c| format!("{} {:.0}-{:.0}", c.name, c.start(), c.end(tempo)))
                    .collect();
                say!("  {}: {} ({})", n + 1, lane.name, clips.join(", "));
            }
            Ok(())
        }
        EditCommand::Comp(track, lane, from, to) => {
            controller.comp_take(track, lane, from.ticks(signature), to.ticks(signature))
        }
        EditCommand::RemoveTake(track, lane) => controller.remove_take(track, lane),
        EditCommand::CountIn(bars) => {
            controller.set_count_in(bars);
            Ok(())
        }
        EditCommand::PunchIn(on) => {
            controller.set_punch(on, controller.punch().1);
            Ok(())
        }
        EditCommand::PunchOut(on) => {
            controller.set_punch(controller.punch().0, on);
            Ok(())
        }
        EditCommand::ExternalInput(track, input) => controller.set_external_input(track, input),
    }
}

/// Give the description of parameter `index` (from 0) of a device or an instrument.
fn param_of(infos: &'static [ParamInfo], index: usize) -> Result<&'static ParamInfo, String> {
    let count = infos.len();
    infos.get(index).ok_or_else(|| {
        format!(
            "There is no parameter {}. The last one is {count}.",
            index + 1
        )
    })
}

/// Run a console `mod` command: show, add, change or remove the Mod kit
/// routes of the instrument of a track. Each change shows the routes.
fn run_mod(
    controller: &mut Controller,
    track: TrackId,
    command: console::ModCommand,
) -> Result<(), String> {
    use controller::mods::{ModOwner, parse_target};
    use sounder_modkit::{Route, Source};

    let owner = ModOwner::Track(track);
    let kit = controller.mods(owner)?.kit;
    let apply = |route: &mut Route, options: &[console::RouteOption]| -> Result<(), String> {
        for option in options {
            match option {
                console::RouteOption::Amount(amount) => route.amount = *amount,
                console::RouteOption::Curve(curve) => route.curve = *curve,
                console::RouteOption::Bipolar(bipolar) => route.bipolar = *bipolar,
                console::RouteOption::Aux(None) => route.aux = Source::Off,
                console::RouteOption::Aux(Some(name)) => route.aux = kit.parse_source(name)?,
                console::RouteOption::On(on) => route.on = *on,
            }
        }
        Ok(())
    };
    match command {
        console::ModCommand::List => {}
        console::ModCommand::Add(source, param, options) => {
            let infos = controller.mods(owner)?.infos;
            let mut route = Route::new(
                kit.parse_source(&source)?,
                parse_target(infos, &param)?,
                0.0,
            );
            apply(&mut route, &options)?;
            controller.add_mod_route(owner, route)?;
        }
        console::ModCommand::Set(index, options) => {
            let mut route = *controller
                .mods(owner)?
                .mods
                .routes
                .get(index)
                .ok_or_else(|| format!("Route {} does not exist.", index + 1))?;
            apply(&mut route, &options)?;
            controller.change_mod_route(owner, index, |r| *r = route)?;
        }
        console::ModCommand::Remove(index) => controller.remove_mod_route(owner, index)?,
        console::ModCommand::Modulator(modulator, number, settings) => {
            controller.set_mod_modulator(owner, modulator, number, &settings)?;
        }
    }
    let place = controller.mods(owner)?;
    if place.mods.routes.is_empty() {
        say!(
            "Track {track} has no routes. Add one with `mod {track} add <SOURCE> <PARAM> <AMOUNT>`."
        );
    }
    for index in 0..place.mods.routes.len() {
        say!(
            "{}",
            controller::mods::describe_route(place.kit, place.infos, &place.mods.routes, index)
        );
    }
    Ok(())
}

/// Run a console `wavetable` command and show the tables of the track.
fn run_wavetable(
    controller: &mut Controller,
    track: TrackId,
    command: console::WavetableCommand,
) -> Result<(), String> {
    use console::WavetableCommand;
    use controller::mods::ModOwner;

    let owner = ModOwner::Track(track);
    match command {
        WavetableCommand::List => {}
        WavetableCommand::Import(osc, path, form) => {
            controller.import_wavetable(owner, osc, &path, form)?;
        }
        WavetableCommand::Clip(osc, clip, form) => {
            controller.wavetable_from_clip(owner, osc, clip, form)?;
        }
        WavetableCommand::Clear(osc) => controller.set_wavetable(owner, osc, None)?,
        WavetableCommand::Remap(osc, points) => controller.set_remap(owner, osc, points)?,
        WavetableCommand::Factory(osc, Some(name)) => {
            controller.factory_wavetable(owner, osc, &name)?;
        }
        WavetableCommand::Factory(_, None) => {
            for (name, group) in sounder_dsp::wavefactory::names() {
                say!("{group}: {name}");
            }
            return Ok(());
        }
        WavetableCommand::Edit(osc, edit) => controller.edit_wavetable(owner, osc, &edit)?,
        WavetableCommand::Morph(osc, keys, frames, mode) => {
            let count = controller.waves(owner)?.tables[osc]
                .as_ref()
                .map_or(1, |t| t.frame_count());
            let edit = sounder_dsp::wavedit::WaveEdit::Morph {
                keys: keys.unwrap_or_else(|| (0..count).collect()),
                frames: frames.unwrap_or(count),
                mode,
            };
            controller.edit_wavetable(owner, osc, &edit)?;
        }
    }
    let waves = controller.waves(owner)?;
    for (osc, (table, remap)) in waves.tables.iter().zip(&waves.remaps).enumerate() {
        let table = table.as_ref().map_or_else(
            || "no user table".to_owned(),
            |t| format!("table '{}', {} frame(s)", t.name, t.frame_count()),
        );
        let remap = if remap.is_empty() {
            String::new()
        } else {
            let points: Vec<String> = remap.iter().map(|[x, y]| format!("{x}:{y}")).collect();
            format!(", remap {}", points.join(","))
        };
        say!("Osc {}: {table}{remap}", osc + 1);
    }
    Ok(())
}

/// Run a console `route` command and show the route of the track.
/// Run a `synthfx` command, then show the effect chain.
fn run_synth_fx(
    controller: &mut Controller,
    track: TrackId,
    command: console::SynthFxCommand,
) -> Result<(), String> {
    use console::SynthFxCommand;
    use sounder_dsp::synth2::{self as s2, FX_SLOT1};

    let values = controller
        .project()
        .track(track)
        .and_then(|t| t.instrument.as_ref())
        .filter(|i| i.kind == sounder_engine::InstrumentKind::Synth2 && i.plugin.is_none())
        .map(|i| i.params.clone())
        .ok_or_else(|| format!("Track {track} has no Synth v2."))?;
    let order = s2::chain_order(&values);
    match command {
        SynthFxCommand::List => {}
        SynthFxCommand::Order(first) => {
            let rest = order.iter().filter(|fx| !first.contains(fx));
            let changes: Vec<(usize, f32)> = first
                .iter()
                .chain(rest)
                .enumerate()
                .map(|(place, fx)| (FX_SLOT1 + place, *fx as usize as f32))
                .collect();
            controller.set_instrument_params(track, &changes)?;
        }
        SynthFxCommand::On(fx, on) => {
            controller.set_instrument_param(track, fx.on_param(), f32::from(u8::from(on)))?;
        }
    }
    let values = controller
        .project()
        .track(track)
        .and_then(|t| t.instrument.as_ref())
        .map(|i| i.params.clone())
        .unwrap_or_default();
    let value = |index: usize| {
        values
            .get(index)
            .copied()
            .unwrap_or(s2::PARAMS[index].default)
    };
    for (place, fx) in s2::chain_order(&values).into_iter().enumerate() {
        let (on, knobs) = s2::fx_controls(fx);
        let state = if value(on) > 0.5 { "on " } else { "off" };
        let knobs: Vec<String> = knobs
            .iter()
            .map(|&index| {
                let info = &s2::PARAMS[index];
                format!("{} {}={}", index + 1, info.name, info.format(value(index)))
            })
            .collect();
        say!(
            "{:>2}. {:<10} {state} (param {})  {}",
            place + 1,
            fx.name(),
            on + 1,
            knobs.join(", ")
        );
    }
    Ok(())
}

fn run_route(
    controller: &mut Controller,
    track: TrackId,
    command: console::RouteCommand,
) -> Result<(), String> {
    use console::RouteCommand;
    use controller::mods::ModOwner;

    let owner = ModOwner::Track(track);
    match command {
        RouteCommand::List => {}
        RouteCommand::Preset(preset) => {
            controller.route_preset(owner, preset)?;
            say!("Route preset: {}.", preset.name());
        }
        RouteCommand::Link(from, to, level) => controller.link_nodes(owner, from, to, level)?,
        RouteCommand::Unlink(from, to) => controller.unlink_nodes(owner, from, to)?,
        RouteCommand::Response(filter, points) => {
            controller.set_filter_response(owner, filter, points)?;
        }
    }
    let route = controller.route(owner)?.clone();
    let links = controller.route_links(owner)?;
    let schedule =
        sounder_dsp::synth2::route::Schedule::compile(&sounder_core::route::RoutePatch {
            links: links.clone(),
            ..Default::default()
        });
    let delayed = schedule.delayed_links();
    if route.links.is_empty() {
        say!("Fixed flow (no drawn links):");
    }
    for link in &links {
        let note = if delayed.contains(&(link.from, link.to)) {
            " (frame before)"
        } else {
            ""
        };
        say!("  {} -> {}  {:.2}{note}", link.from, link.to, link.level);
    }
    let order: Vec<&str> = schedule.order().iter().map(|n| n.name()).collect();
    say!("Order: {}", order.join(", "));
    for (filter, points) in route.responses.iter().enumerate() {
        if !points.is_empty() {
            let points: Vec<String> = points.iter().map(|[x, y]| format!("{x}:{y}")).collect();
            say!("Filter {} response: {}", filter + 1, points.join(","));
        }
    }
    Ok(())
}

/// Wait for the import of sample `index` of a track and tell when it is
/// ready: a render right after the command must play the sample (D122).
fn sample_ready(
    controller: &mut Controller,
    track: sounder_engine::TrackId,
    index: usize,
) -> Result<(), String> {
    if !controller.wait_for_imports(SAMPLE_WAIT) {
        say!(
            "The import of sample {} takes long. It continues in the background.",
            index + 1
        );
        return Ok(());
    }
    match controller.sample_file(track, index) {
        Some(file) => {
            say!(
                "Sample {} is ready: {}.",
                index + 1,
                file.file_name().unwrap_or(file.as_os_str()).display()
            );
            for warning in controller.grain_warnings(track) {
                say!("Warning: {warning}");
            }
            Ok(())
        }
        None => Err(format!("Sample {} did not load.", index + 1)),
    }
}

/// Give the track of an instrument patch, or an error for an effect: only
/// an instrument has samples.
fn patch_track(owner: controller::PatchOwner) -> Result<sounder_engine::TrackId, String> {
    match owner {
        controller::PatchOwner::Track(track) => Ok(track),
        controller::PatchOwner::Device(_) => {
            Err("Only a Sounder Patch instrument (a track) has samples.".into())
        }
    }
}

/// Run a `patch` command, then show the patch (for `show`) or its compile state.
fn run_patch(
    controller: &mut Controller,
    owner: controller::PatchOwner,
    command: console::PatchCommand,
) -> Result<(), String> {
    use console::PatchCommand;
    use sounder_patch::model::EditError;

    /// Give the graph at `path`, or an error.
    fn graph<'a>(
        patch: &'a mut sounder_patch::Patch,
        path: &[sounder_patch::ModuleId],
    ) -> Result<&'a mut sounder_patch::Graph, EditError> {
        patch.graph.graph_at_mut(path).ok_or_else(|| {
            EditError::NoModule(
                path.iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("/"),
            )
        })
    }
    /// Give the module at `path`, or an error.
    fn module<'a>(
        patch: &'a mut sounder_patch::Patch,
        (path, id): &console::ModulePath,
    ) -> Result<&'a mut sounder_patch::Module, EditError> {
        graph(patch, path)?
            .module_mut(*id)
            .ok_or_else(|| EditError::NoModule(id.to_string()))
    }

    match command {
        PatchCommand::Show => {
            for line in views::describe_patch(&controller.patch(owner)?) {
                say!("{line}");
            }
        }
        PatchCommand::Kinds => {
            for line in views::describe_module_kinds() {
                say!("{line}");
            }
            return Ok(());
        }
        PatchCommand::Add(kind, path, name) => {
            let id = controller.edit_patch(owner, "Add module", |patch| {
                let graph = graph(patch, &path)?;
                let id = graph.add(kind)?;
                if let (Some(name), Some(module)) = (name, graph.module_mut(id)) {
                    module.name = name;
                }
                Ok(id)
            })?;
            let mut full: Vec<String> = path.iter().map(ToString::to_string).collect();
            full.push(id.to_string());
            say!("Module {} ({}).", full.join("/"), kind.label());
        }
        PatchCommand::Remove((path, id)) => {
            controller.edit_patch(owner, "Remove module", |patch| {
                graph(patch, &path)?.remove(id)
            })?;
        }
        PatchCommand::Connect((from_path, from), output, (to_path, to), input) => {
            if from_path != to_path {
                return Err(
                    "A cable connects two modules of the same graph. A sub-patch \
                            has input and output modules (subin, subout)."
                        .into(),
                );
            }
            controller.edit_patch(owner, "Connect", |patch| {
                graph(patch, &from_path)?.connect_named(from, &output, to, &input)
            })?;
        }
        PatchCommand::Disconnect((path, to), input, from) => {
            let removed = controller.edit_patch(owner, "Disconnect", |patch| {
                let graph = graph(patch, &path)?;
                let input = graph.input_index(to, &input)?;
                let from = match from {
                    Some(((_, id), output)) => Some((id, graph.output_index(id, &output)?)),
                    None => None,
                };
                Ok(graph.disconnect(to, input, from))
            })?;
            say!("{removed} cable(s) removed.");
        }
        PatchCommand::Set(place, param, value) => {
            let value = controller.edit_patch(owner, "Module value", |patch| {
                let path = place.1.to_string();
                module(patch, &place)?.set_param_text(&path, &param, &value)
            })?;
            say!("{param} = {value}");
        }
        PatchCommand::Code(place, code) => {
            controller.edit_patch(owner, "Core code", |patch| {
                module(patch, &place)?.set_code(&code)
            })?;
        }
        PatchCommand::Name(place, name) => {
            controller.edit_patch(owner, "Module name", |patch| {
                module(patch, &place)?.name = name;
                Ok(())
            })?;
        }
        PatchCommand::Voicing(place, voicing) => {
            controller.edit_patch(owner, "Module voices", |patch| {
                module(patch, &place)?.voicing = voicing;
                Ok(())
            })?;
        }
        PatchCommand::Voices(count) => {
            controller.edit_patch(owner, "Patch voices", |patch| {
                if patch.kind == sounder_patch::PatchKind::Effect {
                    return Err(EditError::Invalid("An effect patch has no voices.".into()));
                }
                patch.voices = count.clamp(1, sounder_patch::model::MAX_VOICES);
                Ok(())
            })?;
        }
        PatchCommand::Knob(index, name) => {
            controller.edit_patch(owner, "Knob name", |patch| {
                if patch.knobs.len() <= index {
                    patch.knobs.resize(index + 1, String::new());
                }
                patch.knobs[index] = name;
                Ok(())
            })?;
        }
        PatchCommand::Load(source) => {
            let name = controller.load_patch(owner, &source)?;
            say!("Patch \"{name}\" loaded.");
        }
        PatchCommand::Save(path) => {
            controller.save_patch(owner, &path)?;
            say!("Saved {}.", path.display());
            return Ok(());
        }
        PatchCommand::Clear => {
            let kind = controller.patch(owner)?.kind;
            controller.set_patch(
                owner,
                sounder_patch::Patch::new(kind, "Empty"),
                "Clear patch",
            )?;
        }
        PatchCommand::Arrange => {
            controller.edit_patch(owner, "Arrange modules", |patch| {
                patch.graph.arrange();
                Ok(())
            })?;
            return Ok(());
        }
        PatchCommand::PanelShow => {
            for line in views::describe_panel(&controller.patch(owner)?) {
                say!("{line}");
            }
            return Ok(());
        }
        PatchCommand::PanelAdd(item, cell) => {
            let index = controller.edit_patch(owner, "Add panel item", |patch| {
                if patch.panel.is_empty() {
                    patch.panel = sounder_patch::panel::auto_panel(patch);
                }
                patch.add_panel_item(item, cell)
            })?;
            say!("Panel item {}.", index + 1);
            return Ok(());
        }
        PatchCommand::PanelMove(index, cell, size) => {
            controller.edit_patch(owner, "Move panel item", |patch| {
                let size = match size {
                    Some(size) => size,
                    None => patch.panel.get(index).map_or((1, 1), |item| item.size),
                };
                patch.place_panel_item(index, cell, size)
            })?;
            return Ok(());
        }
        PatchCommand::PanelRemove(index) => {
            controller.edit_patch(owner, "Remove panel item", |patch| {
                patch.remove_panel_item(index)
            })?;
            return Ok(());
        }
        PatchCommand::PanelClear => {
            controller.edit_patch(owner, "Clear panel", |patch| {
                patch.panel.clear();
                Ok(())
            })?;
            return Ok(());
        }
        PatchCommand::Sample(index, path) => {
            let track = patch_track(owner)?;
            controller.load_sample(track, index, path)?;
            return sample_ready(controller, track, index);
        }
        PatchCommand::SampleClip(index, clip) => {
            let track = patch_track(owner)?;
            controller.load_sample_from_clip(track, index, clip)?;
            return sample_ready(controller, track, index);
        }
        PatchCommand::SampleClear(index) => {
            controller.clear_sample(patch_track(owner)?, index)?;
            return Ok(());
        }
    }
    let errors = controller.patch_errors(owner)?;
    if errors.is_empty() {
        let patch = controller.patch(owner)?;
        let program = sounder_patch::compile(&patch).map_err(|e| e.to_string())?;
        say!(
            "The patch compiles: {} modules, {} voice(s), {} cable(s) with one block of delay.",
            program.nodes.len(),
            program.voices,
            program.delayed
        );
    } else {
        say!("The patch does not compile. The device is silent until it does:");
        for line in errors {
            say!("  {line}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::offline_controller;

    /// Acceptance test 6 of phase 194: the console commands of the text notes.
    #[test]
    fn the_console_adds_shows_and_removes_text_notes() {
        let mut c = crate::controller::offline_controller();
        let mut run = |line: &str| run_window_line(&mut c, line);
        assert!(run("notes").unwrap().contains("No notes"));
        assert_eq!(run("note hat too loud").unwrap().trim(), "Note 1 added.");
        run("goto 5").unwrap();
        run("note 4 bars too long").unwrap();
        run("notedone 1").unwrap();
        let list = run("notes").unwrap();
        let lines: Vec<&str> = list.lines().map(str::trim).collect();
        assert_eq!(
            lines,
            ["2 [ ] 4 bars too long · bar 5", "1 [x] hat too loud"]
        );
        run("notedel 1").unwrap();
        assert!(run("notedel 1").is_err());
        assert_eq!(c.notes().len(), 1);
        assert_eq!(c.history_depth(), 0);
        c.stop_autosave();
    }

    #[test]
    fn patch_sample_answers_when_the_sample_is_ready() {
        // D122: the answer came at the start of the import, so a render right
        // after the command played without the sample.
        let mut controller = offline_controller();
        run_window_line(&mut controller, "miditrack patch").unwrap();
        let track = controller.project().tracks().last().unwrap().id;
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("demo/audio/bass_sounder_120.wav");
        let answer = run_window_line(
            &mut controller,
            &format!("patch {track} sample 2 {}", file.display()),
        )
        .unwrap();
        assert!(
            answer.contains("Sample 2 is ready: bass_sounder_120.wav"),
            "{answer}"
        );
        assert_eq!(controller.sample_file(track, 1), Some(file.as_path()));
        assert_eq!(controller.pending_imports(), 0);
    }

    #[test]
    fn a_granular_patch_on_a_short_word_warns_after_the_load() {
        // D123: the grains read the silence after the word, with no warning.
        let mut controller = offline_controller();
        run_window_line(&mut controller, "miditrack patch").unwrap();
        let track = controller.project().tracks().last().unwrap().id;
        run_window_line(
            &mut controller,
            &format!("patch {track} load factory:Granular cloud"),
        )
        .unwrap();
        let file =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("demo/audio/vocal_word_up.wav");
        let answer = run_window_line(
            &mut controller,
            &format!("patch {track} sample 1 {}", file.display()),
        )
        .unwrap();
        assert!(
            answer.contains("Warning: \"Grains\" reads sample 1"),
            "{answer}"
        );
        assert!(answer.contains("the position is 40 %"), "{answer}");
    }

    #[test]
    fn patch_lines_build_an_instrument_and_an_effect() {
        let mut controller = offline_controller();
        let run = |c: &mut Controller, line: &str| run_window_line(c, line);
        run(&mut controller, "miditrack patch").unwrap();
        let track = controller.project().tracks().last().unwrap().id;
        let t = track.to_string();
        let lines = [
            "patch T clear",
            "patch T add voice name=Voice",
            "patch T add osc",
            "patch T add adsr",
            "patch T add mul",
            "patch T add out",
            "patch T connect 1.Pitch 2.Pitch",
            "patch T connect 1.Gate 3.Gate",
            "patch T connect 2.Out 4.A",
            "patch T connect 3.Out 4.B",
            "patch T set 2 Wave Square",
        ];
        for line in lines {
            run(&mut controller, &line.replace('T', &t)).unwrap();
        }
        // A value is a number or the name of a step.
        assert!(run(&mut controller, &format!("patch {t} set 2 Wave Noise")).is_err());
        let answer = run(&mut controller, &format!("patch {t} connect 4.Out 5.L")).unwrap();
        assert!(
            answer.contains("The patch compiles: 5 modules, 8 voice(s)"),
            "{answer}"
        );
        let answer = run(&mut controller, &format!("patch {t} add lfo")).unwrap();
        assert!(answer.contains("Module 6 (lfo)"), "{answer}");
        let answer = run(&mut controller, &format!("patch {t} connect 2.Out 6.Rate")).unwrap();
        assert!(answer.contains("does not compile"), "{answer}");
        assert!(answer.contains("tocontrol"), "{answer}");
        run(&mut controller, &format!("patch {t} remove 6")).unwrap();
        run(&mut controller, &format!("patch {t} add core")).unwrap();
        run(
            &mut controller,
            &format!("patch {t} code 6 \"in x; out y; y = tanh(x * 2);\""),
        )
        .unwrap();
        let answer = run(
            &mut controller,
            &format!("patch {t} code 6 \"out y; y = q;\""),
        );
        assert!(answer.unwrap_err().contains("line 1, column 12"));
        let shown = run(&mut controller, &format!("patch {t}")).unwrap();
        assert!(
            shown.contains("2 osc \"Oscillator 2\"  Wave=Square"),
            "{shown}"
        );
        assert!(shown.contains("1.Pitch -> 2.Pitch"), "{shown}");
        assert!(
            run(&mut controller, &format!("patch {t} kinds"))
                .unwrap()
                .contains("wavetable")
        );
        // An effect patch on the same track, from the factory.
        run(&mut controller, &format!("addfx {t} patchfx")).unwrap();
        let device = controller.project().track(track).unwrap().devices[0].id;
        let answer = run(
            &mut controller,
            &format!("patch {device} load \"factory:Dub delay\""),
        )
        .unwrap();
        assert!(
            answer.contains("1 cable(s) with one block of delay"),
            "{answer}"
        );
        assert!(run(&mut controller, &format!("patch {device} voices 4")).is_err());
        // The panel: a knob, a scope of a module output, a move, a removal.
        assert!(
            run(
                &mut controller,
                &format!("patch {device} panel add knob 2 at 0,0")
            )
            .is_err()
        );
        let answer = run(
            &mut controller,
            &format!("patch {device} panel add knob 2 at 18,0"),
        );
        assert!(answer.unwrap().contains("Panel item 8."));
        run(
            &mut controller,
            &format!("patch {device} panel add scope 9.1"),
        )
        .unwrap();
        assert!(
            run(
                &mut controller,
                &format!("patch {device} panel add scope 99.1")
            )
            .is_err()
        );
        run(
            &mut controller,
            &format!("patch {device} panel move 8 18,4 2x2"),
        )
        .unwrap();
        let panel = run(&mut controller, &format!("patch {device} panel")).unwrap();
        assert!(panel.contains("scope 9.1"), "{panel}");
        assert!(panel.contains("at 18,4 size 2x2"), "{panel}");
        run(&mut controller, &format!("patch {device} panel remove 8")).unwrap();
        run(&mut controller, &format!("patch {device} arrange")).unwrap();
        assert!(run(&mut controller, &format!("patch {device} sample 1 x.wav")).is_err());
        assert!(run(&mut controller, &format!("patch {t} sample 9 x.wav")).is_err());
        controller.shutdown();
    }

    #[test]
    fn route_lines_build_the_route_of_the_stop_condition() {
        use sounder_core::route::Node;
        let mut controller = offline_controller();
        let track = controller
            .add_track(
                crate::controller::NewTrack::Midi(Some(
                    crate::controller::InstrumentChoice::Builtin(
                        sounder_engine::InstrumentKind::Synth2,
                    ),
                )),
                None,
            )
            .unwrap();
        // Osc 1 → filter 1 → fold → filter 2, next to osc 2 → comb.
        for line in [
            "route N unlink osc2 filter1",
            "route N unlink filter1 filter2",
            "route N link filter1 fx1",
            "route N link fx1 filter2",
            "route N link osc2 fx2",
            "route N link fx2 out",
            "param N 199 4",
            "param N 205 6",
        ] {
            let line = line.replace('N', &track.to_string());
            run_window_line(&mut controller, &line).unwrap();
        }
        let answer = run_window_line(&mut controller, &format!("route {track}")).unwrap();
        assert!(
            answer.contains("Order: Filter 1, FX 1, Filter 2, FX 2, Out"),
            "{answer}"
        );
        assert!(answer.contains("FX 2 -> Out  1.00"), "{answer}");
        let owner = crate::controller::mods::ModOwner::Track(track);
        let route = controller.route(owner).unwrap();
        assert_eq!(route.level(Node::Osc(1), Node::Filter(0)), None);
        assert!(run_window_line(&mut controller, &format!("route {track} link out osc1")).is_err());
        controller.shutdown();
    }

    #[test]
    fn window_lines_run_commands_and_give_errors() {
        let mut controller = offline_controller();
        assert_eq!(
            run_window_line(&mut controller, "tempo 100"),
            Ok(String::new())
        );
        assert_eq!(controller.settings().tempo, 100.0);
        assert_eq!(run_window_line(&mut controller, ""), Ok(String::new()));
        // The answer of a list command comes back as text, not on the terminal.
        let answer = run_window_line(&mut controller, "pos").unwrap();
        assert!(answer.contains("Tempo:     100 BPM"), "{answer}");
        assert!(run_window_line(&mut controller, "quit").is_err());
        assert!(run_window_line(&mut controller, "nosuchcommand").is_err());
        assert!(run_window_line(&mut controller, "tempo 5").is_err());
        controller.shutdown();
    }

    /// Phase 196: the monitor from the console. It makes no undo step.
    #[test]
    fn the_console_changes_what_the_person_hears() {
        let mut c = offline_controller();
        let mut run = |line: &str| run_window_line(&mut c, line);
        assert!(run("dim 20").unwrap().contains("20 dB quieter"));
        assert!(run("dim off").unwrap().contains("full level"));
        assert!(run("mono on").unwrap().contains("both sides"));
        assert!(run("ref on").unwrap_err().contains("Choose a reference"));
        assert!(run("ref /nowhere/a.wav").unwrap_err().contains("no file"));
        let song = concat!(env!("CARGO_MANIFEST_DIR"), "/demo/audio/vocal_word_up.wav");
        assert!(run(&format!("ref {song}")).unwrap().contains("loads"));
        assert!(run("ref on").unwrap().contains("ou hear the reference"));
        assert!(c.hears_reference() && c.mono() && !c.dim());
        assert_eq!(c.monitor_choices().dim_db, -20.0);
        assert_eq!(c.history_depth(), 0);
        c.shutdown();
    }

    /// LS-14: the candidates from the console. They make no undo step.
    #[test]
    fn the_console_shows_and_changes_the_candidates() {
        let mut c = offline_controller();
        let mut run = |line: &str| run_window_line(&mut c, line);
        assert!(run("cand").unwrap().contains("0 of 32 candidates."));
        assert!(run("cand add effect:eq").unwrap().contains("eq is a"));
        assert!(run("cand add 1").unwrap().contains("is a candidate"));
        assert!(run("cand add effect:nothing").is_err());
        assert!(run("cand add 999999").is_err());
        let list = run("cand").unwrap();
        assert!(list.contains("1  eq  (effect:eq)"), "{list}");
        assert!(list.contains("2 of 32 candidates."), "{list}");
        run("cand del 1").unwrap();
        assert!(run("cand del 2").unwrap_err().contains("There are 1"));
        assert!(run("cand clear").unwrap().contains("1 candidates removed"));
        assert!(run("cand").unwrap().contains("0 of 32"));
        assert_eq!(c.history_depth(), 0);
    }

    /// RP-2: a number in the range is the stored value as before, a larger one
    /// is a percent. A step number stays a number.
    #[test]
    fn parameter_lines_take_percent_and_units() {
        let mut c = offline_controller();
        let mut run = |line: &str| run_window_line(&mut c, line);
        run("addfx master chorus").unwrap();
        for (value, text) in [
            ("0.8", "Mix: 80 %"),
            ("50 %", "Mix: 50 %"),
            ("50%", "Mix: 50 %"),
            ("50", "Mix: 50 %"),
            ("1", "Mix: 100 %"),
        ] {
            let answer = run(&format!("fxparam d1 7 {value}")).unwrap();
            assert!(answer.contains(text), "{value}: {answer}");
        }
        let answer = run("fxparam d1 2 0.3 Hz").unwrap();
        assert!(answer.contains("Rate: 0.30 Hz"), "{answer}");
        assert!(run("fxparam d1 7 loud").unwrap_err().contains("`loud`"));
        assert!(run("fxparam d1 99 1").unwrap_err().contains("99"));
        assert!(run("fxparam d9 1 1").is_err());

        run("autopoint master d1:7 1 40 %").unwrap();
        run("autopoint master d1:7 2 0.7").unwrap();
        let answer = run("auto master").unwrap();
        assert!(
            answer.contains("40 %") && answer.contains("70 %"),
            "{answer}"
        );

        run("addfx master distortion").unwrap();
        // Step number 2 is 3 bands, the name `2` is 2 bands.
        let answer = run("fxparam d2 4 2").unwrap();
        assert!(answer.contains("Bands: 3"), "{answer}");
        let answer = run("fx master").unwrap();
        assert!(
            answer.contains("Band 4 does not run: `Bands` is 3."),
            "{answer}"
        );
        assert!(!answer.contains("Band 3 does not run"), "{answer}");
    }
}
