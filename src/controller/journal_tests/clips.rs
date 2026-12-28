//! Edits of the clips on the timeline.

use sounder_core::warp::WarpMode;
use sounder_model::ClipId;

use super::Journal;
use super::test_song::{BAR, BEAT, Parts};
use crate::audio_edit::SliceMode;
use crate::controller::{ArrangePlace, ClipRef, GridPart};

/// A clip that is not in the song.
const GONE: ClipId = ClipId(9_999);

pub(super) fn clips(j: &mut Journal, p: &Parts) {
    let [first, second] = p.midi;
    let tracks = [p.synth, p.audio];
    j.edit("move_clip", |c| c.move_clip(second, 2.0 * BAR, None));
    j.edit("move_clip, other track", |c| {
        c.move_clip(second, 2.0 * BAR, Some(p.drums))
    });
    j.edit("move_clip, wrong track", |c| {
        c.move_clip(second, 0.0, Some(p.audio))
    });
    j.edit("move_clip, one drag", |c| {
        [1.0, 2.0, 3.0].map(|beats| c.move_clip(second, BAR + beats * BEAT, None))
    });
    j.edit("move_clip, gone", |c| c.move_clip(GONE, 0.0, None));
    j.edit("trim_clip_start", |c| c.trim_clip_start(first, BEAT));
    j.edit("trim_clip_end", |c| c.trim_clip_end(first, 3.0 * BEAT));
    j.edit("trim_clip_end, one drag", |c| {
        [3.0, 2.0].map(|beats| c.trim_clip_end(first, beats * BEAT))
    });
    j.edit("trim_clip_end, gone", |c| c.trim_clip_end(GONE, BEAT));
    j.edit("stretch_clip", |c| c.stretch_clip(second, 2.0));
    j.edit("set_clip_loop", |c| c.set_clip_loop(second, Some(BEAT)));
    j.edit("split_clip", |c| c.split_clip(first, BEAT));
    j.edit("split_clip, outside", |c| c.split_clip(first, 9.0 * BAR));
    j.edit("duplicate_clip", |c| c.duplicate_clip(first));
    j.edit("delete_clip", |c| c.delete_clip(first));
    j.edit("delete_clip, gone", |c| c.delete_clip(GONE));
    j.edit("rename_clip", |c| {
        c.rename_clip(ClipRef::Timeline(first), "Riff")
    });
    j.edit("rename_clip, slot", |c| {
        c.rename_clip(ClipRef::Slot(p.synth, 0), "Riff")
    });
    j.edit("set_clip_color", |c| {
        c.set_clip_color(ClipRef::Timeline(first), Some(4))
    });
    j.edit("delete_clips", |c| c.delete_clips(&[first, second]));
    j.edit("move_clips", |c| c.move_clips(&[first, second], BAR, 1));
    j.edit("move_clips, wrong track", |c| {
        c.move_clips(&[first, second], BAR, 2)
    });
    j.edit("copy_clips_by", |c| {
        c.copy_clips_by(&[first, second], 2.0 * BAR, 0)
    });
    j.edit("nudge_clips", |c| c.nudge_clips(&[second], BEAT, false));
    j.edit("nudge_clips, ripple", |c| {
        c.nudge_clips(&[first], BEAT, true)
    });
    j.edit("ripple_delete_clips", |c| c.ripple_delete_clips(&[first]));
    j.edit("ripple_move_clips", |c| c.ripple_move_clips(&[first], BAR));
    j.edit("duplicate_clips", |c| c.duplicate_clips(&[first, second]));
    j.edit("cut_clips", |c| c.cut_clips(&[first]));
    j.edit("paste_clip", |c| c.paste_clip(p.synth, 4.0 * BAR));
    j.edit("cut_range", |c| c.cut_range(&tracks, BEAT, BAR));
    j.edit("delete_range", |c| c.delete_range(&tracks, BEAT, BAR));
    j.edit("duplicate_range", |c| c.duplicate_range(&tracks, BEAT, BAR));
    j.edit("insert_time", |c| c.insert_time(&tracks, BEAT, BAR));
    j.edit("delete_time", |c| c.delete_time(BEAT, BAR));
    let part = GridPart::Cells(vec![(p.synth, 0), (p.audio, 0)]);
    j.edit("copy_to_arrangement", |c| {
        c.copy_to_arrangement(&part, ArrangePlace::End)
            .map(|done| (done.clips, done.text))
    });
    j.edit("put_on_timeline", |c| c.put_on_timeline(p.synth, 0, 5, 2));
    j.edit("consolidate", |c| c.consolidate(p.synth, 0.0, 2.0 * BAR));
}

