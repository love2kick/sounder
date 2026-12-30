//! The tools that check the sound and the music.

use super::*;

/// Phase 95: the audit names each part, and the summary answers for one track.
#[test]
fn mix_audit_tells_if_each_part_is_heard() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    two_bar_song(&mut agent, &mut c);
    let depth = c.history_depth();
    let audit = json_of(call(
        &mut agent,
        &mut c,
        "mix_audit",
        json!({ "range": "1-2", "track": 2 }),
    ));
    let parts = audit["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 2, "{audit}");
    let name = c.project().track(TrackId(2)).unwrap().name.clone();
    assert!(
        audit["summary"].as_str().unwrap().starts_with(&name),
        "{audit}"
    );
    for part in parts {
        assert!(part["audible_percent"].as_f64().unwrap() > 0.0, "{audit}");
        assert!(part["mark"].is_string(), "{audit}");
    }
    assert_eq!(c.history_depth(), depth);
}

/// Phase 96: the rhythm check finds the hits of a part on the beats.
#[test]
fn rhythm_check_times_the_hits_of_a_drum_part() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    two_bar_song(&mut agent, &mut c);
    let depth = c.history_depth();
    let none = call(
        &mut agent,
        &mut c,
        "rhythm_check",
        json!({ "range": "1-2" }),
    );
    assert!(
        matches!(&none, Answer::Error(m) if m.contains("`tracks`")),
        "{none:?}"
    );
    let Answer::Json(track) = call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }))
    else {
        panic!("track_add");
    };
    let Answer::Json(clip) = call(
        &mut agent,
        &mut c,
        "clip_create",
        json!({ "track": track["track"], "bar": 1, "bars": 2 }),
    ) else {
        panic!("clip_create");
    };
    let notes: Vec<Value> = (0..8)
        .map(|beat| json!({ "pitch": 48, "start": beat, "length": 0.1 }))
        .collect();
    call(
        &mut agent,
        &mut c,
        "notes_write",
        json!({ "clip": clip["clip"], "notes": notes }),
    );
    let check = json_of(call(
        &mut agent,
        &mut c,
        "rhythm_check",
        json!({ "range": "1-2", "tracks": [track["track"]] }),
    ));
    let part = &check["parts"][0];
    assert!(part["hits"].as_u64().unwrap() >= 7, "{check}");
    // The synth has an attack of a few ms: it is heard a little later.
    assert!(part["mean_ms"].as_f64().unwrap().abs() < 6.0, "{check}");
    assert!(part["punch_db"].is_number(), "{check}");
    let summary = check["summary"].as_str().unwrap();
    assert!(summary.starts_with("The beat is on the grid"), "{check}");
    // The same notes 30 ms (0.06 beats) late drag.
    let late: Vec<Value> = (0..8)
        .map(|beat| json!({ "pitch": 48, "start": f64::from(beat) + 0.06, "length": 0.1 }))
        .collect();
    call(
        &mut agent,
        &mut c,
        "notes_write",
        json!({ "clip": clip["clip"], "notes": late }),
    );
    let depth_now = c.history_depth();
    let check = json_of(call(
        &mut agent,
        &mut c,
        "rhythm_check",
        json!({ "range": "1-2", "tracks": [track["track"]] }),
    ));
    let mean = check["parts"][0]["mean_ms"].as_f64().unwrap();
    assert!((28.0..40.0).contains(&mean), "{check}");
    let summary = check["summary"].as_str().unwrap();
    assert!(summary.starts_with("The beat drags"), "{check}");
    assert_eq!(c.history_depth(), depth_now);
    assert!(depth_now > depth);
}

