//! MIDI learn on the parameters of CLAP and VST3 plugins, in a rack and in the mixer.

use sounder_model::RackOwner;
use sounder_plugin::Scanner;
use sounder_test_dir::WithDir;
use sounder_test_plugins::{GAIN_ID, VST3_GAIN_CID};

use super::settings_tabs::{add_clap, add_vst3, test_dir, wait_scan};
use super::walk::walk_area;
use super::*;
use crate::controller::LearnTarget;

/// Open a large window that knows the test plugins.
fn window_with_plugins(name: &str) -> WithDir<Window> {
    let dir = test_dir(name);
    add_clap(&dir);
    add_vst3(&dir);
    let mut harness = walk::large_window();
    let c = controller_mut(&mut harness);
    c.set_plugin_scan_source(vec![dir.to_path_buf()], Scanner::InProcess);
    c.start_plugin_scan(false);
    wait_scan(&mut harness);
    WithDir::new(harness, dir)
}

/// The box of a plugin and its window with all parameters have MIDI learn at each parameter.
#[test]
fn each_parameter_of_a_plugin_has_midi_learn() {
    let mut harness = window_with_plugins("midi-learn-plugins");
    for plugin in [GAIN_ID, VST3_GAIN_CID] {
        let c = controller_mut(&mut harness);
        let track = c.add_track(NewTrack::Audio, None).unwrap();
        let target = ChannelTarget::Track(track);
        let choice = DeviceChoice::Plugin(plugin.into());
        let id = c.insert_device(target, None, &choice).unwrap();
        drop(c.compile_graph(48_000));
        harness.state_mut().devices.select_device(target, id);
        frames(&mut harness, 6);
        let (missing, found) = walk(&mut harness, "Plugin");
        assert_none(&missing);
        assert!(found.contains(&LearnTarget::Device(id, 0)), "{found:?}");
        let owner = sounder_plugin::Owner::Device(id);
        harness.state_mut().plugin_params.open(owner);
        frames(&mut harness, 4);
        let sliders = harness
            .query_all_by(|node| node.raw_bounds().is_some() && node.role() == egui::Role::Slider);
        let window = harness
            .ctx
            .memory(|m| m.area_rect(egui::Id::unique("plugin parameters")));
        let window = window.unwrap();
        let rows: Vec<Rect> = sliders
            .map(|node| node.rect())
            .filter(|rect| window.contains_rect(*rect))
            .collect();
        assert!(!rows.is_empty());
        for row in rows {
            let (missing, found) = walk_area(&mut harness, "Plugin", row.expand(1.0));
            assert_none(&missing);
            // The slider and the area over it for the drag have one menu.
            let is_own =
                |target: &LearnTarget| matches!(target, LearnTarget::Device(of, _) if *of == id);
            assert!(!found.is_empty() && found.iter().all(is_own), "{found:?}");
        }
        harness.state_mut().plugin_params = Default::default();
    }
    drop(harness);
}

/// The controls of a synth in a rack chain connect to that synth.
#[test]
fn the_knobs_of_a_synth_in_a_rack_have_midi_learn() {
    let mut harness = walk::large_window();
    let track = builtin_track(&mut harness, InstrumentKind::Rack);
    let c = controller_mut(&mut harness);
    c.set_chain_instrument(track, 0, Some(InstrumentKind::Synth))
        .unwrap();
    let rack = c.project().rack(RackOwner::Instrument(track)).unwrap();
    let id = rack.chains[0].instrument.as_ref().unwrap().id.unwrap();
    frames(&mut harness, 6);
    let (missing, found) = walk(&mut harness, "Rack");
    assert_none(&missing);
    let count = |is: &dyn Fn(&LearnTarget) -> bool| found.iter().filter(|t| is(t)).count();
    assert!(count(&|t| matches!(t, LearnTarget::Device(of, _) if *of == id)) > 10);
    assert!(
        count(&|t| *t == LearnTarget::Instrument(track, 0)) > 0,
        "the first macro"
    );
}

/// "M" and "S" of a pad and of a channel have the same names as other buttons: this test looks at
/// them alone.
#[test]
fn the_mute_and_the_solo_of_a_pad_have_midi_learn() {
    use sounder_dsp::drums::{mute_param, solo_param};
    let mut harness = walk::large_window();
    let track = builtin_track(&mut harness, InstrumentKind::Drums);
    let mut found = Vec::new();
    for text in ["M", "S"] {
        for rect in rects_of(&harness, text) {
            right_click(&mut harness, rect.center());
            if labels_with(&harness, "MIDI learn").is_empty() {
                press_key(&mut harness, Key::Escape, Modifiers::NONE);
                continue;
            }
            click_exact(&mut harness, "MIDI learn");
            frames(&mut harness, 1);
            found.extend(controller(&harness).learn_waiting());
            controller_mut(&mut harness).cancel_learn();
        }
    }
    for index in [mute_param(0), solo_param(0)] {
        assert!(found.contains(&LearnTarget::Instrument(track, index)));
    }
}

#[test]
fn the_mixer_has_midi_learn() {
    let mut harness = window_with(|s| {
        s.show_browser = false;
        s.mixer_routing = true;
    });
    harness.set_size(Vec2::new(2000.0, 1400.0));
    let c = controller_mut(&mut harness);
    let track = c.add_track(NewTrack::Audio, None).unwrap();
    let ret = c.add_return("");
    c.set_crossfade(track, sounder_model::Crossfade::A).unwrap();
    harness.state_mut().set_detail_hidden(true);
    harness.state_mut().view = View::Mixer;
    frames(&mut harness, 6);
    let area = harness.state().layout_rects.0;
    let channel = ChannelTarget::Track(track);
    let (_, mut found) = walk_area(&mut harness, "Mixer", area);
    // The exceptions have the names of the panels: the buttons by hand.
    for text in ["M", "S"] {
        for rect in rects_of(&harness, text) {
            right_click(&mut harness, rect.center());
            if !labels_with(&harness, "MIDI learn").is_empty() {
                click_exact(&mut harness, "MIDI learn");
                frames(&mut harness, 1);
            }
            found.extend(controller(&harness).learn_waiting());
            controller_mut(&mut harness).cancel_learn();
            press_key(&mut harness, Key::Escape, Modifiers::NONE);
        }
    }
    for target in [
        LearnTarget::Volume(channel),
        LearnTarget::Pan(channel),
        LearnTarget::Mute(channel),
        LearnTarget::Solo(channel),
        LearnTarget::Send(track, ret),
        LearnTarget::Volume(ChannelTarget::Master),
        LearnTarget::Volume(ChannelTarget::Return(ret)),
        LearnTarget::Crossfader,
    ] {
        assert!(found.contains(&target), "{target:?}");
    }
}
