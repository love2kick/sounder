//! Tracks, groups, drum pads and the lists of the project.

use super::*;
use crate::mcp::tools::project_info::project_info;
use std::path::Path;

#[test]
fn project_info_names_a_group_track_a_group() {
    // D114: a group track had `kind: "audio"`.
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    call(&mut agent, &mut c, "track_add", json!({ "kind": "audio" }));
    call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }));
    let group = c.group_tracks(&[TrackId(1), TrackId(2)]).unwrap();
    let Answer::Json(info) = call(&mut agent, &mut c, "project_info", json!({})) else {
        panic!("project_info gives JSON");
    };
    let info = info.get("result").unwrap_or(&info);
    let kind = |id: TrackId| {
        info["tracks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["track"] == id.0)
            .map(|t| t["kind"].clone())
    };
    assert_eq!(kind(group), Some(json!("group")), "{info}");
    assert_eq!(kind(TrackId(1)), Some(json!("audio")));
    assert_eq!(kind(TrackId(2)), Some(json!("midi")));
}

/// D-5: `track_set` with `pad` sets the mute and the solo of a drum pad,
/// `project_info` lists them, and one call is one undo step.
#[test]
fn track_set_mutes_and_solos_a_drum_pad() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    let args = json!({ "kind": "midi", "instrument": "drums" });
    call(&mut agent, &mut c, "track_add", args);
    let track = c.project().tracks().last().unwrap().id;
    let depth = c.history_depth();
    let args = json!({ "track": track.0, "pad": 3, "mute": true, "solo": true });
    json_of(call(&mut agent, &mut c, "track_set", args));
    assert_eq!(c.history_depth(), depth + 1);
    let project = json_of(call(&mut agent, &mut c, "project_info", json!({})));
    let info = project["tracks"].as_array().unwrap().last().unwrap();
    assert_eq!(info["muted_pads"], json!([3]), "{info}");
    assert_eq!(info["soloed_pads"], json!([3]));
    assert_eq!(info["mute"], json!(false), "the track plays");
    for wrong in [
        json!({ "track": track.0, "pad": 17, "mute": true }),
        json!({ "track": track.0, "pad": 0, "mute": true }),
        json!({ "track": track.0, "pad": 3 }),
        json!({ "track": track.0, "pad": 3, "mute": true, "pan": 0.5 }),
    ] {
        let answer = call(&mut agent, &mut c, "track_set", wrong.clone());
        assert!(matches!(answer, Answer::Error(_)), "{wrong}: {answer:?}");
    }
    // The parameter name works too.
    let args = json!({ "track": track.0, "param": "Pad 3 Mute", "value": "Off" });
    json_of(call(&mut agent, &mut c, "param_set", args));
    assert!(!c.pad_mutes(track).unwrap().muted[2]);
    c.clear_pad_mutes(track).unwrap();
    let project = json_of(call(&mut agent, &mut c, "project_info", json!({})));
    let info = project["tracks"].as_array().unwrap().last().unwrap();
    assert!(info.get("muted_pads").is_none());
}

#[test]
fn project_info_lists_the_control_surfaces() {
    let mut c = crate::controller::offline_controller();
    let _port = c.add_fake_surface(sounder_io::surface::Protocol::LaunchpadX);
    let info = project_info(&c);
    assert_eq!(info["surfaces"][0]["protocol"], "Launchpad X");
    assert_eq!(info["surfaces"][0]["first_track"], 1);
}

#[test]
fn project_info_lists_a_buffer_of_two_clips_one_time() {
    let mut c = crate::controller::offline_controller();
    let track = c
        .add_track(crate::controller::NewTrack::Audio, None)
        .unwrap();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("demo/audio/vocal_word_up.wav");
    for start in [0.0, 7_680.0] {
        c.add_clip_from_file(track, path.clone(), start).unwrap();
    }
    assert!(c.wait_for_imports(std::time::Duration::from_secs(20)));
    assert_eq!(c.project().track(track).unwrap().clips.len(), 2);
    let buffers = &project_info(&c)["audio_buffers"];
    assert_eq!(buffers["count"], 1, "{buffers}");
    assert_eq!(buffers["buffers"][0]["uses"], 2, "{buffers}");
    assert_eq!(buffers["buffers"][0]["file"], path.display().to_string());
}
