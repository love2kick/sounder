//! Text views of MIDI clips, automation lanes and text notes.

use sounder_core::time::{MusicalPosition, TimeSignature};
use sounder_model::{AutomationOwner, MidiClip};

use crate::controller::{ClipRef, Controller};

/// Show the notes of a MIDI clip with their numbers. Positions are from the clip start.
pub fn print_notes(clip: &MidiClip, signature: TimeSignature) {
    let bars = clip.length() / f64::from(signature.ticks_per_bar());
    let loop_text = match (clip.looped, clip.loop_start()) {
        (false, _) => String::new(),
        (true, 0.0) => ", looped".to_owned(),
        (true, start) => format!(
            ", looped from {}",
            MusicalPosition::from_ticks(start, signature)
        ),
    };
    say!(
        "{} notes, clip length {bars:.2} bars{loop_text}",
        clip.notes().len(),
    );
    for (index, note) in clip.notes().iter().enumerate() {
        let mut extra = String::new();
        if note.velocity_range != 0 {
            extra += &format!(" ({:+})", note.velocity_range);
        }
        if note.chance < sounder_model::FULL_CHANCE {
            extra += &format!("  chance {} %", note.chance);
        }
        if note.muted {
            extra += "  muted";
        }
        for kind in sounder_core::midi::OffsetKind::ALL {
            if note.offsets.get(kind) != 0 {
                let text = kind.text(note.offsets.get(kind));
                extra += &format!("  {} {text}", kind.name().to_lowercase());
            }
        }
        say!(
            "{:>4}  {}  {:>6} ticks  {:<4} ({})  velocity {}{extra}",
            index + 1,
            MusicalPosition::from_ticks(note.start, signature),
            note.length.round(),
            sounder_dsp::param::note_name(note.pitch),
            note.pitch,
            note.velocity
        );
    }
}

/// Show the steps of a MIDI clip on a drum track: one row for each pad that
/// has steps, `x` for a step, `X` for an accent, `.` for an empty step.
pub fn print_steps(controller: &Controller, clip: ClipRef) -> Result<(), String> {
    let (settings, pitches) = controller.step_settings(clip)?;
    let (_, midi) = controller
        .midi_clip(clip)
        .ok_or("The clip is not a MIDI clip.")?;
    let count = settings.count(midi.length());
    say!(
        "{count} steps of {} ticks, swing {:.0} %",
        settings.step,
        settings.swing * 100.0
    );
    for (pad, pitch) in pitches.iter().enumerate() {
        let row: String = (0..count)
            .map(|index| match settings.read(midi.notes(), *pitch, index) {
                Some(step) if step.velocity >= 120 => 'X',
                Some(_) => 'x',
                None => '.',
            })
            .collect();
        if row.contains(['x', 'X']) {
            say!(
                "pad {:>2} {:<4} {row}",
                pad + 1,
                sounder_dsp::param::note_name(*pitch)
            );
        }
    }
    Ok(())
}

/// Show the automation lanes of a track or a slot with their points.
pub fn print_automation(controller: &Controller, owner: AutomationOwner) -> Result<(), String> {
    let lanes = controller
        .project()
        .lanes(owner)
        .ok_or_else(|| format!("The {owner} is gone. Select another one."))?;
    let signature = controller.settings().time_signature;
    if lanes.is_empty() {
        say!("The {owner} has no automation lanes.");
    }
    for lane in lanes {
        let info = controller.target_info(owner.channel(), lane.target);
        let name = controller.target_label(owner.channel(), lane.target).name();
        let state = if lane.overridden {
            " (off: manual change)"
        } else {
            ""
        };
        say!("{} [{}]{state}", name, lane.target);
        for (index, point) in lane.envelope.points().iter().enumerate() {
            let value = info
                .as_ref()
                .map_or_else(|| point.value.to_string(), |i| i.scale.format(point.value));
            let curve = if point.curve == 0.0 {
                String::new()
            } else {
                format!("  curve {:+.2}", point.curve)
            };
            say!(
                "  {:>3}  {}  {value}{curve}",
                index + 1,
                MusicalPosition::from_ticks(point.tick, signature)
            );
        }
    }
    Ok(())
}

/// Print the text notes of the project with their numbers, and the last work.
pub fn print_text_notes(controller: &Controller) {
    if let Some(last) = controller.last_edits() {
        say!("{}", crate::project_io::last_work_text(last));
    }
    let notes = controller.notes();
    if notes.is_empty() {
        say!("No notes. `note <TEXT>` parks an idea.");
    }
    for note in notes {
        let mark = if note.done { "x" } else { " " };
        let place = controller.note_place_text(controller.place_of_note(note), true);
        let agent = if note.by_agent { "agent" } else { "" };
        let mut end = String::new();
        for part in [place.as_str(), agent] {
            if !part.is_empty() {
                end.push_str(&format!(" · {part}"));
            }
        }
        say!("  {:>3} [{mark}] {}{end}", note.id, note.text);
    }
}
