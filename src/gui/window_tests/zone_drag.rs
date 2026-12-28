//! Window tests of the values in the page "Zones" of Workstation.

use sounder_core::zones::ZoneDef;

use super::synth_times::drum_files;
use super::*;
use crate::controller::mods::ModOwner;

/// D228: a drag of a value changes the zone in many frames and gives one undo step.
#[test]
fn a_drag_of_a_zone_value_is_one_undo_step() {
    let mut harness = window();
    let track = plugin_track(&mut harness, sounder_workstation::ID);
    let owner = ModOwner::Track(track);
    controller_mut(&mut harness)
        .add_zone_files(owner, &drum_files()[..1], 60)
        .unwrap();
    frames(&mut harness, 3);
    let zone = |harness: &Harness<'static, SounderApp>| -> ZoneDef {
        controller(harness).zones(owner).unwrap().zones[0].clone()
    };
    let name = zone(&harness).name;
    let all = Rect::EVERYTHING;
    let mut names = texts_in(&harness, all).into_iter();
    let (_, at) = names.rfind(|(text, _)| *text == name).unwrap();
    click_at(&mut harness, at.center(), Modifiers::NONE);
    frames(&mut harness, 2);

    for (unit, value) in [
        (" ct", (|zone| zone.tune) as fn(&ZoneDef) -> f32),
        (" dB", |zone| zone.gain),
    ] {
        let steps = controller(&harness).history_depth();
        let mut page = texts_in(&harness, all).into_iter();
        let field = page.rfind(|(text, _)| text.ends_with(unit));
        let from = field.unwrap().1.center();
        let mut seen = Vec::new();
        let press = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        harness.event(egui::Event::PointerMoved(from));
        harness.event(press(from, true));
        frames(&mut harness, 1);
        for n in 1..=30 {
            let to = from - egui::vec2(3.0 * n as f32, 0.0);
            harness.event(egui::Event::PointerMoved(to));
            frames(&mut harness, 1);
            seen.push(value(&zone(&harness)));
        }
        harness.event(press(from - egui::vec2(90.0, 0.0), false));
        frames(&mut harness, 2);
        seen.dedup();
        assert!(seen.len() > 10, "{unit}: {seen:?}");
        assert_eq!(controller(&harness).history_depth(), steps + 1, "{unit}");
        controller_mut(&mut harness).undo().unwrap();
        frames(&mut harness, 2);
        assert_eq!(value(&zone(&harness)), 0.0, "{unit}");
    }
}
