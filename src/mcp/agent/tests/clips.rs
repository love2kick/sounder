//! Clips, notes, scenes and warp.

use super::*;
use crate::controller::ClipRef;
use crate::mcp::args::clip_ref;
use crate::mcp::tools::clips::{NoteArgs, note};
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_model::{ClipId, SlotClip};

#[test]
fn a_launch_tells_the_source_and_an_empty_scene_does_not_start() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }));
    c.add_scene("Intro");
    let source = |agent: &mut Agent, c: &mut Controller| {
        let Answer::Json(info) = call(agent, c, "project_info", json!({})) else {
            panic!("project_info gives JSON");
        };
        info.get("result").unwrap_or(&info)["source"].clone()
    };
    assert_eq!(source(&mut agent, &mut c), "arrangement");
    let empty = call(&mut agent, &mut c, "launch", json!({ "scene": 1 }));
    assert!(format!("{empty:?}").contains("has no clips"), "{empty:?}");
    c.report_source_for_tests(sounder_engine::Source::Grid, true, 0.0);
    assert_eq!(source(&mut agent, &mut c), "session");
}

/// Phase 157: the agent sees and edits the song without the sound that a person
/// tries, and its step does not hold it.
#[test]
fn an_agent_call_ends_a_try() {
    use crate::controller::{Place, TryRequest, TrySound, TryView};
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    c.try_sound(TryRequest {
        sound: TrySound::Default,
        name: "Default MIDI track".into(),
        place: Place::NewTrack,
        view: TryView::Window,
        chord: false,
    })
    .unwrap();
    assert_eq!(c.project().tracks().len(), 1);
    // The candidates are not in the song: the person goes on with the try.
    let add = json!({ "action": "add", "keys": ["effect:eq"] });
    call(&mut agent, &mut c, "candidates", add);
    assert_eq!(c.candidates().keys(), ["effect:eq"]);
    // The text notes are not in the song either. The track of the try has no note.
    let add = json!({ "action": "add", "text": "too loud", "track": 1 });
    let answer = call(&mut agent, &mut c, "notes", add);
    assert!(matches!(answer, Answer::Error(_)), "{answer:?}");
    let add = json!({ "action": "add", "text": "too loud", "bar": 3 });
    call(&mut agent, &mut c, "notes", add);
    assert_eq!(c.open_notes(), 1);
    assert!(c.trying().is_some());
    call(&mut agent, &mut c, "track_add", json!({ "kind": "audio" }));
    assert!(c.trying().is_none());
    assert_eq!(c.project().tracks().len(), 1, "only the track of the agent");
    assert!(!c.project().tracks()[0].is_midi());
    assert_eq!(c.history_depth(), 1);
}

