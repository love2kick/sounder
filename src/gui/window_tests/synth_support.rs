//! The synths of the tests and the rects, knobs and menus of their panels.

use super::*;

/// Add a track with a Synth v2 and show page `page` of its panel.
pub(super) fn synth2_page(
    harness: &mut Harness<'static, SounderApp>,
    page: usize,
) -> sounder_engine::TrackId {
    use crate::controller::{InstrumentChoice, NewTrack};
    let track = controller_mut(harness)
        .add_track(
            NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth2))),
            None,
        )
        .unwrap();
    harness
        .state_mut()
        .devices
        .show_channel(sounder_engine::ChannelTarget::Track(track));
    harness.state_mut().show_detail(DetailTab::Devices);
    synth_panel::set_page(&harness.ctx, track, page);
    frames(harness, 4);
    track
}

/// Give the parameter values of the instrument of `track`.
pub(super) fn instrument_values(
    harness: &Harness<'static, SounderApp>,
    track: sounder_engine::TrackId,
) -> Vec<f32> {
    controller(harness)
        .project()
        .track(track)
        .and_then(|t| t.instrument.as_ref())
        .map(|i| i.params.clone())
        .unwrap()
}

/// Add a track with a Sounder Patch whose patch is `patch`, show it in the
/// device panel in `view` and give its owner.
pub(super) fn patch_window(
    harness: &mut Harness<'static, SounderApp>,
    patch: sounder_patch::Patch,
    view: patch_editor::View,
) -> crate::controller::PatchOwner {
    use crate::controller::{InstrumentChoice, NewTrack, PatchOwner};
    let track = controller_mut(harness)
        .add_track(
            NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Patch))),
            None,
        )
        .unwrap();
    let owner = PatchOwner::Track(track);
    controller_mut(harness)
        .set_patch(owner, patch, "Test patch")
        .unwrap();
    harness
        .state_mut()
        .devices
        .show_channel(sounder_engine::ChannelTarget::Track(track));
    harness.state_mut().show_detail(DetailTab::Devices);
    patch_editor::set_view(&harness.ctx, owner, view);
    frames(harness, 4);
    owner
}

/// A small instrument patch: a voice, an oscillator and the output in a row.
pub(super) fn small_patch() -> sounder_patch::Patch {
    use sounder_patch::{ModuleKind, Patch, PatchKind};
    let mut patch = Patch::new(PatchKind::Instrument, "Small");
    for (n, kind) in [ModuleKind::VoiceIn, ModuleKind::Osc, ModuleKind::AudioOut]
        .into_iter()
        .enumerate()
    {
        let id = patch.graph.add(kind).unwrap();
        patch.graph.module_mut(id).unwrap().position = (20.0 + 190.0 * n as f32, 30.0);
    }
    patch
}

/// Give `controller` the plugin catalog with the Sounder synths only.
pub(super) fn add_synth_plugins(controller: &mut Controller) {
    crate::controller::register_builtin_synths();
    controller.set_plugin_catalog(sounder_plugin::catalog::scan(
        &[],
        &sounder_plugin::Scanner::InProcess,
        None,
        false,
    ));
}

/// Add a MIDI track with the Sounder synth plugin `id` and show its devices.
pub(super) fn plugin_track(harness: &mut Harness<'static, SounderApp>, id: &str) -> TrackId {
    use crate::controller::{InstrumentChoice, NewTrack};
    let track = {
        let controller = controller_mut(harness);
        add_synth_plugins(controller);
        controller
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Plugin(id.to_owned()))),
                None,
            )
            .unwrap()
    };
    harness
        .state_mut()
        .devices
        .show_channel(sounder_engine::ChannelTarget::Track(track));
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(harness, 4);
    track
}

/// Add a MIDI track with the built-in instrument `kind` and show its devices.
pub(super) fn builtin_track(
    harness: &mut Harness<'static, SounderApp>,
    kind: InstrumentKind,
) -> TrackId {
    use crate::controller::{InstrumentChoice, NewTrack};
    let track = controller_mut(harness)
        .add_track(NewTrack::Midi(Some(InstrumentChoice::Builtin(kind))), None)
        .unwrap();
    harness
        .state_mut()
        .devices
        .show_channel(sounder_engine::ChannelTarget::Track(track));
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(harness, 4);
    track
}

