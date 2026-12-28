//! A connected control: a real right-click, a message of a device, the new value and the mark.

use sounder_dsp::effects::filter;
use sounder_model::{DeviceId, MidiSource};

use super::*;
use crate::controller::LearnTarget;
use crate::settings::Theme;

const KNOB: MidiSource = MidiSource::Control(0, 20);
const PAD: MidiSource = MidiSource::Note(9, 36);

/// Give a window with a device of `kind` on a track.
fn device_window(kind: DeviceKind) -> (Window, DeviceId) {
    let mut harness = walk::large_window();
    let c = controller_mut(&mut harness);
    let track = c.add_track(NewTrack::Audio, None).unwrap();
    let target = ChannelTarget::Track(track);
    let id = c
        .insert_device(target, None, &DeviceChoice::Builtin(kind))
        .unwrap();
    harness.state_mut().devices.select_device(target, id);
    frames(&mut harness, 6);
    (harness, id)
}

fn value(harness: &Window, id: DeviceId, index: usize) -> f32 {
    controller(harness).device_param_values(id).unwrap()[index]
}

/// Send a message of a device and show the next frames.
fn send(harness: &mut Window, source: MidiSource, values: &[u8]) {
    for value in values {
        controller_mut(harness).receive_for_tests(source, *value);
    }
    frames(harness, 3);
}

/// Give the pixels of the dot in the upper right corner of `rect`: its shapes in the last frame.
fn has_dot(harness: &Window, rect: Rect) -> bool {
    let corner = Rect::from_center_size(rect.right_top() + Vec2::new(-3.5, 3.5), Vec2::splat(1.0));
    let strong = theme::Palette::of_ctx(&harness.ctx).strong;
    harness.output().shapes.iter().any(|clipped| {
        let egui::Shape::Circle(circle) = &clipped.shape else {
            return false;
        };
        circle.fill == strong && corner.contains(circle.center)
    })
}

/// A handle of a picture stands for two values: the menu names both, and the knob of the device
/// moves the chosen one.
#[test]
fn a_handle_connects_one_of_its_two_values() {
    let (mut harness, id) = device_window(DeviceKind::Filter);
    let handle = rects_of(&harness, "Filter handle")[0];
    let old = value(&harness, id, filter::RESONANCE);
    right_click(&mut harness, handle.center());
    assert_eq!(labels_with(&harness, "MIDI learn").len(), 2);
    let name = sounder_engine::device_params(DeviceKind::Filter)[filter::CUTOFF].name;
    click_exact(&mut harness, &format!("MIDI learn: {name}"));
    frames(&mut harness, 1);
    let target = LearnTarget::Device(id, filter::CUTOFF);
    assert_eq!(controller(&harness).learn_waiting(), Some(target));
    send(&mut harness, KNOB, &[30, 40, 50]);
    let info = &sounder_engine::device_params(DeviceKind::Filter)[filter::CUTOFF];
    let wanted = info.from_normalized(50.0 / 127.0);
    assert_eq!(value(&harness, id, filter::CUTOFF), wanted);
    assert_eq!(value(&harness, id, filter::RESONANCE), old);
    let moved = rects_of(&harness, "Filter handle")[0];
    assert!((moved.center() - handle.center()).x.abs() > 5.0);
    assert!(has_dot(&harness, moved));
    right_click(&mut harness, moved.center());
    click_exact(
        &mut harness,
        &format!("Remove MIDI connection (CC 20): {name}"),
    );
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).midi_source(target), None);
    assert!(!has_dot(&harness, rects_of(&harness, "Filter handle")[0]));
}

/// A button of a panel shows the mark in each theme and size, and nothing moves.
#[test]
fn a_switch_takes_a_pad_and_shows_the_mark_without_a_move() {
    for (theme, zoom) in [
        (Theme::Dark, 1.0),
        (Theme::Light, 1.25),
        (Theme::HighContrast, 1.0),
    ] {
        let (mut harness, id) = device_window(DeviceKind::Compressor);
        settings::apply_theme(&harness.ctx, theme);
        harness.ctx.set_zoom_factor(zoom);
        frames(&mut harness, 5);
        let rects = |harness: &Window| {
            ["Peak", "RMS", "Listen", "Large"].map(|text| rects_of(harness, text)[0])
        };
        let before = rects(&harness);
        assert!(!has_dot(&harness, before[1]));
        right_click(&mut harness, before[1].center());
        click_exact(&mut harness, "MIDI learn");
        frames(&mut harness, 3);
        let Some(LearnTarget::Device(_, index)) = controller(&harness).learn_waiting() else {
            panic!("the button waits");
        };
        let texts = texts_in(&harness, Rect::EVERYTHING);
        let wanted = "MIDI learn: press a button or move a controller";
        assert!(texts.iter().any(|(text, _)| text.starts_with(wanted)));
        let start = value(&harness, id, index);
        send(&mut harness, PAD, &[100, 0]);
        assert_eq!(
            value(&harness, id, index),
            start,
            "the first press connects"
        );
        send(&mut harness, PAD, &[100, 0]);
        assert_eq!(value(&harness, id, index), 1.0 - start);
        send(&mut harness, PAD, &[100, 0]);
        assert_eq!(value(&harness, id, index), start);
        assert_eq!(rects(&harness), before, "{theme:?}");
        assert!(has_dot(&harness, before[1]), "{theme:?}");
    }
}

