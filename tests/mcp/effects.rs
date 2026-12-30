//! The built-in effects.

use super::*;

/// A frozen reverb holds its sound without an end. A render still ends after
/// its tail time, and the held sound fades out in the last second (D241).
#[tokio::test]
async fn a_render_with_a_frozen_reverb_ends() {
    let home = home("frozen_reverb");
    let client = start(&home).await;
    let track = ok(&client, "track_add", json!({ "kind": "midi" })).await;
    let track = track["track"].as_u64().unwrap();
    let clip = ok(&client, "clip_create", json!({ "track": track, "bar": 1 })).await;
    let notes = notes(&[(60, 0.0, 2.0)]);
    let clip = json!({ "track": track, "clip": clip["clip"], "notes": notes });
    ok(&client, "notes_write", clip).await;
    let key = json!({ "key": "effect:reverb", "track": track });
    let added = ok(&client, "device_add", key).await;
    let device = added["new_devices"][0]["device"].clone();
    // The freeze starts while the note sounds.
    let points = json!([{ "beat": 0, "value": "Off" }, { "beat": 1.0, "value": "On" }]);
    let read = json!({ "device": device });
    let params = ok(&client, "params_read", read).await;
    let items = params.as_array().unwrap();
    let freeze = items.iter().find(|item| item["name"] == json!("Freeze"));
    let target = format!("d{device}:{}", freeze.unwrap()["param"]);
    let lane = json!({ "owner": track.to_string(), "target": target, "points": points });
    ok(&client, "automation_write", lane).await;
    let range = json!({ "range": "1-1", "tail_seconds": 6.0, "detail": true });
    let render = ok(&client, "render", range).await;
    assert_eq!(render["seconds"], json!(8.0), "{render}");
    // The sound holds up to the fade and is silent at the end of the file.
    let heard = &render["files"][0]["analysis"]["sound_end_seconds"];
    assert!((7.5..8.0).contains(&heard.as_f64().unwrap()), "{render}");
    let loudness = |bar: usize| {
        let bar = &render["detail"]["bars"][bar];
        bar["loudness_lufs"].as_f64().unwrap()
    };
    assert!((loudness(1) - loudness(2)).abs() < 1.0, "{render}");
    client.cancel().await.unwrap();
}

/// An agent shapes the impulse of a convolution reverb by the names of the
/// parameters. A shorter impulse gives a shorter tail in the render.
#[tokio::test]
async fn an_agent_shapes_the_impulse_of_a_convolution_reverb() {
    let home = home("impulse_shape");
    let client = start(&home).await;
    let track = ok(&client, "track_add", json!({ "kind": "midi" })).await;
    let track = track["track"].as_u64().unwrap();
    let clip = ok(&client, "clip_create", json!({ "track": track, "bar": 1 })).await;
    let notes = notes(&[(60, 0.0, 0.25)]);
    let clip = json!({ "track": track, "clip": clip["clip"], "notes": notes });
    ok(&client, "notes_write", clip).await;
    let key = json!({ "key": "effect:convolution", "track": track });
    let added = ok(&client, "device_add", key).await;
    let device = added["new_devices"][0]["device"].clone();
    let params = ok(&client, "params_read", json!({ "device": device })).await;
    let items = params.as_array().unwrap();
    let index = |name: &str| {
        let item = items.iter().find(|item| item["name"] == json!(name));
        item.unwrap_or_else(|| panic!("no {name}"))["param"].clone()
    };
    let (length, wet) = (index("Length"), index("Wet"));
    let range = json!({ "range": "1-1", "tail_seconds": 3.0 });
    let set = |param: &serde_json::Value, value: &str| json!({ "device": device, "param": param.to_string(), "value": value });
    ok(&client, "param_set", set(&wet, "100 %")).await;
    let mut ends = Vec::new();
    for value in ["100 %", "10 %"] {
        ok(&client, "param_set", set(&length, value)).await;
        let render = ok(&client, "render", range.clone()).await;
        let end = &render["files"][0]["analysis"]["sound_end_seconds"];
        ends.push(end.as_f64().unwrap());
    }
    assert!(ends[1] < ends[0] - 0.5, "{ends:?}");
    client.cancel().await.unwrap();
}

