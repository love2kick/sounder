//! The console mode: reads text commands, calls the controller and prints the results.

use std::io::BufRead;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use sounder_core::level::gain_to_db;
use sounder_engine::ChannelParam;

use crate::console::{self, ConsoleCommand};
use crate::controller::{self, Controller, NoticeKind};
use crate::views;

/// The time between two runs of the control loop.
const TICK: Duration = Duration::from_millis(50);

/// Run the console until the user types `quit` or closes the console input.
pub fn run(mut controller: Controller) {
    let lines = spawn_console_reader();
    println!("Type `help` to see the commands.");
    loop {
        match lines.recv_timeout(TICK) {
            Ok(line) => {
                if !handle_line(&mut controller, &line) {
                    break;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        controller.tick();
        print_notices(&mut controller);
    }
    controller.shutdown();
}

fn print_notices(controller: &mut Controller) {
    for notice in controller.take_notices() {
        match notice.kind {
            NoticeKind::Info => println!("{}", notice.text),
            NoticeKind::Error => println!("Error: {}", notice.text),
        }
    }
}

/// Handle one console line. Give `false` if the user wants to stop.
fn handle_line(controller: &mut Controller, line: &str) -> bool {
    let command = match console::parse(line) {
        Ok(Some(command)) => command,
        Ok(None) => return true,
        Err(message) => {
            println!("{message}");
            return true;
        }
    };

    let result = match command {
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
            views::print_position(controller.settings());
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
            controller.load(path).map(|()| println!("{text}"))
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
        ConsoleCommand::Session => {
            controller.tick();
            views::print_session(controller);
            Ok(())
        }
        ConsoleCommand::LaunchSlot(track, scene) => {
            controller.press_slot(track, scene);
            Ok(())
        }
        ConsoleCommand::ReleaseSlot(track, scene) => {
            controller.release_slot(track, scene);
            Ok(())
        }
        ConsoleCommand::LaunchScene(scene) => controller.launch_scene(scene),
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
            println!("Scene {} added.", scene + 1);
            Ok(())
        }
        ConsoleCommand::LoadSlot(track, scene, path) => {
            let text = format!("Loading {} ...", path.display());
            controller
                .load_into_slot(path, track, scene, true)
                .map(|()| println!("{text}"))
        }
        ConsoleCommand::SlotMode(track, scene, mode) => {
            controller.set_slot_mode(track, scene, mode)
        }
        ConsoleCommand::SlotLoop(track, scene, looped) => {
            controller.set_slot_looped(track, scene, looped)
        }
        ConsoleCommand::Move(id, bar) => controller.move_clip(id, bar),
        ConsoleCommand::ClipLoop(id, bars) => controller.set_clip_loop(id, bars),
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
            println!("Return track {id}: {name}.");
            Ok(())
        }
        ConsoleCommand::RemoveReturn(id) => controller.remove_return(id),
        ConsoleCommand::Send {
            track,
            target,
            level,
            pre_fader,
        } => controller.set_send(track, target, level, pre_fader),
        ConsoleCommand::Latency(id, frames) => controller.set_latency(id, frames),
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
            println!(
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
        ConsoleCommand::Devices => {
            if let Err(error) = print_devices() {
                println!("Cannot read the devices: {error}");
            }
            Ok(())
        }
        ConsoleCommand::Help => {
            println!("{}", console::HELP);
            Ok(())
        }
        ConsoleCommand::Quit => return false,
    };
    if let Err(message) = result {
        println!("{message}");
    }
    true
}

fn print_info(controller: &Controller) {
    let Some(device) = controller.device_info() else {
        println!("The audio output does not run.");
        return;
    };
    let block = device
        .block_size
        .map_or_else(|| "set by the driver".to_owned(), |f| format!("{f} frames"));
    let tone = controller.settings().tone;
    println!("Device:      {} ({})", device.name, device.id);
    println!("Sample rate: {} Hz", device.sample_rate);
    println!("Channels:    {}", device.channels);
    println!("Format:      {}", device.format);
    println!("Block size:  {block}");
    println!("Underruns:   {}", controller.xruns());
    println!(
        "Tone:        {} Hz, {:.1} dB",
        tone.frequency,
        gain_to_db(tone.volume)
    );
}

/// Show the output devices. `*` marks the default device.
pub fn print_devices() -> anyhow::Result<()> {
    let devices = controller::output_devices()?;
    if devices.is_empty() {
        println!("No output devices.");
    }
    for device in devices {
        let mark = if device.is_default { "*" } else { " " };
        println!("{mark} {}  {}", device.id, device.name);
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
