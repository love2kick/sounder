//! Edits of the notes and the length of MIDI clips.

use sounder_core::midi::{ControlKind, ControlPoint};
use sounder_model::generate::{Euclid, Melody};
use sounder_model::{GrooveAmounts, Quantization, StepSettings};

use super::Journal;
use super::test_song::{BAR, BEAT, Parts, note};
use crate::controller::{ClipRef, Generator, NoteTool};

pub(super) fn edits(j: &mut Journal, p: &Parts) {
    let clip = ClipRef::Timeline(p.midi[0]);
    let slot = ClipRef::Slot(p.synth, 0);
    let notes = || vec![note(0.0, 50), note(BEAT, 52)];
    j.edit("set_notes", |c| c.set_notes(clip, notes(), "Draw notes"));
    j.edit("set_notes, slot", |c| {
        c.set_notes(slot, notes(), "Draw notes")
    });
    j.edit("set_notes, audio clip", |c| {
        c.set_notes(ClipRef::Timeline(p.clips[0]), notes(), "Draw notes")
    });
    j.edit("set_controls", |c| {
        let point = ControlPoint {
            tick: BEAT,
            kind: ControlKind::PitchBend,
            value: 9_000,
        };
        c.set_controls(clip, vec![point], "Pitch bend")
    });
    j.edit("quantize_clip", |c| {
        c.quantize_clip(clip, Quantization::Quarter, 0.5, 0.0, true)
    });
    j.edit("legato_clip", |c| c.legato_clip(clip));
    j.edit("humanize_clip", |c| c.humanize_clip(clip, 0.0, 0));
    j.edit("set_midi_clip_length", |c| {
        c.set_midi_clip_length(clip, 2.0 * BEAT)
    });
    j.edit("set_midi_clip_length, slot", |c| {
        c.set_midi_clip_length(slot, 2.0 * BAR)
    });
    j.edit("insert_timeline_midi_clip", |c| {
        c.insert_timeline_midi_clip(p.synth, 4.0 * BAR, BAR)
    });
    j.edit("insert_timeline_midi_clip, audio track", |c| {
        c.insert_timeline_midi_clip(p.audio, 4.0 * BAR, BAR)
    });
    for (name, tool) in [
        ("invert", NoteTool::Invert),
        ("chop", NoteTool::Chop(2)),
        ("mute", NoteTool::Mute(true)),
        ("transpose", NoteTool::TransposeInScale(1)),
    ] {
        j.edit(&format!("apply_note_tool, {name}"), |c| {
            c.apply_note_tool(clip, None, tool, 1)
        });
    }
    let euclid = Generator::Euclid(Euclid {
        steps: 8,
        pulses: 3,
        rotation: 0,
        pitch: 40,
        step: BEAT / 2.0,
    });
    j.edit("generate_notes", |c| {
        c.generate_notes(clip, &euclid, 0.0, BAR, true)
    });
    let melody = Generator::Melody(Melody {
        step: BEAT,
        low: 60,
        high: 72,
        rests: 0.0,
        seed: 3,
    });
    j.edit("generate_notes, melody", |c| {
        c.generate_notes(slot, &melody, 0.0, BAR, false)
    });
    j.edit("set_midi_clip_loop", |c| {
        c.set_midi_clip_loop(clip, BEAT, 3.0 * BEAT)
    });
    j.edit("set_midi_clip_loop, empty", |c| {
        c.set_midi_clip_loop(clip, BEAT, BEAT)
    });
    j.edit("crop_midi_clip", |c| {
        c.set_midi_clip_loop(clip, BEAT, 2.0 * BEAT).unwrap();
        c.crop_midi_clip(clip)
    });
    j.edit("duplicate_midi_loop", |c| c.duplicate_midi_loop(clip));
    j.edit("shift_midi_time", |c| c.shift_midi_time(clip, BEAT, BEAT));

    let steps = ClipRef::Slot(p.drums, 0);
    j.edit("set_step", |c| c.set_step(steps, 2, 4, 90));
    j.edit("set_step, one stroke", |c| {
        [4, 5, 6].map(|index| c.set_step(steps, 2, index, 90))
    });
    j.edit("set_steps", |c| {
        let settings = StepSettings {
            step: BEAT / 4.0,
            swing: 0.0,
            rows: Vec::new(),
        };
        c.set_steps(steps, notes(), BAR, settings, "Steps")
    });
    j.edit("add_factory_groove", |c| c.add_factory_groove(1));
    j.edit("extract_groove", |c| c.extract_groove(clip, BEAT / 4.0, 16));
    j.prepare(|c| c.add_factory_groove(1).unwrap());
    let amounts = GrooveAmounts::default();
    j.edit("set_live_groove", |c| {
        c.set_live_groove(clip, Some(0), amounts)
    });
    j.edit("commit_groove", |c| c.commit_groove(0, clip, amounts));
    j.edit("remove_groove", |c| c.remove_groove(0));
    j.edit("remove_groove, gone", |c| c.remove_groove(5));
    j.prepare(|c| c.undo().unwrap());
}