/// An agent sets the side-chain filter of a compressor by its name: with the low
/// cut the detector does not hear a bass note, so the note stays loud.
#[tokio::test]
async fn an_agent_keeps_the_bass_out_of_the_detector_of_a_compressor() {
    let home = home("side_chain_filter");
    let client = start(&home).await;
    let track = ok(&client, "track_add", json!({ "kind": "midi" })).await;
    let track = track["track"].as_u64().unwrap();
    let clip = ok(&client, "clip_create", json!({ "track": track, "bar": 1 })).await;
    let notes = notes(&[(28, 0.0, 4.0)]);
    let clip = json!({ "track": track, "clip": clip["clip"], "notes": notes });
    ok(&client, "notes_write", clip).await;
    let key = json!({ "key": "effect:compressor", "track": track });
    let added = ok(&client, "device_add", key).await;
    let device = added["new_devices"][0]["device"].clone();
    let params = ok(&client, "params_read", json!({ "device": device })).await;
    let items = params.as_array().unwrap();
    let index = |name: &str| {
        let item = items.iter().find(|item| item["name"] == json!(name));
        item.unwrap_or_else(|| panic!("no {name}"))["param"].clone()
    };
    let set = |name: &str, value: &str| json!({ "device": device, "param": index(name).to_string(), "value": value });
    for (name, value) in [
        ("Threshold", "-50 dB"),
        ("Ratio", "20"),
        ("Detector", "RMS"),
        ("Auto release", "On"),
    ] {
        ok(&client, "param_set", set(name, value)).await;
    }
    let mut levels = Vec::new();
    for value in ["20 Hz", "2 kHz"] {
        ok(&client, "param_set", set("Side-chain low cut", value)).await;
        let render = ok(&client, "render", json!({ "range": "1-1" })).await;
        let level = &render["files"][0]["analysis"]["loudness_lufs"];
        levels.push(level.as_f64().unwrap_or_else(|| panic!("{render}")));
    }
    assert!(levels[1] > levels[0] + 6.0, "{levels:?}");
    client.cancel().await.unwrap();
}

/// An agent sets the side-chain low cut of a gate by its name: the detector does
/// not hear a bass note, so the gate stays closed.
#[tokio::test]
async fn an_agent_keeps_a_gate_closed_for_the_bass() {
    let home = home("gate_filter");
    let client = start(&home).await;
    let track = ok(&client, "track_add", json!({ "kind": "midi" })).await;
    let track = track["track"].as_u64().unwrap();
    let clip = ok(&client, "clip_create", json!({ "track": track, "bar": 1 })).await;
    let notes = notes(&[(28, 0.0, 4.0)]);
    let clip = json!({ "track": track, "clip": clip["clip"], "notes": notes });
    ok(&client, "notes_write", clip).await;
    let key = json!({ "key": "effect:gate", "track": track });
    let added = ok(&client, "device_add", key).await;
    let device = added["new_devices"][0]["device"].clone();
    let params = ok(&client, "params_read", json!({ "device": device })).await;
    let mut levels = Vec::new();
    for (name, value) in [("Range", "-20 dB"), ("Side-chain low cut", "2 kHz")] {
        let items = params.as_array().unwrap();
        let item = items.iter().find(|item| item["name"] == json!(name));
        let index = item.unwrap_or_else(|| panic!("no {name}"))["param"].to_string();
        let set = json!({ "device": device, "param": index, "value": value });
        ok(&client, "param_set", set).await;
        let render = ok(&client, "render", json!({ "range": "1-1" })).await;
        let level = &render["files"][0]["analysis"]["loudness_lufs"];
        levels.push(level.as_f64().unwrap_or_else(|| panic!("{render}")));
    }
    assert!(levels[1] < levels[0] - 6.0, "{levels:?}");
    client.cancel().await.unwrap();
}

