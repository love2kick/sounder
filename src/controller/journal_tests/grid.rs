//! Edits of the clip slots and the scenes.

use sounder_core::time::TimeSignature;
use sounder_core::warp::WarpMode;
use sounder_engine::LaneStatus;
use sounder_model::{ClipLaunch, ClipRepeat, FollowAction, LaunchMode, Quantization, TrackId};

use super::Journal;
use super::test_song::{BAR, Parts};

pub(super) fn edits(j: &mut Journal, p: &Parts) {
    scenes(j, p);
    slots(j, p);
    slot_audio(j, p);
}

fn scenes(j: &mut Journal, p: &Parts) {
    j.edit("add_scene", |c| c.add_scene(""));
    j.edit("add_scene, name", |c| c.add_scene("Drop"));
    j.edit("add_scenes_until", |c| c.add_scenes_until(6));
    j.edit("add_scenes_until, no change", |c| c.add_scenes_until(2));
    j.edit("insert_scene", |c| c.insert_scene(1));
    j.edit("insert_named_scene", |c| c.insert_named_scene(1, "Break"));
    j.edit("name_scene", |c| c.name_scene(0, "Intro"));
    j.edit("rename_scene", |c| c.rename_scene(0, "Intro"));
    j.edit("duplicate_scene", |c| c.duplicate_scene(0));
    j.edit("move_scene", |c| c.move_scene(0, 2));
    j.edit("remove_scene", |c| c.remove_scene(0));
    j.edit("remove_scene, gone", |c| c.remove_scene(99));
    j.edit("capture_scene, nothing plays", |c| c.capture_scene());
    let plays = LaneStatus {
        playing: Some(0),
        ..LaneStatus::default()
    };
    j.prepare(|c| c.session.insert(p.synth, plays));
    j.edit("capture_scene", |c| c.capture_scene());
    j.prepare(|c| c.session.clear());
    j.edit("set_scene_color", |c| c.set_scene_color(0, Some(5)));
    j.edit("set_scene_tempo", |c| c.set_scene_tempo(0, Some(140.0)));
    j.edit("set_scene_tempo, one drag", |c| {
        [130.0, 131.0].map(|tempo| c.set_scene_tempo(0, Some(tempo)))
    });
    j.edit("set_scene_signature", |c| {
        c.set_scene_signature(0, TimeSignature::new(3, 4))
    });
    j.edit("set_scene_bars", |c| c.set_scene_bars(0, Some(2)));
    j.edit("set_scene_repeats", |c| c.set_scene_repeats(0, 3));
    j.edit("set_scene_follow", |c| {
        c.set_scene_follow(0, Some(FollowAction::default()))
    });
}

fn slots(j: &mut Journal, p: &Parts) {
    let gone = TrackId(99);
    j.edit("insert_midi_clip", |c| c.insert_midi_clip(p.synth, 1, None));
    j.edit("insert_midi_clip, gone", |c| {
        c.insert_midi_clip(p.synth, 99, None)
    });
    j.edit("clear_slot", |c| c.clear_slot(p.synth, 0));
    j.edit("clear_slot, empty", |c| c.clear_slot(p.synth, 2));
    j.edit("clear_slot, gone", |c| c.clear_slot(gone, 0));
    j.edit("set_slot_mode", |c| {
        c.set_slot_mode(p.synth, 0, LaunchMode::Gate)
    });
    j.edit("set_slot_mode, empty", |c| {
        c.set_slot_mode(p.synth, 2, LaunchMode::Gate)
    });
    j.edit("set_slot_launch", |c| {
        let launch = ClipLaunch {
            quantization: Some(Quantization::Quarter),
            legato: true,
            ..ClipLaunch::default()
        };
        c.set_slot_launch(p.synth, 0, launch)
    });
    j.edit("set_slot_gain", |c| c.set_slot_gain(p.audio, 0, -3.0));
    j.edit("set_slot_gain, one drag", |c| {
        [-1.0, -2.0].map(|db| c.set_slot_gain(p.audio, 0, db))
    });
    j.edit("set_slots_repeat", |c| {
        c.set_slots_repeat(&[(p.synth, 0), (p.audio, 0)], ClipRepeat::Times(2))
    });
    j.edit("set_slots_looped", |c| {
        c.set_slots_looped(&[(p.synth, 0), (p.audio, 0)], false)
    });
    j.edit("set_slot_looped", |c| c.set_slot_looped(p.audio, 0, false));
    j.edit("set_slot_bars", |c| c.set_slot_bars(p.synth, 0, 2));
    j.edit("move_slot", |c| {
        c.move_slot((p.synth, 0), (p.drums, 1), false)
    });
    j.edit("move_slot, copy", |c| {
        c.move_slot((p.synth, 0), (p.synth, 1), true)
    });
    j.edit("move_slot, wrong track", |c| {
        c.move_slot((p.synth, 0), (p.audio, 1), false)
    });
    j.edit("move_slots", |c| {
        c.move_slots(&[p.synth, p.drums], 0..1, (0, 1), false)
    });
    j.edit("duplicate_slot", |c| c.duplicate_slot(p.synth, 0));
    j.edit("duplicate_slots", |c| {
        c.duplicate_slots(&[p.synth, p.audio], 0..1)
    });
    j.edit("clear_slots", |c| c.clear_slots(&[p.synth, p.audio], 0..2));
    j.edit("cut_slots", |c| c.cut_slots(&[p.synth, p.audio], 0..1));
    j.edit("paste_slot", |c| c.paste_slot(p.synth, 2));
    j.edit("copy_arrangement_to_slot", |c| {
        c.copy_arrangement_to_slot(p.synth, 2, BAR)
    });
    j.edit("copy_clip_to_slot", |c| {
        c.copy_clip_to_slot(p.midi[0], p.synth, 3)
    });
}

fn slot_audio(j: &mut Journal, p: &Parts) {
    j.edit("set_slot_warp", |c| {
        c.set_slot_warp(p.audio, 0, Some(100.0))
    });
    j.edit("turn_slot_warp_on", |c| c.turn_slot_warp_on(p.audio, 0));
    j.edit("set_slot_warp_mode", |c| {
        c.set_slot_warp_mode(p.audio, 0, WarpMode::Texture)
    });
    j.edit("set_slot_transpose", |c| {
        c.set_slot_transpose(p.audio, 0, -5.0)
    });
    j.edit("set_slot_reverse", |c| c.set_slot_reverse(p.audio, 0, true));
    j.edit("set_slot_fades", |c| c.set_slot_fades(p.audio, 0, 5.0, 6.0));
    j.edit("set_slot_fades, MIDI", |c| {
        c.set_slot_fades(p.synth, 0, 5.0, 6.0)
    });
    // Calls of the engine without an undo step.
    j.edit("launch_slot, launch_scene, stop_clips", |c| {
        c.launch_slot(p.synth, 0);
        c.release_slot(p.synth, 0);
        c.launch_scene(0).unwrap();
        c.stop_clips(None);
        c.back_to_arrangement();
    });
}