pub(super) fn audio(j: &mut Journal, p: &Parts) {
    let [first, second] = p.clips;
    j.edit("set_clip_gain", |c| c.set_clip_gain(first, -6.0));
    j.edit("set_clip_gain, one drag", |c| {
        [-1.0, -2.0, -3.0].map(|db| c.set_clip_gain(first, db))
    });
    j.edit("set_clip_gain, MIDI clip", |c| {
        c.set_clip_gain(p.midi[0], -6.0)
    });
    j.edit("set_clip_transpose", |c| c.set_clip_transpose(first, 3.0));
    j.edit("set_clip_reverse", |c| c.set_clip_reverse(first, true));
    j.edit("set_clip_fades", |c| c.set_clip_fades(first, 10.0, 20.0));
    j.edit("set_seam_fade", |c| c.set_seam_fade(first, 5.0));
    j.edit("crossfade_next", |c| c.crossfade_next(first, BEAT / 4.0));
    j.edit("crossfade_next, no clip after it", |c| {
        c.crossfade_next(second, BEAT)
    });
    j.edit("set_warp_mode", |c| c.set_warp_mode(first, WarpMode::Tones));
    j.edit("add_warp_marker", |c| c.add_warp_marker(first, 24_000));
    j.edit("detect_tempo", |c| c.detect_tempo(first));
    j.edit("set_warp", |c| c.set_warp(first, Some(100.0)));
    j.edit("turn_warp_on", |c| c.turn_warp_on(first));
    j.edit("set_clips_warp", |c| {
        c.set_clips_warp(&[first, second], true)
    });
    j.edit("set_warp_bars", |c| {
        c.set_warp_bars(ClipRef::Timeline(first), 2.0)
    });
    j.edit("quantize_audio", |c| c.quantize_audio(first, 240.0, 0.5));
    j.prepare(|c| {
        c.set_warp(first, Some(120.0)).unwrap();
        c.add_warp_marker(first, 24_000).unwrap()
    });
    j.edit("move_warp_marker", |c| {
        c.move_warp_marker(first, 0, BEAT * 1.25)
    });
    j.edit("move_warp_marker, one drag", |c| {
        [1.1, 1.2].map(|beats| c.move_warp_marker(first, 0, BEAT * beats))
    });
    j.edit("remove_warp_marker", |c| c.remove_warp_marker(first, 0));
    j.edit("remove_warp_marker, gone", |c| {
        c.remove_warp_marker(first, 7)
    });
    j.edit("set_clips_warp, off", |c| c.set_clips_warp(&[first], false));
    j.prepare(|c| {
        c.undo().unwrap();
        c.undo().unwrap()
    });
    j.edit("consolidate, audio", |c| {
        c.consolidate(p.audio, 0.0, 2.0 * BAR)
    });
    j.edit("slice_clip", |c| c.slice_clip(first, SliceMode::Grid(BEAT)));
    j.edit("slice_clip, transients", |c| {
        c.slice_clip(first, SliceMode::Transients)
    });
    j.edit("drums_to_midi", |c| c.drums_to_midi(first));
    j.edit("comp_take, no takes", |c| {
        c.comp_take(p.audio, 0, 0.0, BEAT)
    });
    j.prepare(|c| {
        c.checkpoint("Takes", None);
        for id in [first, second] {
            let clip = c.project.clip(id).unwrap().1.clone();
            c.project.add_take(p.audio, &[clip]);
        }
    });
    j.edit("comp_take", |c| c.comp_take(p.audio, 0, BAR, 2.0 * BAR));
    j.edit("remove_take", |c| c.remove_take(p.audio, 1));
    j.prepare(|c| c.undo().unwrap());
}
