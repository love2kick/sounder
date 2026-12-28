//! Text views for the console: position, tracks, session, mixer and meters.

mod mix;
mod notes;
mod patch;
mod ports;
mod session;
mod tracks;

use sounder_core::time::MusicalPosition;
use sounder_engine::Source;

use crate::controller::Controller;

pub use mix::{print_fx, print_meters, print_mixer, print_params, print_rack};
pub use notes::{print_automation, print_notes, print_steps, print_text_notes};
pub use patch::{describe_module_kinds, describe_panel, describe_patch};
pub use ports::{print_midi_ports, print_plugin_folders, print_plugins};
pub use session::{follow_text, print_scenes, print_session};
pub use tracks::{print_clips, print_tracks};

/// Show the transport position, what plays, the tempo, the loop and the metronome.
pub fn print_position(controller: &Controller) {
    let settings = controller.settings();
    let song = settings.time_signature;
    let signature = controller.play_signature();
    let position = MusicalPosition::from_ticks(controller.play_position(), signature);
    let state = match (settings.playing, controller.source()) {
        (false, _) => "stopped",
        (true, Source::Arrangement) => "the arrangement plays",
        (true, Source::Grid) => "the Session grid plays",
    };
    let range = settings.loop_range;
    let loop_start = MusicalPosition::from_ticks(range.start(), song);
    let loop_end = MusicalPosition::from_ticks(range.end(), song);
    let loop_state = if settings.loop_enabled { "on" } else { "off" };
    let metronome = if settings.metronome { "on" } else { "off" };
    say!("Position:  {position} ({state})");
    if controller.is_grid_playing() {
        let waits = MusicalPosition::from_ticks(settings.position, song);
        say!("Song:      waits at {waits}");
    }
    say!("Tempo:     {} BPM, {signature}", controller.play_tempo());
    say!("Loop:      {loop_start} to {loop_end} ({loop_state})");
    say!("Metronome: {metronome}");
}

/// Give the number of voices that play as text, for example `1 voice` or `3 voices`.
pub fn voices_text(voices: u16) -> String {
    if voices == 1 {
        "1 voice".to_owned()
    } else {
        format!("{voices} voices")
    }
}

#[cfg(test)]
mod tests;
