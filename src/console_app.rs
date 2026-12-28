//! The console mode: reads text commands, calls the controller and prints the results.

use std::io::{BufRead, IsTerminal};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use sounder_core::level::gain_to_db;
use sounder_engine::{ChannelParam, ChannelTarget, InstrumentKind};
use sounder_model::{MidiOutputRoute, SlotState};

use crate::browser;
use crate::candidates::MAX_CANDIDATES;
use crate::console::{
    self, ConsoleCommand, SceneChoice, SlotLoop, browse_catalog, browse_item, candidate_key,
    category_name, change_launch, edit_notes, generate, input_route, open_port, open_window,
    output_route, param_of, plugin_id, port_name, print_cpu, print_devices, print_info,
    print_routing, run_edit, run_mod, run_patch, run_route, run_song, run_synth_fx, run_wavetable,
    say_dim, show_notes, transform,
};
use crate::controller::{
    self, ArrangeError, Controller, DeviceChoice, InstrumentChoice, NewTrack, NoticeKind, Place,
    RecordLength,
};
use crate::stop_watch::{self, Stage};
use crate::views;

/// The time between two runs of the control loop.
const TICK: Duration = Duration::from_millis(50);

/// The time between two runs of the control loop while a plugin window is open.
const WINDOW_TICK: Duration = Duration::from_millis(5);

/// The longest wait for the signal of a closed terminal after the end of its input.
const HANGUP_WAIT: Duration = Duration::from_millis(500);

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
        ConsoleCommand::SlotLoop(track, scene, SlotLoop::On) => {
            controller.set_slot_looped(track, scene, true)
        }
        ConsoleCommand::SlotLoop(track, scene, SlotLoop::Set(repeat)) => {
            controller.set_slots_repeat(&[(track, scene)], repeat)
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
            .device_param_list(id)
            .ok_or_else(|| format!("Device {id} is gone. Select another device."))
            .and_then(|params| param_of(params, index))
            .and_then(|info| {
                let value = console::parse_param_value(info, &value)?;
                let value = controller.set_device_param(id, index, value)?;
                say!("{}: {}", info.name, info.format(value));
                Ok(())
            }),
        ConsoleCommand::LearnFx(id, index) => match controller.device_param_list(id) {
            Some(params) if index < params.len() => {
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

#[cfg(test)]
mod tests;