/// Phase 96: the repetition check names the changes and draws a picture.
#[test]
fn repetition_check_finds_the_changes_of_the_song() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    two_bar_song(&mut agent, &mut c);
    let depth = c.history_depth();
    let answer = call(
        &mut agent,
        &mut c,
        "repetition_check",
        json!({ "range": "1-4" }),
    );
    let Answer::Pictures(value, pictures) = answer else {
        panic!("{answer:?}");
    };
    let value = value.get("result").cloned().unwrap_or(value);
    assert_eq!(pictures.len(), 1);
    assert_eq!(value["novelty"].as_array().unwrap().len(), 4, "{value}");
    let moments = value["moments"].as_array().unwrap();
    let what: Vec<&str> = moments
        .iter()
        .flat_map(|m| m["what"].as_array().unwrap())
        .filter_map(Value::as_str)
        .collect();
    assert!(what.iter().any(|w| w.ends_with("comes in")), "{value}");
    assert!(what.iter().any(|w| w.ends_with("stops")), "{value}");
    assert!(
        value["table"].as_str().unwrap().lines().count() == 5,
        "{value}"
    );
    assert_eq!(c.history_depth(), depth);
}

#[test]
fn music_check_and_pattern_view_read_the_parts_of_the_song() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    two_bar_song(&mut agent, &mut c);
    let check = json_of(call(
        &mut agent,
        &mut c,
        "music_check",
        json!({ "range": "1-2" }),
    ));
    // A3 E4 A4 is an A chord without a third: the check names A as the root.
    let chord = check["bars"][0]["chord"].as_str().unwrap();
    assert!(chord.starts_with("A "), "{check}");
    assert_eq!(check["clashes"]["count"], 0, "{check}");
    // The audio of the synth plays the notes as written.
    let audio = &check["audio"];
    assert_eq!(audio["compared_bars"], 2, "{check}");
    assert_eq!(audio["differing_bars"], 0, "{check}");
    assert!(
        audio["bars"][0]["audio"]
            .as_str()
            .unwrap()
            .starts_with("A "),
        "{check}"
    );
    for part in audio["parts"].as_array().unwrap() {
        assert_eq!(part["shift_semitones"], 0, "{check}");
    }
    let notes_only = json_of(call(
        &mut agent,
        &mut c,
        "music_check",
        json!({ "range": "1-2", "audio": false }),
    ));
    assert!(notes_only.get("audio").is_none(), "{notes_only}");
    let view = json_of(call(
        &mut agent,
        &mut c,
        "pattern_view",
        json!({ "track": 1 }),
    ));
    let grid = view["grid"].as_str().unwrap();
    assert!(grid.contains("A4 |8"), "{grid}");
    assert_eq!(view["first_bar"], 1);
    let notes = json_of(call(&mut agent, &mut c, "notes_read", json!({ "clip": 1 })));
    assert!(notes["grid"].as_str().unwrap().contains("E4 |8"), "{notes}");
    let bad = call(
        &mut agent,
        &mut c,
        "pattern_view",
        json!({ "track": 1, "step": "1/5" }),
    );
    assert!(matches!(bad, Answer::Error(_)), "{bad:?}");
}

#[test]
fn sound_check_masking_and_presets_answer_without_a_change() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    two_bar_song(&mut agent, &mut c);
    let depth = c.history_depth();
    let check = json_of(call(
        &mut agent,
        &mut c,
        "sound_check",
        json!({ "track": 1, "range": "1-1" }),
    ));
    assert_eq!(check["drums"], false, "{check}");
    assert_eq!(check["notes"], 3, "{check}");
    let masking = json_of(call(
        &mut agent,
        &mut c,
        "masking",
        json!({ "range": "1-2" }),
    ));
    assert!(
        masking["shares"].as_array().unwrap().len() >= 2,
        "{masking}"
    );
    assert!(masking["summary"].is_string(), "{masking}");
    // A factory preset of the built-in synth: facts, a description and a preview.
    let key = agent
        .files
        .catalog(&c)
        .entries
        .iter()
        .find(|e| e.name == "Kick" && e.item.key().contains("builtin.synth2"))
        .map(|e| e.item.key())
        .unwrap();
    let info = json_of(call(
        &mut agent,
        &mut c,
        "preset_info",
        json!({ "preset": key }),
    ));
    assert_eq!(info["device"], "synth2", "{info}");
    assert!(info["changed_count"].as_u64().unwrap() > 3, "{info}");
    assert!(
        info["description"]
            .as_str()
            .unwrap()
            .contains("sharp attack"),
        "{info}"
    );
    let preview = json_of(call(
        &mut agent,
        &mut c,
        "preset_preview",
        json!({ "preset": key }),
    ));
    assert_eq!(preview["played"]["note"], "C2", "{preview}");
    let sound = &preview["sound"];
    assert!(sound["attack_ms"].as_f64().unwrap() <= 15.0, "{preview}");
    assert!(sound["sustain_db"].as_f64().unwrap() < -24.0, "{preview}");
    let effect = agent
        .files
        .catalog(&c)
        .entries
        .iter()
        .find(|e| e.item.key().contains("builtin.reverb"))
        .map(|e| e.item.key())
        .unwrap();
    let refused = call(
        &mut agent,
        &mut c,
        "preset_preview",
        json!({ "preset": effect }),
    );
    assert!(
        matches!(&refused, Answer::Error(m) if m.contains("preset_info")),
        "{refused:?}"
    );
    // Nothing of this changed the project of the person.
    assert_eq!(c.history_depth(), depth);
}