/// An agent sets the new functions of the saturator and of the redux by their
/// names and with the texts of the values.
#[tokio::test]
async fn an_agent_sets_the_tone_of_a_saturator_and_a_redux() {
    let home = home("saturator_redux");
    let client = start(&home).await;
    let track = ok(&client, "track_add", json!({ "kind": "midi" })).await;
    let track = track["track"].as_u64().unwrap();
    let clip = ok(&client, "clip_create", json!({ "track": track, "bar": 1 })).await;
    let notes = notes(&[(48, 0.0, 4.0)]);
    let clip = json!({ "track": track, "clip": clip["clip"], "notes": notes });
    ok(&client, "notes_write", clip).await;
    let loudness = async || {
        let render = ok(&client, "render", json!({ "range": "1-1" })).await;
        let level = &render["files"][0]["analysis"]["loudness_lufs"];
        level.as_f64().unwrap_or_else(|| panic!("{render}"))
    };
    for (key, changes) in [
        (
            "effect:saturator",
            &[
                ("Tone after", "-6 dB"),
                ("DC filter", "On"),
                ("Curve", "Free"),
                ("Curve at 100 %", "0 %"),
            ][..],
        ),
        (
            "effect:redux",
            &[("Dither", "50 %"), ("High cut after", "200 Hz")],
        ),
    ] {
        let add = json!({ "key": key, "track": track });
        let added = ok(&client, "device_add", add).await;
        let device = added["new_devices"][0]["device"].clone();
        let before = loudness().await;
        for (name, value) in changes {
            let params = ok(&client, "params_read", json!({ "device": device })).await;
            let items = params.as_array().unwrap();
            let item = items.iter().find(|item| item["name"] == json!(name));
            let index = item.unwrap_or_else(|| panic!("no {name}"))["param"].to_string();
            let set = json!({ "device": device, "param": index, "value": value });
            ok(&client, "param_set", set).await;
        }
        let after = loudness().await;
        assert!((after - before).abs() > 0.5, "{key}: {before} {after}");
    }
    client.cancel().await.unwrap();
}

/// Set a parameter of a device by its name to a value text. Give the item of the new value.
async fn set_by_name(client: &Client, device: &Value, name: &str, value: &str) -> String {
    let find = async || {
        let params = ok(client, "params_read", json!({ "device": device })).await;
        let items = params.as_array().expect("a list");
        let item = items.iter().find(|item| item["name"] == json!(name));
        item.unwrap_or_else(|| panic!("no {name}")).clone()
    };
    let index = find().await["param"].to_string();
    let set = json!({ "device": device, "param": index, "value": value });
    ok(client, "param_set", set).await;
    find().await.to_string()
}

/// An agent sets the new types, the slope and the drive of the two filters by their names and
/// with the texts of the values.
#[tokio::test]
async fn an_agent_sets_the_type_and_the_slope_of_the_filters() {
    let home = home("filters");
    let client = start(&home).await;
    let track = ok(&client, "track_add", json!({ "kind": "midi" })).await;
    let track = track["track"].as_u64().unwrap();
    let clip = ok(&client, "clip_create", json!({ "track": track, "bar": 1 })).await;
    let notes = notes(&[(48, 0.0, 4.0)]);
    let clip = json!({ "track": track, "clip": clip["clip"], "notes": notes });
    ok(&client, "notes_write", clip).await;
    let loudness = async || {
        let render = ok(&client, "render", json!({ "range": "1-1" })).await;
        let level = &render["files"][0]["analysis"]["loudness_lufs"];
        level.as_f64().unwrap_or_else(|| panic!("{render}"))
    };
    for key in ["effect:filter", "effect:autofilter"] {
        let add = json!({ "key": key, "track": track });
        let added = ok(&client, "device_add", add).await;
        let device = added["new_devices"][0]["device"].clone();
        for changes in [
            &[("Cutoff", "300 Hz"), ("Slope", "24 dB"), ("Drive", "12 dB")][..],
            &[("Type", "Vowel"), ("Resonance", "50 %")],
        ] {
            let before = loudness().await;
            for (name, value) in changes {
                set_by_name(&client, &device, name, value).await;
            }
            let after = loudness().await;
            assert!((after - before).abs() > 0.5, "{key}: {before} {after}");
        }
    }
    client.cancel().await.unwrap();
}

