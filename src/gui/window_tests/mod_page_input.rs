//! Real input on the pages of the synths where areas overlap: the points and the lines of the LFO
//! editor, the steps of a lane, the rows of the route list and of the matrix, the rings of slots
//! and routes on one knob, and the handle on the filter picture.

use egui::Role;
use sounder_dsp::synth2 as s2;
use sounder_modkit::lfo::LfoDef;
use sounder_modkit::{ModPatch, Route, Target};

use super::reverb_panel::{Window, depth, undo};
use super::*;
use crate::controller::mods::ModOwner;

/// The size of the editors of the Mod page.
const EDITOR: Vec2 = Vec2::new(320.0, 96.0);

/// The pages of Synth v2.
const FILTER_PAGE: usize = 2;
const MATRIX_PAGE: usize = 5;
const MOD_PAGE: usize = 8;

/// Open a window with a high device panel and page `page` of a Synth v2.
fn synth2(page: usize) -> (Window, TrackId) {
    let mut harness = window_with(|s| s.device_panel_height = crate::settings::PANEL_HEIGHTS[2].1);
    let track = synth2_page(&mut harness, page);
    (harness, track)
}

/// Change the Mod kit of `track`.
fn set_mods(harness: &mut Window, track: TrackId, change: impl FnOnce(&mut ModPatch)) {
    let mut patch = mods(harness, track);
    change(&mut patch);
    let owner = ModOwner::Track(track);
    controller_mut(harness).set_mods(owner, patch).unwrap();
    frames(harness, 3);
}

/// Give the Mod kit of `track`.
fn mods(harness: &Window, track: TrackId) -> ModPatch {
    let place = controller(harness).mods(ModOwner::Track(track)).unwrap();
    place.mods.into_owned()
}

/// Give the rectangle of the open editor of the Mod page.
fn editor(harness: &Window) -> Rect {
    let panel = harness.state().layout_rects.1;
    let found: Vec<Rect> = harness.ctx.viewport(|v| {
        let widgets = v.prev_pass.widgets.layers().flat_map(|(_, w)| w.iter());
        let rects = widgets.map(|w| w.rect);
        rects
            .filter(|r| (r.size() - EDITOR).length() < 0.5 && panel.contains_rect(*r))
            .collect()
    });
    *found.first().expect("the editor is in the panel")
}

/// Give the place of an LFO point (phase, value) in the editor `rect`.
fn at(rect: Rect, x: f32, y: f32) -> Pos2 {
    egui::pos2(
        rect.left() + x * rect.width(),
        rect.center().y - 0.5 * y * rect.height(),
    )
}

/// Drag slowly from `from` to `to` with `modifiers`, one point in each frame.
fn drag_with(harness: &mut Window, from: Pos2, to: Pos2, modifiers: Modifiers) {
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers,
    };
    let steps = ((to - from).length()).ceil();
    let mut events = VecDeque::from([
        vec![
            Event::ModifiersChanged(modifiers),
            Event::PointerMoved(from),
        ],
        vec![button(from, true)],
    ]);
    events.extend((1..=steps as usize).map(|n| {
        let at = from.lerp(to, n as f32 / steps);
        vec![Event::PointerMoved(at)]
    }));
    events.push_back(vec![button(to, false)]);
    events.push_back(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    play(harness, events);
    frames(harness, 2);
}

/// Give the controls with `role` in the device panel, from the top left: label and rectangle.
fn in_panel(harness: &Window, role: Role) -> Vec<(String, Rect)> {
    let panel = harness.state().layout_rects.1;
    let found = controls(harness).into_iter();
    let mut found: Vec<_> = found
        .filter(|(_, r, rect)| *r == role && panel.contains_rect(*rect))
        .map(|(label, _, rect)| (label, rect))
        .collect();
    found.sort_by(|(_, a), (_, b)| {
        let key = |r: &Rect| ((r.center().y / 8.0).round(), r.left());
        key(a).partial_cmp(&key(b)).unwrap()
    });
    found
}