/// L-4 to L-6: the order, the song from the scenes, and a scene from a section.
#[test]
fn scenes_play_in_order_and_go_into_the_arrangement_and_back() {
    let dir = sounder_test_dir::TestDir::new("agent-scenes");
    let mut c = crate::controller::offline_controller();
    c.use_archive(&dir, false);
    let mut agent = Agent::new(Roots::default());
    call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }));
    let none = json!({ "in_order": true });
    let empty = call(&mut agent, &mut c, "launch", none);
    assert!(matches!(empty, Answer::Error(_)), "{empty:?}");
    for (row, name) in ["Intro", "Verse"].into_iter().enumerate() {
        c.add_scene(name);
        c.insert_midi_clip(TrackId(1), row, Some(2)).unwrap();
    }
    let mut json =
        |c: &mut Controller, tool: &str, args: Value| match call(&mut agent, c, tool, args) {
            Answer::Json(answer) => answer.get("result").unwrap_or(&answer).clone(),
            other => panic!("{tool}: {other:?}"),
        };
    json(&mut c, "launch", json!({ "in_order": true, "scene": 2 }));
    assert!(c.sent.join(" ").contains("PlayLines(Some(1))"));
    json(&mut c, "launch", json!({ "in_order": false }));
    assert!(c.sent.join(" ").contains("LeaveOrder"));
    json(&mut c, "scene_set", json!({ "scene": 2, "repeats": 2 }));
    let song = json(&mut c, "scenes_to_arrangement", json!({}));
    assert_eq!(song["end_beat"], 24.0, "{song}");
    assert_eq!(song["sections"][1]["name"], "Verse", "{song}");
    assert_eq!(song["clips"].as_array().unwrap().len(), 2, "{song}");
    let args = json!({ "scenes": [2], "tracks": [1], "bar": 9 });
    let cell = json(&mut c, "scenes_to_arrangement", args);
    assert_eq!(
        (&cell["start_beat"], &cell["end_beat"]),
        (&json!(32.0), &json!(40.0))
    );
    assert_eq!(cell["copy"], Value::Null, "nothing goes away: {cell}");
    let song = json(&mut c, "scenes_to_arrangement", json!({ "replace": true }));
    assert_eq!(c.project().tracks()[0].clips.len(), 2);
    let args = json!({ "version": song["copy"] });
    assert!(
        args["version"].is_string(),
        "the version from before the replace: {song}"
    );
    let scene = json(&mut c, "section_to_scene", json!({ "section": 2 }));
    assert_eq!((&scene["scene"], &scene["bars"]), (&json!(3), &json!(4)));
    assert_eq!(scene["name"], "Verse 2");
    // One call is one undo step.
    json(&mut c, "undo", json!({}));
    assert_eq!(c.project().scenes().len(), 2);
}

#[test]
fn clip_warp_sets_bars_and_quantizes_a_timeline_clip() {
    use sounder_model::{ClipModel, ClipParams, ClipSource};
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    // Four seconds with a click a little after each beat of 120 BPM.
    let mut samples = vec![0.0_f32; 192_000];
    for beat in 0..8 {
        let at = beat * 24_000 + if beat > 0 { 900 } else { 0 };
        for (i, sample) in samples[at..at + 200].iter_mut().enumerate() {
            *sample = 0.9 * (-(i as f32) / 40.0).exp();
        }
    }
    let buffer = sounder_core::buffer::AudioBuffer::new(48_000, vec![samples]);
    let id = c.add_audio_clip_for_test(ClipModel {
        source: ClipSource::Memory(Arc::new(buffer)),
        sample_rate: 48_000,
        params: ClipParams::full(192_000, 0.0, 48_000.0),
    });
    let args = json!({ "clip": id.0, "bars": 2.0, "quantize": "1/4", "strength": 100.0 });
    let answer = call(&mut agent, &mut c, "clip_warp", args);
    let Answer::Json(answer) = answer else {
        panic!("clip_warp gives JSON: {answer:?}");
    };
    assert_eq!(answer["warp_bpm"], 120.0, "{answer}");
    assert_eq!(answer["quantized_hits"], 7);
    let Answer::Json(info) = call(&mut agent, &mut c, "project_info", json!({})) else {
        panic!("project_info gives JSON");
    };
    assert_eq!(
        info["tracks"][0]["clips"][0]["warp"],
        "Warp 120.0 BPM, Beats"
    );
    let args = json!({ "clip": id.0, "warp": false, "bars": 2.0 });
    let answer = call(&mut agent, &mut c, "clip_warp", args);
    assert!(matches!(answer, Answer::Error(_)), "{answer:?}");
    let args = json!({ "clip": id.0, "strength": 50.0 });
    let answer = call(&mut agent, &mut c, "clip_warp", args);
    assert!(matches!(answer, Answer::Error(_)), "{answer:?}");
    let args = json!({ "clip": id.0, "quantize": "1/16", "strength": 150.0 });
    let answer = call(&mut agent, &mut c, "clip_warp", args);
    assert!(matches!(answer, Answer::Error(_)), "{answer:?}");
}