/// An agent sets the compression up of a band by the names of its parameters: a
/// quiet bass note gets louder.
#[tokio::test]
async fn an_agent_lifts_a_quiet_band_with_the_multiband_compressor() {
    let home = home("multiband_up");
    let client = start(&home).await;
    let track = ok(&client, "track_add", json!({ "kind": "midi" })).await;
    let track = track["track"].as_u64().unwrap();
    let clip = ok(&client, "clip_create", json!({ "track": track, "bar": 1 })).await;
    let notes = notes(&[(28, 0.0, 4.0)]);
    let clip = json!({ "track": track, "clip": clip["clip"], "notes": notes });
    ok(&client, "notes_write", clip).await;
    let add = |key: &str| json!({ "key": key, "track": track });
    // The gain of the first device makes the note quiet.
    let utility = ok(&client, "device_add", add("effect:utility")).await;
    let added = ok(&client, "device_add", add("effect:multiband")).await;
    let id = |added: &Value| added["new_devices"][0]["device"].clone();
    let (utility, device) = (id(&utility), id(&added));
    let mut levels = Vec::new();
    for (device, name, value) in [
        (&utility, "Gain", "-24 dB"),
        (&device, "Low up threshold", "-10 dB"),
        (&device, "Low threshold", "0 dB"),
        (&device, "Up floor", "-80 dB"),
        (&device, "Low up ratio", "8"),
        (&device, "Amount", "0 %"),
    ] {
        let params = ok(&client, "params_read", json!({ "device": device })).await;
        let items = params.as_array().unwrap();
        let item = items.iter().find(|item| item["name"] == json!(name));
        let index = item.unwrap_or_else(|| panic!("no {name}"))["param"].to_string();
        let set = json!({ "device": device, "param": index, "value": value });
        ok(&client, "param_set", set).await;
        let render = ok(&client, "render", json!({ "range": "1-1" })).await;
        let level = &render["files"][0]["analysis"]["loudness_lufs"];
        levels.push(level.as_f64().unwrap_or_else(|| panic!("{render}")));
    }
    assert!(levels[4] > levels[3] + 6.0, "{levels:?}");
    assert!((levels[5] - levels[3]).abs() < 0.5, "{levels:?}");
    client.cancel().await.unwrap();
}

