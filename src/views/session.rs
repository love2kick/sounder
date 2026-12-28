//! Text views of the Session view: the clip slots and the scenes.

use sounder_core::time::TimeSignature;
use sounder_engine::Source;
use sounder_model::{FollowAction, SlotState};

use crate::controller::Controller;

/// The width of a column in the session view, in characters.
pub(super) const SESSION_COLUMN: usize = 16;

/// Show the clip slots: one column for each track, one row for each scene.
///
/// A mark before each clip name gives the state: `>` plays, `*` waits for the
/// launch grid, `x` stops at the next grid step, `.` does not play.
pub fn print_session(controller: &Controller) {
    let project = controller.project();
    let settings = controller.settings();
    say!(
        "Launch grid: {}. Arrangement: {}.",
        settings.launch_quantization,
        if controller.source() == Source::Grid {
            "silent, the grid plays (type `arrangement`)"
        } else if controller.is_off_arrangement() {
            "off on some tracks (type `arrangement`)"
        } else {
            "on"
        }
    );
    if project.scenes().is_empty() {
        say!("No scenes. Type `addscene` to add one.");
        return;
    }
    let mut header = format!("{:<SESSION_COLUMN$}", "Scene");
    for track in project.tracks() {
        header.push_str(&cell(&format!("{} {}", track.id, track.name)));
    }
    say!("{header}");
    for (index, scene) in project.scenes().iter().enumerate() {
        let mark = if index == controller.selected_scene() {
            ">"
        } else {
            " "
        };
        let mut row = cell(&format!("{mark}{} {}", index + 1, scene.name));
        for track in project.tracks() {
            let state = controller.slot_state(track.id, index);
            let text = match project.slot(track.id, index) {
                Some(slot) => format!("{} {}", slot_mark(state), slot.name),
                None if state != SlotState::Empty => format!("{} recording", slot_mark(state)),
                None => "-".to_owned(),
            };
            row.push_str(&cell(&text));
        }
        say!("{row}");
    }
}

/// Show the scenes with their settings, and the clip launch settings that
/// are not the defaults.
pub fn print_scenes(controller: &Controller) {
    let project = controller.project();
    let signature = controller.settings().time_signature;
    let status = controller.scene_status();
    let scene_name =
        |scene: Option<usize>| scene.map_or("none".to_owned(), |s| (s + 1).to_string());
    say!(
        "Selected scene: {}. Playing: {}. Queued: {}.",
        controller.selected_scene() + 1,
        scene_name(status.playing),
        scene_name(status.queued)
    );
    for (index, scene) in project.scenes().iter().enumerate() {
        let tempo = scene.tempo.map_or("-".to_owned(), |t| format!("{t} BPM"));
        let sig = scene.time_signature().map_or("-".to_owned(), |s| {
            format!("{}/{}", s.numerator(), s.denominator())
        });
        let follow = scene
            .follow
            .map_or("-".to_owned(), |f| follow_text(&f, signature));
        let bars = format!(
            "{}{}",
            controller.line_bars(index),
            if scene.bars.is_some() { "" } else { " auto" }
        );
        let bars = match scene.repeat_count() {
            1 => bars,
            repeats => format!("{bars} ×{repeats}"),
        };
        say!(
            "{:<4}{:<18}bars {bars:<9}tempo {tempo:<10}sig {sig:<6}follow {follow}",
            index + 1,
            scene.name
        );
    }
    for track in project.tracks() {
        for (index, slot) in track.slots.iter().enumerate() {
            let Some(slot) = slot else {
                continue;
            };
            let launch = &slot.launch;
            let mut parts = Vec::new();
            if let Some(grid) = launch.quantization {
                parts.push(format!("grid {grid}"));
            }
            if launch.legato {
                parts.push("legato".to_owned());
            }
            if launch.velocity > 0.0 {
                parts.push(format!("velocity {:.0} %", launch.velocity * 100.0));
            }
            if let Some(follow) = &launch.follow {
                parts.push(format!("follow {}", follow_text(follow, signature)));
            }
            if !parts.is_empty() {
                say!(
                    "Slot {}:{} {}: {}",
                    track.id,
                    index + 1,
                    slot.name,
                    parts.join(", ")
                );
            }
        }
    }
}

/// Give a follow action for people, for example `next 75 % / stop after 2 bars`.
///
/// The time is in the bars and beats of `signature`.
pub fn follow_text(follow: &FollowAction, signature: TimeSignature) -> String {
    let actions = if follow.chance_a >= 1.0 {
        follow.a.label().to_owned()
    } else {
        format!(
            "{} {:.0} % / {}",
            follow.a.label(),
            follow.chance_a * 100.0,
            follow.b.label()
        )
    };
    if follow.linked {
        format!("{actions} at the clip end")
    } else {
        format!("{actions} after {}", time_text(follow.time, signature))
    }
}

/// Give a time in ticks as whole bars, else as whole beats, else as ticks.
fn time_text(ticks: f64, signature: TimeSignature) -> String {
    let beats = ticks / f64::from(signature.ticks_per_beat());
    let bars = beats / f64::from(signature.numerator());
    if bars.fract() == 0.0 {
        format!("{bars} bars")
    } else if beats.fract() == 0.0 {
        format!("{beats} beats")
    } else {
        format!("{ticks:.0} ticks")
    }
}

/// Give the state mark of a clip slot.
pub(super) fn slot_mark(state: SlotState) -> &'static str {
    match state {
        SlotState::Empty => "-",
        SlotState::Stopped => ".",
        SlotState::Queued => "*",
        SlotState::Playing => ">",
        SlotState::Stopping => "x",
        SlotState::Recording => "o",
    }
}

/// Give a text as one session column: cut or padded to the column width.
pub(super) fn cell(text: &str) -> String {
    let cut: String = text.chars().take(SESSION_COLUMN - 1).collect();
    format!("{cut:<SESSION_COLUMN$}")
}