#[test]
fn clip_warp_sets_the_warp_of_a_slot_and_project_info_gives_it() {
    use sounder_model::{ClipModel, ClipParams, ClipSource, SlotModel};
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    call(&mut agent, &mut c, "track_add", json!({ "kind": "audio" }));
    let track = c.project().tracks()[0].id;
    c.add_scene("one");
    let buffer = sounder_core::buffer::AudioBuffer::new(48_000, vec![vec![0.0; 96_000]]);
    let clip = ClipModel {
        source: ClipSource::Memory(Arc::new(buffer)),
        sample_rate: 48_000,
        params: ClipParams::full(96_000, 0.0, 48_000.0),
    };
    let slot = SlotModel::new("loop", None, SlotClip::Audio(clip.into()));
    c.set_slot_for_test(track, 0, slot);
    let args = json!({ "track": track.0, "scene": 1, "bpm": 100.0, "mode": "complex" });
    let answer = call(&mut agent, &mut c, "clip_warp", args);
    assert!(matches!(answer, Answer::Json(_)), "{answer:?}");
    let Answer::Json(info) = call(&mut agent, &mut c, "project_info", json!({})) else {
        panic!("project_info gives JSON");
    };
    let slot = &info["tracks"][0]["slots"][0];
    assert_eq!(slot["warp_bpm"], 100.0);
    assert_eq!(slot["warp_mode"], "Complex");
    // 2 s of audio at its original tempo of 100 BPM.
    assert_eq!(slot["length_beats"], 3.333);
    let args = json!({ "track": track.0, "scene": 1, "warp": false, "bpm": 90.0 });
    let answer = call(&mut agent, &mut c, "clip_warp", args);
    assert!(matches!(answer, Answer::Error(_)), "{answer:?}");
    let args = json!({ "track": track.0, "scene": 1, "warp": false });
    call(&mut agent, &mut c, "clip_warp", args);
    assert_eq!(
        c.project()
            .slot(track, 0)
            .and_then(|s| s.clip.audio())
            .unwrap()
            .warp,
        None
    );
}

#[test]
fn scene_set_sampler_warp_and_clip_envelopes() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    c.add_scene("one");
    let args = json!({ "scene": 1, "tempo": 128.0, "signature": "3/4" });
    let Answer::Json(scene) = call(&mut agent, &mut c, "scene_set", args) else {
        panic!("scene_set gives JSON");
    };
    assert_eq!(scene["tempo"], 128.0);
    assert_eq!(scene["signature"], "3/4");
    assert_eq!(scene["bars"], 4);
    assert_eq!(scene["bars_auto"], true);
    for (bars, length, auto) in [(8, 8, false), (0, 4, true)] {
        let args = json!({ "scene": 1, "bars": bars });
        let Answer::Json(scene) = call(&mut agent, &mut c, "scene_set", args) else {
            panic!("scene_set gives JSON");
        };
        assert_eq!(
            (&scene["bars"], &scene["bars_auto"]),
            (&json!(length), &json!(auto))
        );
    }
    let Answer::Json(info) = call(&mut agent, &mut c, "project_info", json!({})) else {
        panic!("project_info gives JSON");
    };
    assert_eq!(info["scenes"][0]["tempo"], 128.0);
    let args = json!({ "scene": 1, "repeats": 3 });
    let Answer::Json(scene) = call(&mut agent, &mut c, "scene_set", args) else {
        panic!("scene_set gives JSON");
    };
    assert_eq!(scene["repeats"], 3);
    let answer = call(
        &mut agent,
        &mut c,
        "scene_set",
        json!({ "scene": 9, "tempo": 90.0 }),
    );
    assert!(matches!(answer, Answer::Error(_)), "{answer:?}");

    call(
        &mut agent,
        &mut c,
        "track_add",
        json!({ "kind": "midi", "instrument": "sampler" }),
    );
    let track = c.project().tracks()[0].id;
    let buffer = sounder_core::buffer::AudioBuffer::new(48_000, vec![vec![0.0; 96_000]]);
    c.set_sample_for_test(
        track,
        0,
        sounder_model::SamplerSample::new(Arc::new(buffer), Some("/x/pad_90.wav".into())),
    );
    let args = json!({ "track": track.0, "on": true });
    let answer = call(&mut agent, &mut c, "sampler_warp", args);
    let Answer::Json(warp) = answer else {
        panic!("sampler_warp gives JSON: {answer:?}");
    };
    assert_eq!(warp["warp"]["bpm"], 90.0, "the tempo of the name: {warp}");
    let args = json!({ "track": track.0, "bpm": 100.0, "mode": "beats" });
    let Answer::Json(warp) = call(&mut agent, &mut c, "sampler_warp", args) else {
        panic!("sampler_warp gives JSON");
    };
    assert_eq!(warp["warp"], json!({ "bpm": 100.0, "mode": "Beats" }));
    let args = json!({ "track": track.0, "on": false });
    let Answer::Json(warp) = call(&mut agent, &mut c, "sampler_warp", args) else {
        panic!("sampler_warp gives JSON");
    };
    assert_eq!(warp["warp"], Value::Null);

    // The envelopes of a timeline clip: the owner `TRACK:cCLIP`.
    call(
        &mut agent,
        &mut c,
        "clip_create",
        json!({ "track": track.0, "bar": 1 }),
    );
    let clip = c.project().tracks()[0].clips[0].id;
    let owner = format!("{}:c{}", track.0, clip.0);
    let args = json!({
        "owner": owner,
        "target": "volume",
        "points": [{ "beat": 0.0, "value": 0.0 }, { "beat": 4.0, "value": 1.0 }],
    });
    let answer = call(&mut agent, &mut c, "automation_write", args);
    assert!(matches!(answer, Answer::Json(_)), "{answer:?}");
    let clip = &c.project().tracks()[0].clips[0];
    assert_eq!(clip.envelopes.len(), 1);
    assert_eq!(clip.envelopes[0].envelope.points().len(), 2);
}