/// Open the menu at `rect` and click its item `item`.
fn pick(harness: &mut Window, rect: Rect, item: &str) {
    click_at(harness, rect.center(), Modifiers::NONE);
    frames(harness, 3);
    // The list is over or under its menu. The rail has the same names.
    let items = rects_of(harness, item).into_iter();
    let found = items
        .filter(|r| rect.x_range().contains(r.left() + 4.0))
        .min_by(|a, b| {
            let far = |r: &Rect| (r.center().y - rect.center().y).abs();
            far(a).total_cmp(&far(b))
        });
    let found = found.unwrap_or_else(|| panic!("no item {item}"));
    click_at(harness, found.center(), Modifiers::NONE);
    frames(harness, 3);
}

/// A drag on a point moves this point and not the line below it. Alt+drag on a line sets its
/// curve, but on a point it moves the point.
#[test]
fn a_drag_in_the_lfo_editor_takes_the_point_before_the_line() {
    let (mut harness, track) = synth2(MOD_PAGE);
    set_mods(&mut harness, track, |m| m.lfos = vec![LfoDef::default()]);
    let points = |h: &Window| mods(h, track).lfos[0].points.clone();
    let old = points(&harness);
    let rect = editor(&harness);
    // The points go to the grid of 8 parts.
    let (from, to) = (at(rect, 0.25, 0.97), at(rect, 0.51, 0.48));
    drag_with(&mut harness, from, to, Modifiers::NONE);
    let new = points(&harness);
    assert_eq!((new[1].x, new[1].y), (0.5, 0.5));
    assert_eq!((new[0], new[2]), (old[0], old[2]));

    // The line from point 2 to point 3.
    let from = at(rect, 0.62, -0.2);
    let to = from - egui::vec2(0.0, 30.0);
    drag_with(&mut harness, from, to, Modifiers::NONE);
    assert_eq!(points(&harness), new, "a line needs Alt");
    drag_with(&mut harness, from, to, Modifiers::ALT);
    let bent = points(&harness);
    assert!(bent[1].curve > 0.3, "{bent:?}");
    assert_eq!((bent[1].x, bent[1].y), (0.5, 0.5));

    let (from, to) = (at(rect, 0.5, 0.5), at(rect, 0.37, 0.76));
    drag_with(&mut harness, from, to, Modifiers::ALT);
    let moved = points(&harness);
    assert_eq!((moved[1].x, moved[1].y), (0.375, 0.75));
    assert_eq!(moved[1].curve, bent[1].curve);
}

/// A double-click adds a point only beside the points, Shift+click makes a step and a right-click
/// removes a point.
#[test]
fn the_clicks_in_the_lfo_editor_change_the_points() {
    let (mut harness, track) = synth2(MOD_PAGE);
    set_mods(&mut harness, track, |m| m.lfos = vec![LfoDef::default()]);
    let points = |h: &Window| mods(h, track).lfos[0].points.clone();
    let rect = editor(&harness);
    super::space::double_click(&mut harness, at(rect, 0.75, -0.97));
    frames(&mut harness, 10);
    assert_eq!(points(&harness).len(), 3, "there is a point");
    super::space::double_click(&mut harness, at(rect, 0.5, 0.5));
    frames(&mut harness, 10);
    let added = points(&harness);
    assert_eq!(added.len(), 4);
    assert_eq!((added[2].x, added[2].y), (0.5, 0.5));

    click_at(&mut harness, at(rect, 0.5, 0.5), Modifiers::SHIFT);
    frames(&mut harness, 10);
    assert!(points(&harness)[2].step);
    right_click(&mut harness, at(rect, 0.6, 0.9));
    assert_eq!(points(&harness).len(), 4, "no point is here");
    right_click(&mut harness, at(rect, 0.25, 0.97));
    let left = points(&harness);
    assert_eq!(left.len(), 3);
    assert_eq!(left[1].x, 0.5);
}

/// A drag over the lane sets each step under the pointer. A right-click changes the glide of the
/// step and not its value.
#[test]
fn the_lane_editor_sets_steps_and_glides() {
    let (mut harness, track) = synth2(MOD_PAGE);
    click_label(&mut harness, "+ Lane");
    frames(&mut harness, 3);
    let steps = |h: &Window| mods(h, track).lanes[0].steps.clone();
    let count = steps(&harness).len() as f32;
    let rect = editor(&harness);
    let step = |n: usize, y: f32| at(rect, (n as f32 + 0.5) / count, y);
    drag_with(&mut harness, step(1, 0.5), step(3, 0.5), Modifiers::NONE);
    let new = steps(&harness);
    assert!(new[3].value > 0.4, "{new:?}");
    assert_eq!((new[0].value, new[4].value), (0.0, 0.0));
    right_click(&mut harness, step(3, -0.5));
    let glide = steps(&harness);
    assert!(glide[3].glide && !glide[2].glide);
    assert_eq!(glide[3].value, new[3].value);
}

