//! Window tests of a Sounder Patch in a chain of an instrument rack.

use sounder_engine::DeviceId;
use sounder_model::{RackOwner, TrackId};
use sounder_plugin::Owner;

use super::*;
use crate::controller::{InstrumentChoice, NewTrack, PatchOwner};

type Window = Harness<'static, SounderApp>;

/// Show the device panel of a new track with an instrument rack in a high window.
fn rack_window() -> (Window, TrackId) {
    let mut controller = offline_controller();
    controller.stop_autosave();
    let rack = NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Rack)));
    let track = controller.add_track(rack, None).unwrap();
    let mut saved = crate::settings::Settings::default();
    whats_new_title().clone_into(&mut saved.whats_new_seen);
    saved.device_panel_height = 1_000.0;
    // The number fields of the zones have no names for screen readers.
    let builder = Harness::builder()
        .with_size(egui::vec2(1_900.0, 1_400.0))
        .with_accessibility_check(false);
    let mut harness = build_window(builder, controller, saved, View::Session);
    harness
        .state_mut()
        .devices
        .show_channel(sounder_engine::ChannelTarget::Track(track));
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(&mut harness, 4);
    (harness, track)
}

/// Give the ID of the patch in the first chain of the rack of `track`.
fn patch_id(harness: &Window, track: TrackId) -> Option<DeviceId> {
    let rack = controller(harness).project();
    rack.rack(RackOwner::Instrument(track))?.chain_patch_id(0)
}

/// Put a Sounder Patch into the first chain with the menu of the chain.
fn add_patch(harness: &mut Window, track: TrackId) -> DeviceId {
    // The browser has a "Sounder Patch" too.
    for label in ["Instrument", "Sounder Patch"] {
        let panel = harness.state().layout_rects.1;
        let all = rects_of(harness, label);
        let item = all.into_iter().rfind(|r| r.left() > panel.left());
        click_at(harness, item.expect(label).center(), Modifiers::NONE);
        frames(harness, 2);
    }
    frames(harness, 4);
    patch_id(harness, track).expect("the chain has a Sounder Patch")
}

/// The menu of a chain puts a Sounder Patch into it. The chain shows its
/// presets and its editor, a drag on a knob changes its value, and the patch
/// opens as a tab and in a large window.
#[test]
fn a_chain_shows_and_edits_a_patch() {
    let (mut harness, track) = rack_window();
    let id = add_patch(&mut harness, track);
    let owner = PatchOwner::Device(id);
    assert!(!rects_of(&harness, "Save as…").is_empty());
    let before = controller(&harness)
        .device_param_values(id)
        .unwrap()
        .to_vec();
    let panel = harness.state().layout_rects.1;
    let knob = *rects_of(&harness, "Cutoff")
        .iter()
        .find(|r| panel.contains(r.center()))
        .expect("the panel of the patch shows its knob");
    drag(
        &mut harness,
        knob.center(),
        knob.center() - egui::vec2(0.0, 30.0),
    );
    frames(&mut harness, 2);
    assert_ne!(
        controller(&harness).device_param_values(id).unwrap(),
        before
    );
    controller_mut(&mut harness).undo().unwrap();
    assert_eq!(
        controller(&harness).device_param_values(id).unwrap(),
        before
    );
    frames(&mut harness, 2);
    click_exact(&mut harness, "Mutate");
    frames(&mut harness, 2);
    assert_ne!(
        controller(&harness).device_param_values(id).unwrap(),
        before
    );
    click_exact(&mut harness, "Large");
    patch_editor::set_view(&harness.ctx, owner, patch_editor::View::Graph);
    frames(&mut harness, 4);
    assert_eq!(rects_of(&harness, patch_editor::GRAPH_LABEL).len(), 2);
    click_exact(&mut harness, "Large");
    frames(&mut harness, 2);
    // The title row of the detail area has a button with this name too.
    let large = rects_of(&harness, "Large")[0];
    let button = nearest_rect(&harness, "Open as a tab", large.center());
    click_at(&mut harness, button.center(), Modifiers::NONE);
    frames(&mut harness, 4);
    assert!(shows_tab(&harness));
    assert!(graph_is_wide(&harness));
    // Another instrument in the chain closes the tab.
    controller_mut(&mut harness)
        .set_chain_instrument(track, 0, Some(InstrumentKind::Synth))
        .unwrap();
    frames(&mut harness, 4);
    assert!(!shows_tab(&harness));
}