/// Tell if the window paints a connection now: the dot, or its name in the label of a control.
fn shows_a_mark(harness: &Window) -> bool {
    let strong = theme::Palette::of_ctx(&harness.ctx).strong;
    harness
        .output()
        .shapes
        .iter()
        .any(|clipped| match &clipped.shape {
            egui::Shape::Circle(circle) => circle.fill == strong && circle.radius == 2.5,
            egui::Shape::Text(text) => text.galley.text().contains("CC 99"),
            _ => false,
        })
}

/// Connect each control that the walk finds, one after the other: each one shows its connection.
fn assert_all_show_a_mark(harness: &mut Window, panel: &str) {
    let (_, found) = walk(harness, panel);
    assert!(found.len() > 5, "{found:?}");
    assert!(!shows_a_mark(harness));
    for target in found {
        let c = controller_mut(harness);
        c.start_learn(target);
        c.receive_for_tests(MidiSource::Control(0, 99), 0);
        frames(harness, 2);
        assert!(shows_a_mark(harness), "{panel}: {target:?}");
        controller_mut(harness).forget_learn(target);
        frames(harness, 1);
    }
}

#[test]
fn each_connected_control_of_a_panel_shows_a_mark() {
    for kind in [DeviceKind::GrainDelay, DeviceKind::Lfo, DeviceKind::Eq] {
        let (mut harness, _) = device_window(kind);
        assert_all_show_a_mark(&mut harness, kind.name());
    }
}

/// The skin of one page shows lists as switches.
#[test]
fn each_connected_control_of_a_synth_with_switches_shows_a_mark() {
    let mut harness = walk::large_window();
    plugin_track(&mut harness, sounder_sketch::ID);
    frames(&mut harness, 6);
    assert_all_show_a_mark(&mut harness, "Sketch");
}

/// A right-click on a cell of the FM matrix opens a menu: the level 0 and MIDI learn.
#[test]
fn a_cell_of_the_fm_matrix_has_a_menu() {
    let mut harness = walk::large_window();
    let track = plugin_track(&mut harness, sounder_fm6::ID);
    frames(&mut harness, 6);
    click_label(&mut harness, "Edit as matrix");
    frames(&mut harness, 4);
    let (missing, _) = walk(&mut harness, "FM6 matrix");
    assert_none(&missing);
    let is_cell = |harness: &mut Window, at: Pos2| {
        right_click(harness, at);
        let is_cell = !labels_with(harness, "Set to 0 %").is_empty();
        if !is_cell {
            press_key(harness, Key::Escape, Modifiers::NONE);
        }
        is_cell
    };
    let area = harness.state().layout_rects.1;
    let cells: Vec<Pos2> = walk::spots(&harness, area)
        .into_iter()
        .map(|spot| spot.rect.center())
        .collect();
    let cell = cells.into_iter().find(|at| is_cell(&mut harness, *at));
    let cell = cell.expect("the page shows the matrix");
    let before = instrument_values(&harness, track);
    click_exact(&mut harness, "MIDI learn");
    frames(&mut harness, 1);
    let Some(LearnTarget::Instrument(of, index)) = controller(&harness).learn_waiting() else {
        panic!("the cell waits");
    };
    assert_eq!(of, track);
    let after = instrument_values(&harness, track);
    assert_eq!(after, before, "the right-click changes nothing");
    send(&mut harness, KNOB, &[127]);
    let full = instrument_values(&harness, track)[index];
    right_click(&mut harness, cell);
    click_exact(&mut harness, "Set to 0 %");
    frames(&mut harness, 2);
    let zero = instrument_values(&harness, track)[index];
    assert!(full > 0.0 && zero == 0.0, "{full} {zero}");
}