/// Each control of a row of the route list changes the route of this row only.
#[test]
fn a_row_of_the_route_list_changes_its_own_route() {
    let (mut harness, track) = synth2(MOD_PAGE);
    let cutoff = (s2::FILTER1 + s2::CUTOFF) as u16;
    let first = Route::new(Source::Velocity, cutoff, 0.5);
    set_mods(&mut harness, track, |m| m.routes = vec![first]);
    click_label(&mut harness, "+ Route");
    frames(&mut harness, 3);
    let routes = |h: &Window| mods(h, track).routes;
    assert_eq!(routes(&harness).len(), 2);
    // The third parameter that a route can move: it is near the top of the menu.
    let target = {
        let place = controller(&harness).mods(ModOwner::Track(track)).unwrap();
        let mut targets = (0..place.infos.len()).filter(|i| place.kit.is_target(*i));
        let index = targets.nth(2).unwrap();
        (index as u16, place.infos[index].name)
    };
    let row = |h: &Window, role: Role, nth: usize| {
        let bins = in_panel(h, Role::Button);
        let bins: Vec<_> = bins.iter().filter(|(label, _)| label == "🗑").collect();
        let y = bins[1].1.center().y;
        let found = in_panel(h, role).into_iter();
        let mut found = found.filter(|(_, r)| (r.center().y - y).abs() < 8.0);
        found.nth(nth).expect("a control in the row").1
    };
    let menu = row(&harness, Role::ComboBox, 0);
    pick(&mut harness, menu, "LFO 2");
    assert_eq!(routes(&harness)[1].source, Source::Lfo(1));
    let menu = row(&harness, Role::ComboBox, 1);
    pick(&mut harness, menu, target.1);
    assert_eq!(routes(&harness)[1].target, Target::Param(target.0));
    let menu = row(&harness, Role::ComboBox, 2);
    pick(&mut harness, menu, "LFO 1");
    assert_eq!(routes(&harness)[1].aux, Source::Lfo(0));
    let both = row(&harness, Role::CheckBox, 0);
    let old = routes(&harness)[1].bipolar;
    click_at(&mut harness, both.center(), Modifiers::NONE);
    let on = row(&harness, Role::CheckBox, 1);
    click_at(&mut harness, on.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    let changed = routes(&harness)[1];
    assert!(changed.bipolar != old && !changed.on, "{changed:?}");
    assert_eq!(routes(&harness)[0], first, "the other row stays");
    let bins = in_panel(&harness, Role::Button);
    let bin = bins.iter().find(|(label, _)| label == "🗑").unwrap().1;
    click_at(&mut harness, bin.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(!routes(&harness).contains(&first), "the bin of row 1");
}

/// The matrix page adds a slot, changes its source, turns it off and clears it.
#[test]
fn a_row_of_the_matrix_changes_its_own_slot() {
    let (mut harness, track) = synth2(MATRIX_PAGE);
    let before = instrument_values(&harness, track);
    let slot = s2::free_slot(&before).unwrap();
    click_label(&mut harness, "+ Slot");
    frames(&mut harness, 3);
    let value = |h: &Window, field| instrument_values(h, track)[s2::slot_param(slot, field)];
    assert_eq!(value(&harness, s2::SOURCE), s2::SRC_LFO1 as f32);
    assert_eq!(value(&harness, s2::AMOUNT), 0.25);
    // The new slot is the last row.
    let last = |h: &Window, role, back: usize| {
        let found = in_panel(h, role);
        found[found.len() - back].1
    };
    let menu = last(&harness, Role::ComboBox, 2);
    pick(&mut harness, menu, s2::SOURCE_NAMES[s2::SRC_LFO1 + 1]);
    assert_eq!(value(&harness, s2::SOURCE), (s2::SRC_LFO1 + 1) as f32);
    let on = last(&harness, Role::CheckBox, 1);
    click_at(&mut harness, on.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(instrument_values(&harness, track)[s2::SLOT_ON1 + slot], 0.0);
    let slider = *plain_sliders(&harness, harness.state().layout_rects.1)
        .last()
        .unwrap();
    let to = slider.right_center() + egui::vec2(30.0, 0.0);
    drag(&mut harness, slider.center(), to);
    frames(&mut harness, 2);
    assert_eq!(value(&harness, s2::AMOUNT), 1.0);
    let mut buttons = in_panel(&harness, Role::Button).into_iter();
    let bin = buttons.rfind(|(label, _)| label == "🗑").unwrap().1;
    click_at(&mut harness, bin.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(value(&harness, s2::SOURCE), 0.0);
    let after = instrument_values(&harness, track);
    let others = |values: &[f32]| values[s2::MATRIX..s2::slot_param(slot, 0)].to_vec();
    assert_eq!(others(&after), others(&before), "the other slots stay");
}

/// A route of the kit and a slot of the matrix move one knob: the inner ring is the route and
/// opens its card. A click on it with an armed source opens the card and adds the route too.
#[test]
fn the_rings_of_a_route_and_a_slot_share_a_knob() {
    let (mut harness, track) = synth2(FILTER_PAGE);
    let index = s2::FILTER1 + s2::CUTOFF;
    let route = Route::new(Source::Velocity, index as u16, 0.5);
    set_mods(&mut harness, track, |m| m.routes = vec![route]);
    let slot = s2::free_slot(&instrument_values(&harness, track)).unwrap();
    let target = s2::target_step(index).unwrap() as f32;
    let changes = [
        (s2::slot_param(slot, s2::SOURCE), s2::SRC_LFO1 as f32),
        (s2::slot_param(slot, s2::TARGET), target),
        (s2::slot_param(slot, s2::AMOUNT), 0.4),
    ];
    controller_mut(&mut harness)
        .set_instrument_params(track, &changes)
        .unwrap();
    frames(&mut harness, 3);
    let cutoff = rects_of(&harness, "Cutoff")[0];
    let ring = (0..60)
        .map(|x| cutoff.center() + egui::vec2(x as f32 * 0.5 + 1.0, -3.0))
        .find(|pos| sounder_ui::knob::ring_at(cutoff, *pos, 1).is_some())
        .unwrap();
    click_at(&mut harness, ring, Modifiers::NONE);
    frames(&mut harness, 2);
    let title = format!("Velocity → {}", s2::PARAMS[index].name);
    assert!(card_title(&harness, &title));
    assert!(!mod_card::depth_mode(&harness.ctx));
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, 10);
    assert_eq!(mod_card::card_rect(&harness.ctx), None);

    let lfo = rail_cell(&harness, "LFO 3").expect("the rail has LFO 3");
    click_at(&mut harness, lfo.center(), Modifiers::NONE);
    click_at(&mut harness, ring, Modifiers::NONE);
    frames(&mut harness, 2);
    let sources: Vec<Source> = mods(&harness, track)
        .routes
        .iter()
        .map(|r| r.source)
        .collect();
    assert_eq!(sources, [Source::Velocity, Source::Lfo(2)]);
    assert_eq!(
        source_rail::armed(&harness.ctx, ModOwner::Track(track)),
        None
    );
}

/// The handle on the filter picture sets the cutoff and the resonance in one undo step. A drag
/// beside it changes nothing.
#[test]
fn the_filter_picture_takes_a_drag_only_on_its_handle() {
    let (mut harness, track) = synth2(FILTER_PAGE);
    let (cutoff, resonance) = (s2::FILTER1 + s2::CUTOFF, s2::FILTER1 + s2::RESONANCE);
    let before = instrument_values(&harness, track);
    let [width, height] = synth_displays::FILTER_SIZE;
    let panel = harness.state().layout_rects.1;
    let plot = harness.ctx.viewport(|v| {
        let widgets = v.prev_pass.widgets.layers().flat_map(|(_, w)| w.iter());
        let mut rects = widgets.map(|w| w.rect).filter(|r| panel.contains_rect(*r));
        rects.find(|r| (r.size() - egui::vec2(width, height)).length() < 0.5)
    });
    let plot = plot.expect("the filter picture");
    // 20 Hz to 20 kHz, and the resonance in the middle 80 % of the height.
    let x = plot.left() + plot.width() * (before[cutoff] / 20.0).ln() / 1_000_f32.ln();
    let y = plot.bottom() - plot.height() * (0.1 + 0.8 * before[resonance]);
    let handle = egui::pos2(x, y);
    drag(&mut harness, handle - egui::vec2(0.0, 30.0), handle);
    frames(&mut harness, 2);
    assert_eq!(
        instrument_values(&harness, track),
        before,
        "beside the handle"
    );
    let steps = depth(&harness);
    drag(&mut harness, handle, handle + egui::vec2(-40.0, -20.0));
    frames(&mut harness, 2);
    let after = instrument_values(&harness, track);
    let (hz, amount) = (after[cutoff], after[resonance]);
    assert!(
        hz < before[cutoff] / 2.0 && amount > before[resonance] + 0.1,
        "{hz} {amount}"
    );
    assert_eq!(depth(&harness), steps + 1);
    undo(&mut harness);
    assert_eq!(instrument_values(&harness, track), before);
}

/// A fast drag is far from the point when egui calls the movement a drag. The place of the press
/// tells the point: another point near the pointer stays.
#[test]
fn a_fast_drag_moves_the_lfo_point_of_the_press() {
    let (mut harness, track) = synth2(MOD_PAGE);
    set_mods(&mut harness, track, |m| m.lfos = vec![LfoDef::default()]);
    let points = |h: &Window| mods(h, track).lfos[0].points.clone();
    let old = points(&harness);
    let rect = editor(&harness);
    let [from, near, to] = [
        at(rect, 0.25, 0.97),
        at(rect, 0.75, -0.97),
        at(rect, 0.5, 0.5),
    ];
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    // The first movement goes over the third point.
    let events = [
        vec![Event::PointerMoved(from)],
        vec![button(from, true)],
        vec![Event::PointerMoved(near)],
        vec![Event::PointerMoved(to)],
        vec![button(to, false)],
    ];
    play(&mut harness, VecDeque::from(events));
    frames(&mut harness, 2);
    let new = points(&harness);
    assert_eq!((new[1].x, new[1].y), (0.5, 0.5));
    assert_eq!((new[0], new[2]), (old[0], old[2]));

    // Alt and a fast drag bend the line of the press.
    let from = at(rect, 0.62, 0.0);
    drag(&mut harness, from, from);
    let events = ui_driver::drag_events(from, at(rect, 0.1, 0.9), Modifiers::ALT);
    play(&mut harness, events);
    frames(&mut harness, 2);
    let bent = points(&harness);
    assert_eq!(bent[0].curve, new[0].curve);
    assert!(bent[1].curve != new[1].curve, "{bent:?}");
}

/// A fast drag of a handle of the envelope graph changes the stage of this handle.
#[test]
fn a_fast_drag_moves_the_envelope_handle_of_the_press() {
    use sounder_ui::graphs::{EnvelopeEdit, envelope_editor};
    type Edits = (Rect, Vec<EnvelopeEdit>);
    let size = Vec2::new(400.0, 100.0);
    let mut harness = Harness::builder()
        .with_size(Vec2::new(440.0, 140.0))
        .build_ui_state(
            |ui, (rect, edits): &mut Edits| {
                let (response, edit) = envelope_editor(ui, size, [0.5; 4], Some(0.0));
                *rect = response.rect;
                edits.extend(edit);
            },
            (Rect::NOTHING, Vec::new()),
        );
    harness.step();
    let rect = harness.state().0;
    let peak = sounder_ui::graphs::envelope_point(rect, [0.5; 4], Some(0.0), 0, 1.0);
    let far = Pos2::new(rect.right() - 10.0, rect.bottom() - 10.0);
    for list in ui_driver::drag_events(peak, far, Modifiers::NONE) {
        harness.input_mut().events.extend(list);
        harness.step();
    }
    let edits = &harness.state().1;
    assert!(!edits.is_empty());
    let attack = |edit: &EnvelopeEdit| matches!(edit, EnvelopeEdit::Stage(0, _));
    assert!(edits.iter().all(attack), "only the attack changes");
}