/// Tell if the window shows the name of the patch tab of the first chain.
fn shows_tab(harness: &Window) -> bool {
    let texts = texts_in(harness, harness.ctx.content_rect());
    texts
        .iter()
        .any(|(text, _)| text.ends_with("Chain 1 patch"))
}

/// Tell if a graph has the width of a tab.
fn graph_is_wide(harness: &Window) -> bool {
    let graphs = rects_of(harness, patch_editor::GRAPH_LABEL);
    graphs.iter().any(|r| r.width() > SIZE.x * 0.4)
}

/// The rows of the samples show for a patch in a chain, a file goes into the row
/// under the pointer, and "✕" removes it.
#[test]
fn a_chain_patch_takes_a_sample_on_its_row() {
    let folder = sounder_test_dir::TestDir::new("chain-patch-row");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("grain.wav");
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(&file, spec).unwrap();
    (0..4_800).for_each(|_| writer.write_sample(8_000_i16).unwrap());
    writer.finalize().unwrap();
    let (mut harness, track) = rack_window();
    let id = add_patch(&mut harness, track);
    let owner = PatchOwner::Device(id);
    let granular = sounder_patch::factory::all()
        .into_iter()
        .find(|p| crate::controller::chain_patch::read_slots(&p.graph)[0])
        .unwrap();
    controller_mut(&mut harness)
        .set_patch(owner, granular, "Granular")
        .unwrap();
    frames(&mut harness, 3);
    let row = rects_of(&harness, "Sample 1")[0];
    let at = patch_samples::slot_at(&harness.ctx, row.center());
    assert_eq!(at, Some((owner, 0)));
    let beside = row.center() - egui::vec2(0.0, 200.0);
    assert_eq!(patch_samples::slot_at(&harness.ctx, beside), None);
    let c = controller_mut(&mut harness);
    c.load_patch_sample(owner, 0, file).unwrap();
    assert!(c.wait_for_imports(WAIT_TIME));
    frames(&mut harness, 3);
    assert!(shows_text(&harness, "grain.wav"));
    let row = rects_of(&harness, "Sample 1")[0];
    let crosses = rects_of(&harness, "✕");
    let cross = crosses
        .iter()
        .find(|r| r.y_range().contains(row.center().y))
        .unwrap();
    click_at(&mut harness, cross.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(controller(&harness).patch_sample(owner, 0).is_none());
}

/// The panel of a patch in a chain shows no text over another text in each theme
/// and with a larger interface, and the title row keeps its places.
#[test]
fn the_chain_panel_has_no_text_over_text() {
    use crate::settings::Theme;
    for (theme, zoom) in [
        (Theme::Dark, 1.0),
        (Theme::Light, 1.25),
        (Theme::HighContrast, 1.0),
    ] {
        let (mut harness, track) = rack_window();
        settings::apply_theme(&harness.ctx, theme);
        harness.ctx.set_zoom_factor(zoom);
        frames(&mut harness, 4);
        let id = add_patch(&mut harness, track);
        for view in [patch_editor::View::Panel, patch_editor::View::Graph] {
            patch_editor::set_view(&harness.ctx, PatchOwner::Device(id), view);
            frames(&mut harness, 4);
            let panel = harness.state().layout_rects.1;
            let texts = texts_in(&harness, panel);
            assert_eq!(overlaps(&texts), [], "{theme:?} {zoom} {view:?}");
        }
        assert!(controller(&harness).preset_id(Owner::Chain(id)).is_some());
    }
}