/// An agent sets the new values of the grain delay, the filter delay, beat repeat, the time
/// shaper and the vocoder by their names, and hears them.
#[tokio::test]
async fn an_agent_sets_the_values_of_the_delays_and_the_time_effects() {
    let home = home("grain_and_filter_delay");
    let client = start(&home).await;
    let track = ok(&client, "track_add", json!({ "kind": "midi" })).await;
    let track = track["track"].as_u64().unwrap();
    let clip = ok(&client, "clip_create", json!({ "track": track, "bar": 1 })).await;
    let clip = json!({ "track": track, "clip": clip["clip"], "notes": notes(&[(48, 0.0, 4.0)]) });
    ok(&client, "notes_write", clip).await;
    let loudness = async || {
        let render = ok(&client, "render", json!({ "range": "1-1" })).await;
        let level = &render["files"][0]["analysis"]["loudness_lufs"];
        level.as_f64().unwrap_or_else(|| panic!("{render}"))
    };
    for (key, changes) in [
        (
            "effect:vocoder",
            &[
                ("Carrier", "Noise"),
                ("Bands", "32"),
                ("Formant", "7 st"),
                ("Consonants", "50 %"),
                ("Consonant type", "Voice"),
                ("Band gain 3", "-36 dB"),
                ("Gain", "36 dB"),
            ][..],
        ),
        (
            "effect:beatrepeat",
            &[
                ("Triplet", "On"),
                ("Variation", "50 %"),
                ("Filter", "Band-pass"),
                ("Filter freq", "1000 Hz"),
                ("Filter Q", "2"),
                ("Mode", "Gate"),
            ],
        ),
        (
            "effect:timeshaper",
            &[
                ("Point 1 line", "Smooth"),
                ("Repeats", "x2"),
                ("Volume curve", "On"),
                ("Volume points", "1"),
                ("Volume point 1 level", "25 %"),
            ],
        ),
        (
            "effect:graindelay",
            &[
                ("Grains", "8"),
                ("Random pitch", "7 st"),
                ("Reverse", "50 %"),
                ("Spread", "100 %"),
                ("Mix", "100 %"),
            ],
        ),
        (
            "effect:filterdelay",
            &[
                ("Line 1 type", "High-pass"),
                ("Line 1 freq", "12000 Hz"),
                ("Line 3 type", "High-pass"),
                ("Line 3 freq", "12000 Hz"),
                ("Line 3 Q", "4"),
                ("Dry", "0 %"),
            ],
        ),
    ] {
        let before = loudness().await;
        let add = json!({ "key": key, "track": track });
        let added = ok(&client, "device_add", add).await;
        for (name, value) in changes {
            let device = &added["new_devices"][0]["device"];
            let now = set_by_name(&client, device, name, value).await;
            let start = value.split(' ').next().unwrap().trim_end_matches("000");
            assert!(now.contains(start), "{name}: {now}");
        }
        let after = loudness().await;
        assert!((before - after).abs() > 1.0, "{key}: {before} {after}");
    }
    client.cancel().await.unwrap();
}

/// An agent sets the new values of the chorus, the phaser and the auto pan by their names, also
/// the points of the drawn shape.
#[tokio::test]
async fn an_agent_draws_the_shape_of_an_auto_pan() {
    let home = home("lfo_effects");
    let client = start(&home).await;
    let track = ok(&client, "track_add", json!({ "kind": "midi" })).await;
    let track = track["track"].as_u64().unwrap();
    let clip = ok(&client, "clip_create", json!({ "track": track, "bar": 1 })).await;
    let clip = json!({ "track": track, "clip": clip["clip"], "notes": notes(&[(48, 0.0, 4.0)]) });
    ok(&client, "notes_write", clip).await;
    for (key, changes) in [
        (
            "effect:chorus",
            &[("Voices", "8"), ("Shape", "Triangle"), ("Spread", "200 %")][..],
        ),
        ("effect:phaser", &[("Shape", "Square")]),
    ] {
        let add = json!({ "key": key, "track": track });
        let added = ok(&client, "device_add", add).await;
        for (name, value) in changes {
            let device = &added["new_devices"][0]["device"];
            let now = set_by_name(&client, device, name, value).await;
            let number = value.trim_end_matches(" %");
            assert!(now.contains(number), "{name}: {now}");
        }
    }
    let loudness = async || {
        let render = ok(&client, "render", json!({ "range": "1-1" })).await;
        let level = &render["files"][0]["analysis"]["loudness_lufs"];
        level.as_f64().unwrap_or_else(|| panic!("{render}"))
    };
    let before = loudness().await;
    let add = json!({ "key": "effect:autopan", "track": track });
    let added = ok(&client, "device_add", add).await;
    // One point is a constant level of 25 %: -12 dB.
    for (name, value) in [
        ("Shape", "Drawn"),
        ("Points", "1"),
        ("Point 1 level", "25 %"),
        ("Line", "Smooth"),
        ("Soften", "10 ms"),
    ] {
        let device = &added["new_devices"][0]["device"];
        set_by_name(&client, device, name, value).await;
    }
    let fall = before - loudness().await;
    assert!((fall - 12.0).abs() < 1.5, "{fall}");
    client.cancel().await.unwrap();
}