#[test]
fn reference_compare_gives_the_difference_and_two_curves() {
    let mut c = crate::controller::offline_controller();
    let dir = sounder_test_dir::TestDir::new("reference");
    let mut agent = Agent::new(Roots {
        allowed: vec![dir.to_path_buf()],
    });
    two_bar_song(&mut agent, &mut c);
    // The reference: the same song, 6 dB louder.
    let Answer::Json(first) = call(
        &mut agent,
        &mut c,
        "render",
        json!({ "range": "1-2", "tail_seconds": 0 }),
    ) else {
        panic!("render");
    };
    let file = std::path::PathBuf::from(first["files"][0]["file"].as_str().unwrap());
    let options = c.import_options(48_000);
    let buffer = super::super::super::analysis::read_file(&file, &options).unwrap();
    let reference = dir.join("reference.wav");
    let spec = hound::WavSpec {
        channels: buffer.channel_count() as u16,
        sample_rate: buffer.sample_rate(),
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut writer = hound::WavWriter::create(&reference, spec).unwrap();
    for i in 0..buffer.frames() {
        for ch in 0..buffer.channel_count() {
            writer
                .write_sample(buffer.channel(ch).unwrap()[i] * 2.0)
                .unwrap();
        }
    }
    writer.finalize().unwrap();
    let answer = call(
        &mut agent,
        &mut c,
        "reference_compare",
        json!({ "path": reference, "range": "1-2" }),
    );
    let Answer::Pictures(value, pictures) = answer else {
        panic!("{answer:?}");
    };
    assert_eq!(pictures.len(), 1);
    let loud = value["difference"]["loudness_lu"].as_f64().unwrap();
    assert!((loud + 6.0).abs() < 0.3, "{value}");
    for band in value["difference"]["bands_db"].as_array().unwrap() {
        assert!(band["db"].as_f64().unwrap().abs() < 0.5, "{value}");
    }
}

#[test]
fn timbre_compare_measures_a_track_and_a_preset_against_a_sample() {
    let mut c = crate::controller::offline_controller();
    let dir = sounder_test_dir::TestDir::new("timbre");
    let mut agent = Agent::new(Roots {
        allowed: vec![dir.to_path_buf()],
    });
    two_bar_song(&mut agent, &mut c);
    // The sample: the render of track 1 alone.
    let render = json_of(call(
        &mut agent,
        &mut c,
        "render",
        json!({ "range": "1-1", "track": 1, "tail_seconds": 0 }),
    ));
    let sample = dir.join("sample.wav");
    std::fs::copy(render["files"][0]["file"].as_str().unwrap(), &sample).unwrap();
    let depth = c.history_depth();
    let answer = call(
        &mut agent,
        &mut c,
        "timbre_compare",
        json!({ "path": sample, "track": 1, "range": "1-1" }),
    );
    let Answer::Pictures(same, pictures) = answer else {
        panic!("{answer:?}");
    };
    let same = same.get("result").cloned().unwrap_or(same);
    assert_eq!(pictures.len(), 1);
    assert!(
        same["difference"]["mfcc_distance"].as_f64().unwrap() < 1.0,
        "{same}"
    );
    assert!(
        same["words"].as_str().unwrap().contains("is close to"),
        "{same}"
    );
    // A kick preset against the chord of the synth: another sound.
    let key = agent
        .files
        .catalog(&c)
        .entries
        .iter()
        .find(|e| e.name == "Kick" && e.item.key().contains("builtin.synth2"))
        .map(|e| e.item.key())
        .unwrap();
    let kick = json_of(call(
        &mut agent,
        &mut c,
        "timbre_compare",
        json!({ "path": sample, "preset": key, "image": false }),
    ));
    assert_eq!(kick["subject"]["name"], "Kick", "{kick}");
    assert!(kick["words"].as_str().unwrap().contains("darker"), "{kick}");
    assert!(
        kick["difference"]["mfcc_distance"].as_f64().unwrap() > 8.0,
        "{kick}"
    );
    let both = call(
        &mut agent,
        &mut c,
        "timbre_compare",
        json!({ "path": sample, "preset": key, "track": 1 }),
    );
    assert!(matches!(both, Answer::Error(_)), "{both:?}");
    assert_eq!(c.history_depth(), depth);
}

#[test]
fn a_profile_of_references_in_an_allowed_folder_measures_the_song() {
    let mut c = crate::controller::offline_controller();
    let dir = sounder_test_dir::TestDir::new("profile");
    let mut agent = Agent::new(Roots {
        allowed: vec![dir.to_path_buf()],
    });
    two_bar_song(&mut agent, &mut c);
    // Three references: 4 quiet seconds, then 8 loud seconds with a hit on each beat.
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 48_000,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    for k in 0..3 {
        let mut writer = hound::WavWriter::create(dir.join(format!("ref{k}.wav")), spec).unwrap();
        for i in 0..12 * 48_000 {
            let t = f64::from(i) / 48_000.0;
            let gain = if t < 4.0 { 0.05 } else { 0.5 };
            let hit = (-(t % 0.5) * 30.0).exp() * (t * 7_919.0).sin().signum();
            let pad = 0.3 * (std::f64::consts::TAU * (220.0 + f64::from(k)) * t).sin();
            for _ in 0..2 {
                writer.write_sample((gain * (hit + pad)) as f32).unwrap();
            }
        }
        writer.finalize().unwrap();
    }
    let name = format!("test-{}", std::process::id());
    let build =
        |agent: &mut Agent, c: &mut Controller, args: Value| call(agent, c, "profile_build", args);
    let two = json!({ "name": name, "paths": [dir.join("ref0.wav"), dir.join("ref1.wav")] });
    let refused = build(&mut agent, &mut c, two);
    assert!(
        matches!(&refused, Answer::Error(m) if m.contains("3 to 10")),
        "{refused:?}"
    );
    let outside = json!({ "name": name, "paths": ["/etc/passwd", "/etc/hosts", "/etc/group"] });
    let refused = build(&mut agent, &mut c, outside);
    assert!(
        matches!(&refused, Answer::Error(m) if m.contains("does not let")),
        "{refused:?}"
    );
    // A file over the size limit of the analysis is refused before the work.
    let large = dir.join("large").join("big.wav");
    std::fs::create_dir_all(large.parent().unwrap()).unwrap();
    std::fs::File::create(&large)
        .unwrap()
        .set_len(super::super::super::analysis::MAX_FILE_BYTES + 1)
        .unwrap();
    let big = json!({ "name": name,
        "paths": [dir.join("ref0.wav"), dir.join("ref1.wav"), large] });
    let refused = build(&mut agent, &mut c, big);
    assert!(
        matches!(&refused, Answer::Error(m) if m.contains("too large")),
        "{refused:?}"
    );
    let built = json_of(build(
        &mut agent,
        &mut c,
        json!({ "name": name, "folder": &*dir }),
    ));
    assert_eq!(built["references"].as_array().unwrap().len(), 3, "{built}");
    let file = std::path::PathBuf::from(built["file"].as_str().unwrap());
    assert!(std::fs::metadata(&file).unwrap().len() < 32_000);
    assert!(built["table"].as_str().unwrap().contains("drop"), "{built}");
    let depth = c.history_depth();
    let answer = call(
        &mut agent,
        &mut c,
        "profile_compare",
        json!({ "profile": name }),
    );
    let Answer::Pictures(compared, pictures) = answer else {
        panic!("{answer:?}");
    };
    let compared = compared.get("result").cloned().unwrap_or(compared);
    assert_eq!(pictures.len(), 1);
    assert_eq!(compared["references"], 3, "{compared}");
    let differences = compared["differences"].as_array().unwrap();
    assert!(!differences.is_empty(), "{compared}");
    assert!(differences[0]["text"].is_string() && differences[0]["hint"].is_string());
    assert!(!compared["song"]["sections"].as_array().unwrap().is_empty());
    let unknown = call(
        &mut agent,
        &mut c,
        "profile_compare",
        json!({ "profile": "no such profile" }),
    );
    assert!(
        matches!(&unknown, Answer::Error(m) if m.contains(&name)),
        "{unknown:?}"
    );
    assert_eq!(c.history_depth(), depth);
    let _ = std::fs::remove_file(&file);
}

#[test]
fn the_song_map_names_the_tracks_of_each_bar_and_draws_them() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    two_bar_song(&mut agent, &mut c);
    let answer = call(
        &mut agent,
        &mut c,
        "arrangement_map",
        json!({ "range": "1-2" }),
    );
    let Answer::Pictures(map, pictures) = answer else {
        panic!("{answer:?}");
    };
    assert_eq!(pictures.len(), 1);
    let bars = map["bars"].as_array().unwrap();
    assert_eq!(bars.len(), 2, "{map}");
    let names = c
        .project()
        .tracks()
        .iter()
        .map(|t| t.name.clone())
        .collect::<Vec<_>>();
    assert_eq!(bars[0]["tracks"], json!([names[0]]), "{map}");
    assert_eq!(bars[1]["tracks"], json!([names[1]]), "{map}");
    assert_eq!(bars[0]["notes"], json!(3));
    assert!(bars[0]["loudness_lufs"].as_f64().unwrap() > -60.0, "{map}");
    assert!(map["table"].as_str().unwrap().lines().count() == 3, "{map}");
    // Phase 96: the second bar has other notes and another sound.
    assert!(bars[0]["novelty_percent"].is_null(), "{map}");
    assert!(bars[1]["novelty_percent"].as_f64().unwrap() > 40.0, "{map}");
}

