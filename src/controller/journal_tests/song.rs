//! Edits of the transport, the locators, the tempo map and the sections.

use std::time::{Duration, Instant};

use sounder_core::midi::Scale;
use sounder_core::time::TimeSignature;
use sounder_model::{ProjectScale, Quantization};

use super::Journal;
use super::test_song::{BAR, BEAT, Parts};

pub(super) fn transport(j: &mut Journal, _: &Parts) {
    let three_four = TimeSignature::new(3, 4).unwrap();
    j.edit("set_tempo", |c| c.set_tempo(128.0));
    j.edit("set_tempo, one drag", |c| {
        for tempo in [121.0, 122.5, 130.0] {
            c.set_tempo(tempo);
        }
    });
    j.edit("set_tempo, no change", |c| c.set_tempo(120.0));
    j.edit("tap_tempo", |c| {
        let start = Instant::now();
        (0..5).fold(None, |_, tap| {
            c.tap_tempo(start + Duration::from_millis(500 * tap + tap * tap))
        })
    });
    j.edit("set_signature", |c| c.set_signature(three_four));
    j.edit("set_loop_bars", |c| c.set_loop_bars(2, 4));
    j.edit("set_loop_bars, too long", |c| c.set_loop_bars(2, u64::MAX));
    j.edit("set_loop_ticks", |c| c.set_loop_ticks(BEAT, BAR));
    j.edit("set_loop_ticks, one drag", |c| {
        [2.0, 3.0, 4.0].map(|beats| c.set_loop_ticks(BEAT, beats * BEAT))
    });
    j.edit("set_loop_enabled", |c| c.set_loop_enabled(true));
    j.edit("set_project_scale", |c| {
        c.set_project_scale(Some(ProjectScale {
            root: 2,
            scale: Scale::Minor,
        }));
    });
    // No undo steps: values of the engine.
    j.edit("set_metronome", |c| c.set_metronome(true));
    j.edit("set_launch_quantization", |c| {
        c.set_launch_quantization(Quantization::Quarter);
    });
    j.edit("locate, play, stop", |c| {
        c.locate(BAR);
        c.play();
        c.stop();
        c.stop();
    });
}

pub(super) fn map(j: &mut Journal, _: &Parts) {
    let three_four = TimeSignature::new(3, 4).unwrap();
    j.edit("add_locator", |c| c.add_locator(BAR, ""));
    j.edit("add_tempo_point", |c| {
        c.add_tempo_point(2.0 * BAR, 90.0, false)
    });
    j.edit("add_signature_change", |c| {
        c.add_signature_change(2.0 * BAR, three_four)
    });
    let before = j.prepare(|c| {
        let depth = c.history_depth();
        c.add_locator(0.0, "Intro");
        c.add_locator(BAR, "Verse");
        c.add_locator(2.0 * BAR, "End");
        c.add_tempo_point(2.0 * BAR, 90.0, false).unwrap();
        c.add_signature_change(2.0 * BAR, three_four).unwrap();
        depth
    });
    j.edit("rename_locator", |c| c.rename_locator(1, "Chorus"));
    j.edit("rename_locator, gone", |c| c.rename_locator(9, "Chorus"));
    j.edit("move_locator", |c| c.move_locator(1, BAR + BEAT));
    j.edit("move_locator, one drag", |c| {
        [1.0, 2.0, 3.0].map(|beats| c.move_locator(1, BAR + beats * BEAT))
    });
    j.edit("remove_locator", |c| c.remove_locator(1));
    j.edit("move_tempo_point", |c| c.move_tempo_point(0, BAR, 95.0));
    j.edit("move_tempo_point, one drag", |c| {
        [91.0, 92.0].map(|tempo| c.move_tempo_point(0, 2.0 * BAR, tempo))
    });
    j.edit("set_tempo_ramp", |c| c.set_tempo_ramp(0, true));
    j.edit("remove_tempo_point", |c| c.remove_tempo_point(0));
    j.edit("remove_signature_change", |c| c.remove_signature_change(0));
    j.edit("set_tempo, with tempo changes", |c| c.set_tempo(128.0));
    j.edit("set_signature, with tempo changes", |c| {
        c.set_signature(three_four);
    });
    j.edit("move_section", |c| c.move_section(1, 0));
    j.edit("duplicate_section", |c| c.duplicate_section(0, 1));
    j.edit("delete_section", |c| c.delete_section(0));
    j.edit("section_to_line", |c| {
        c.section_to_line(0).map(|line| line.text)
    });
    // The next subjects start from the song without a tempo map.
    j.prepare(|c| {
        while c.history_depth() > before {
            c.undo().unwrap();
        }
    });
}