#[test]
fn clip_refs_need_one_form() {
    let mut c = crate::controller::offline_controller();
    let track = c
        .add_track(crate::controller::NewTrack::Midi(None), None)
        .unwrap();
    let other = c
        .add_track(crate::controller::NewTrack::Midi(None), None)
        .unwrap();
    let made = c.insert_timeline_midi_clip(track, 0.0, 3_840.0).unwrap();
    let c = &c;
    // A clip with its own track, as `project_info` shows them.
    assert_eq!(
        clip_ref(c, Some(made.0), Some(track.0), None),
        Ok(ClipRef::Timeline(made))
    );
    assert!(clip_ref(c, Some(made.0), Some(other.0), None).is_err());
    assert_eq!(
        clip_ref(c, Some(3), None, None),
        Ok(ClipRef::Timeline(ClipId(3)))
    );
    assert_eq!(
        clip_ref(c, None, Some(2), Some(1)),
        Ok(ClipRef::Slot(TrackId(2), 0))
    );
    assert!(clip_ref(c, None, Some(2), Some(0)).is_err());
    assert!(clip_ref(c, Some(3), Some(2), Some(1)).is_err());
    assert!(clip_ref(c, None, None, None).is_err());
}

#[test]
fn notes_check_their_values() {
    let good = NoteArgs {
        pitch: 60,
        start: 1.5,
        length: 0.5,
        velocity: None,
        chance: Some(50),
        muted: None,
        pitch_offset: Some(-7),
        pan_offset: None,
        decay_offset: Some(50),
    };
    let made = note(&good).unwrap();
    assert_eq!(made.start, 1.5 * f64::from(TICKS_PER_QUARTER));
    assert_eq!((made.velocity, made.chance), (100, 50));
    let offsets = made.offsets;
    assert_eq!((offsets.pitch, offsets.pan, offsets.decay), (-7, 0, 50));
    for bad in [
        NoteArgs {
            pitch: 128,
            ..good.clone()
        },
        NoteArgs {
            velocity: Some(0),
            ..good.clone()
        },
        NoteArgs {
            length: 0.0,
            ..good.clone()
        },
        NoteArgs {
            start: -1.0,
            ..good.clone()
        },
        NoteArgs {
            chance: Some(0),
            ..good.clone()
        },
        NoteArgs {
            pitch_offset: Some(25),
            ..good.clone()
        },
    ] {
        assert!(note(&bad).is_err(), "{bad:?}");
    }
}