/// Phase 94: `masking` never counts a track against its own group or
/// its own return track: the parts are the tracks inside the groups,
/// each with the sound of its sends in the return tracks.
#[test]
fn masking_parts_are_the_tracks_with_their_returns() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    two_bar_song(&mut agent, &mut c);
    let (a, b) = (c.project().tracks()[0].id, c.project().tracks()[1].id);
    let group = c.group_tracks(&[a, b]).unwrap();
    let reverb = c.add_return("Verb");
    c.set_send(a, reverb, 1.0, false).unwrap();
    let masking = json_of(call(
        &mut agent,
        &mut c,
        "masking",
        json!({ "range": "1-2" }),
    ));
    let parts: Vec<&str> = masking["shares"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|s| s["part"].as_str())
        .collect();
    let names = |id| c.project().track(id).unwrap().name.clone();
    assert!(parts.contains(&names(a).as_str()) && parts.contains(&names(b).as_str()));
    assert!(!parts.contains(&names(group).as_str()), "{masking}");
    assert!(!parts.contains(&"Verb"), "{masking}");
    for pair in masking["pairs"].as_array().unwrap() {
        let pair = pair["parts"].to_string();
        assert!(
            !pair.contains("Verb") && !pair.contains(&names(group)),
            "{pair}"
        );
    }
}