/// Give the step parameters of the instrument of `track` that have a step
/// menu in the device panel: (parameter index, menu rectangle), in the
/// order of the AccessKit tree. The label of a menu is `<name>: <value>`.
pub(super) fn step_menus(
    harness: &Harness<'static, SounderApp>,
    track: TrackId,
) -> Vec<(usize, Rect)> {
    let infos = {
        let project = controller(harness).project();
        let instrument = project.track(track).and_then(|t| t.instrument.as_ref());
        sounder_engine::instrument_model_params(instrument.unwrap())
    };
    let panel = harness.state().layout_rects.1;
    harness
        .query_all_by(|node| node.role() == egui::accesskit::Role::ComboBox)
        .filter_map(|node| {
            let label = node.accesskit_node().label()?;
            let index = infos.iter().position(|info| {
                !info.steps.is_empty() && label.starts_with(&format!("{}: ", info.name))
            })?;
            panel
                .contains_rect(node.rect())
                .then(|| (index, node.rect()))
        })
        .collect()
}

/// The synths of the drop-down tests: the built-in synths and the Sounder synth plugins.
pub(super) fn each_synth(
    harness: &mut Harness<'static, SounderApp>,
    mut check: impl FnMut(&mut Harness<'static, SounderApp>, TrackId, &str),
) {
    for kind in [InstrumentKind::Synth2, InstrumentKind::Synth] {
        let track = builtin_track(harness, kind);
        check(harness, track, &format!("{kind:?}"));
    }
    for id in [
        sounder_supernova::ID,
        sounder_mono::ID,
        sounder_fm6::ID,
        sounder_workstation::ID,
        sounder_sketch::ID,
        sounder_mdrc::ID,
    ] {
        let track = plugin_track(harness, id);
        check(harness, track, id);
    }
}

/// Give the rectangles of the knobs in the device panel.
pub(super) fn panel_knobs(harness: &Harness<'static, SounderApp>) -> Vec<Rect> {
    let panel = harness.state().layout_rects.1;
    harness
        .query_all_by(|node| node.role() == egui::accesskit::Role::Slider)
        .map(|node| node.rect())
        // The knobs, not the slider of "Mutate".
        .filter(|rect| panel.contains_rect(*rect) && rect.height() > 30.0)
        .collect()
}

/// Give the rectangle of the node with the label `label` and `role` in the device panel.
pub(super) fn panel_node(
    harness: &Harness<'static, SounderApp>,
    label: &str,
    role: egui::accesskit::Role,
) -> Option<Rect> {
    let panel = harness.state().layout_rects.1;
    harness
        .query_all_by(|node| node.role() == role && node.label().as_deref() == Some(label))
        .map(|node| node.rect())
        .find(|rect| panel.contains_rect(*rect))
}

/// Give the controls inside `area` as (role and label, rectangle), in the
/// order of the AccessKit tree. Texts are left out: their width follows
/// their text, but no control may move with it. The handles on the pictures of
/// a drum pad are left out too: their place is their value.
pub(super) fn control_rects(
    harness: &Harness<'static, SounderApp>,
    area: Rect,
) -> Vec<(String, Rect)> {
    use egui::accesskit::Role;
    harness
        .query_all_by(|node| !matches!(node.role(), Role::Label | Role::TextRun | Role::Window))
        .filter(|node| node.accesskit_node().bounding_box().is_some())
        .filter(|node| node.rect().is_positive() && area.contains_rect(node.rect()))
        .map(|node| {
            let label = node.accesskit_node().label().unwrap_or_default();
            (
                format!("{:?} '{label}'", node.accesskit_node().role()),
                node.rect(),
            )
        })
        .filter(|(name, _)| !name.ends_with(" handle'"))
        .collect()
}

/// Check that the controls in `area` have the rectangles of `before`
/// within 0.5 points.
pub(super) fn assert_same_rects(
    harness: &Harness<'static, SounderApp>,
    area: Rect,
    before: &[(String, Rect)],
    what: &str,
) {
    let after = control_rects(harness, area);
    assert_eq!(before.len(), after.len(), "{what}: the number of controls");
    let moved: Vec<String> = before
        .iter()
        .zip(&after)
        .filter(|((_, a), (_, b))| (a.min - b.min).length() > 0.5 || (a.max - b.max).length() > 0.5)
        .map(|((name, a), (_, b))| format!("{name}: {a:?} -> {b:?}"))
        .collect();
    assert!(moved.is_empty(), "{what}: {moved:#?}");
}

/// Give the horizontal sliders inside `area`, from the top.
pub(super) fn plain_sliders(harness: &Harness<'static, SounderApp>, area: Rect) -> Vec<Rect> {
    let mut sliders: Vec<Rect> = controls(harness)
        .into_iter()
        .filter(|(_, role, rect)| {
            *role == egui::Role::Slider
                && rect.width() > rect.height() * 1.3
                && area.contains_rect(*rect)
        })
        .map(|(_, _, rect)| rect)
        .collect();
    sliders.sort_by(|a, b| a.top().total_cmp(&b.top()));
    sliders
}

/// Drag from `from` by `up` points with `modifiers`.
pub(super) fn drag_up(
    harness: &mut Harness<'static, SounderApp>,
    from: Pos2,
    up: f32,
    modifiers: Modifiers,
) {
    let to = from - egui::vec2(0.0, up);
    play(harness, ui_driver::drag_events(from, to, modifiers));
    frames(harness, 2);
}

/// Give the label of the rows of the card that name its route.
pub(super) fn card_title(harness: &Harness<'static, SounderApp>, title: &str) -> bool {
    mod_card::card_rect(&harness.ctx).is_some_and(|card| {
        rects_of(harness, title)
            .iter()
            .any(|rect| card.contains_rect(*rect))
    })
}

/// Right-click at `pos`.
pub(super) fn right_click(harness: &mut Harness<'static, SounderApp>, pos: Pos2) {
    play(
        harness,
        ui_driver::click_events(pos, PointerButton::Secondary, Modifiers::NONE, 1),
    );
    frames(harness, 2);
}

/// Give the targets of the modulator `device` with their amounts.
pub(super) fn targets_of(
    harness: &Harness<'static, SounderApp>,
    device: sounder_model::DeviceId,
) -> Vec<(sounder_model::AutomationTarget, f32)> {
    let model = controller(harness).project().device(device).unwrap();
    let targets = model.modulation.iter();
    targets.map(|m| (m.target, m.amount)).collect()
}

/// Give the rectangle of the text `label` in the open modulation card.
pub(super) fn in_card(harness: &Harness<'static, SounderApp>, label: &str) -> Rect {
    let card = mod_card::card_rect(&harness.ctx).expect("a card is open");
    rects_of(harness, label)
        .into_iter()
        .find(|rect| card.expand(4.0).contains_rect(*rect))
        .unwrap_or_else(|| panic!("no {label} in the card"))
}
/// Give the rectangle of the cell of source `name` in the source rail of the Mod kit.
pub(super) fn rail_cell(harness: &Harness<'static, SounderApp>, name: &str) -> Option<Rect> {
    harness
        .query_all_by(|node| {
            node.role() == egui::Role::Button && node.label().as_deref() == Some(name)
        })
        .map(|node| node.rect())
        .find(|rect| rect.width() > 10.0 && rect.height() < 20.0)
}

/// Add a Supernova track, show its Filter page and give the track, the
/// rectangle of the Cutoff knob and of LFO 1 in the source rail.
pub(super) fn supernova_filter_page(
    harness: &mut Harness<'static, SounderApp>,
) -> (TrackId, Rect, Rect) {
    let track = plugin_track(harness, sounder_supernova::ID);
    synth_ui::set_plugin_page(&harness.ctx, track, 2);
    frames(harness, 3);
    let cutoff = rects_of(harness, "Cutoff")[0];
    let lfo = rail_cell(harness, "LFO 1").expect("the rail lists LFO 1");
    (track, cutoff, lfo)
}