/// Make a MIDI track with a one-bar timeline clip. Give the track and the clip input.
fn midi_clip(agent: &mut Agent, c: &mut Controller) -> (u32, Value) {
    let Answer::Json(track) = call(agent, c, "track_add", json!({ "kind": "midi" })) else {
        panic!("track_add failed");
    };
    let track = track["track"].as_u64().unwrap() as u32;
    let answer = call(
        agent,
        c,
        "clip_create",
        json!({ "track": track, "bar": 1, "bars": 1 }),
    );
    let Answer::Json(mut clip) = answer else {
        panic!("clip_create failed: {answer:?}");
    };
    assert!(clip["clip"].is_u64(), "{clip}");
    // The clip reference is the input of the next tools.
    clip.as_object_mut().map(|m| m.remove("summary"));
    (track, clip)
}

#[test]
fn typed_tools_generate_and_transform_notes() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    let (_, slot) = midi_clip(&mut agent, &mut c);
    let answer = call(
        &mut agent,
        &mut c,
        "scale_set",
        json!({ "root": "A", "scale": "minor" }),
    );
    assert_eq!(answer, Answer::Json(json!("Project scale: A minor.")));
    let mut args = slot.clone();
    args["generate"] = json!({ "kind": "euclid", "steps": 16, "pulses": 5, "pitch": 36 });
    let made = call(&mut agent, &mut c, "notes_generate", args);
    let Answer::Json(made) = made else {
        panic!("notes_generate failed: {made:?}");
    };
    assert_eq!(made["new_notes"].as_array().unwrap().len(), 5);
    let mut args = slot.clone();
    args["transform"] = json!({ "kind": "velocity_ramp", "from": 20, "to": 120 });
    args["indices"] = json!([0, 4]);
    let Answer::Json(changed) = call(&mut agent, &mut c, "notes_transform", args) else {
        panic!("notes_transform failed");
    };
    let velocities: Vec<u64> = changed["changed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["velocity"].as_u64().unwrap())
        .collect();
    assert_eq!(velocities, [20, 120]);
    // Each tool call is one undo step, and the log line can undo it.
    let mark = agent.log().last().unwrap().undo_mark.unwrap();
    assert_eq!(c.history_steps_to(mark), Some(1));
}

#[test]
fn typed_tools_check_their_values() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    let (track, clip) = midi_clip(&mut agent, &mut c);
    for (tool, extra) in [
        (
            "notes_transform",
            json!({ "transform": { "kind": "chop", "parts": 1 } }),
        ),
        (
            "notes_transform",
            json!({ "transform": { "kind": "stretch", "factor": 100.0 } }),
        ),
        (
            "notes_transform",
            json!({ "indices": [9], "transform": { "kind": "invert" } }),
        ),
        (
            "notes_generate",
            json!({ "generate": { "kind": "euclid", "steps": 4, "pulses": 9, "pitch": 36 } }),
        ),
        (
            "notes_generate",
            json!({ "generate": { "kind": "chords", "degrees": [] } }),
        ),
        (
            "notes_generate",
            json!({ "generate": { "kind": "melody", "low": 70, "high": 60 } }),
        ),
    ] {
        let mut args = clip.clone();
        for (key, value) in extra.as_object().unwrap() {
            args[key] = value.clone();
        }
        let answer = call(&mut agent, &mut c, tool, args.clone());
        assert!(
            matches!(answer, Answer::Error(_)),
            "{tool} {args}: {answer:?}"
        );
    }
    let answer = call(&mut agent, &mut c, "scale_set", json!({ "root": "C" }));
    assert!(matches!(answer, Answer::Error(_)), "{answer:?}");
    let answer = call(&mut agent, &mut c, "track_input", json!({ "track": track }));
    assert!(matches!(answer, Answer::Error(_)), "{answer:?}");
}