/// Add the track of a vocoder carrier to the song of [`two_bar_song`]: it plays in both bars, it
/// is muted, and the vocoder on `voice` takes it before the fader.
fn add_carrier(agent: &mut Agent, c: &mut Controller, voice: TrackId) -> TrackId {
    let track = json_of(call(agent, c, "track_add", json!({ "kind": "midi" })));
    let id = TrackId(u32::try_from(track["track"].as_u64().unwrap()).unwrap());
    c.rename_track(id, "Carrier").unwrap();
    let clip = json_of(call(
        agent,
        c,
        "clip_create",
        json!({ "track": id.0, "bar": 1, "bars": 2 }),
    ));
    let notes = json!([{ "pitch": 45, "start": 0, "length": 8 }]);
    let args = json!({ "clip": clip["clip"], "notes": notes });
    json_of(call(agent, c, "notes_write", args));
    let kind = crate::controller::DeviceChoice::Builtin(sounder_engine::DeviceKind::Vocoder);
    let target = sounder_engine::ChannelTarget::Track(voice);
    let vocoder = c.insert_device(target, None, &kind).unwrap();
    let side = sounder_model::Sidechain {
        track: id,
        tap: sounder_model::Tap::PostFx,
    };
    c.set_sidechain(vocoder, Some(side)).unwrap();
    json_of(call(
        agent,
        c,
        "track_set",
        json!({ "track": id.0, "mute": true }),
    ));
    id
}

/// D243: a mute track that only controls a vocoder gave its full sound to the audit.
#[test]
fn mix_audit_and_masking_do_not_judge_a_track_that_the_master_does_not_get() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    two_bar_song(&mut agent, &mut c);
    let voice = c.project().tracks()[0].id;
    c.rename_track(voice, "Voice").unwrap();
    let carrier = add_carrier(&mut agent, &mut c, voice);
    let mut audit = |c: &mut Controller, args| json_of(call(&mut agent, c, "mix_audit", args));
    let all = audit(&mut c, json!({ "range": "1-2" }));
    let parts = all["parts"].as_array().unwrap();
    assert!(parts.iter().all(|p| p["part"] != "Carrier"), "{all}");
    assert!(parts.iter().all(|p| p["masked_by"] != "Carrier"), "{all}");
    let reason = "only a side-chain source of Voice";
    assert_eq!(
        all["not_in_mix"],
        json!([{ "part": "Carrier", "reason": reason }])
    );
    let one = audit(&mut c, json!({ "range": "1-2", "track": carrier.0 }));
    let summary = one["summary"].as_str().unwrap();
    assert!(summary.contains(reason), "{one}");

    // With an open fader the carrier is a part again.
    c.set_channel(
        sounder_engine::ChannelTarget::Track(carrier),
        sounder_engine::ChannelParam::Mute(false),
    )
    .unwrap();
    let open = audit(&mut c, json!({ "range": "1-2" }));
    assert_eq!(open["not_in_mix"], json!([]), "{open}");
    let mut parts = open["parts"].as_array().unwrap().iter();
    let part = parts.find(|p| p["part"] == "Carrier").unwrap();
    assert!(part["audible_percent"].as_f64().unwrap() > 0.0, "{open}");
}

/// A muted kick is still the key of the side-chain check, but it masks nothing.
#[test]
fn masking_takes_the_hits_of_a_muted_kick_and_does_not_count_it_as_a_part() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    two_bar_song(&mut agent, &mut c);
    let voice = c.project().tracks()[0].id;
    let carrier = add_carrier(&mut agent, &mut c, voice);
    let mut masking = |args| json_of(call(&mut agent, &mut c, "masking", args));
    for args in [
        json!({ "range": "1-2" }),
        json!({ "range": "1-2", "kick_track": carrier.0 }),
    ] {
        let answer = masking(args);
        assert!(!answer["pairs"].to_string().contains("Carrier"), "{answer}");
    }
}
