//! The shapes of a lane and the sections of the song.

use super::*;

/// B1: Shift+drag on an automation lane, then "Shape" in the context menu
/// writes a pump into the range on the grid. The menu scales and stretches
/// the points, and Ctrl+Z takes each edit back.
#[test]
fn the_menu_of_a_lane_writes_a_shape_into_the_selected_range() {
    use sounder_model::{AutomationOwner, AutomationTarget};

    for (theme, zoom) in [
        (Theme::Dark, 1.0),
        (Theme::Light, 1.25),
        (Theme::HighContrast, 1.0),
    ] {
        let (mut harness, [a, _]) = midi_window();
        settings::apply_theme(&harness.ctx, theme);
        scale_interface(&mut harness, zoom);
        let owner = AutomationOwner::Track(a);
        let volume = AutomationTarget::Volume;
        controller_mut(&mut harness)
            .add_automation_lane(owner, volume)
            .unwrap();
        frames(&mut harness, 3);
        let scale = controller(&harness).target_info(a, volume).unwrap().scale;
        let at = |harness: &Harness<'static, SounderApp>, tick: f64| {
            let arrangement = &harness.state().arrangement;
            arrangement.lane_point(a, 0, (tick, 0.3), scale).unwrap()
        };
        let points = |harness: &Harness<'static, SounderApp>| {
            let lanes = controller(harness).project().lanes(owner).unwrap();
            lanes[0].envelope.points().to_vec()
        };
        let flat = points(&harness);

        // Without a range the menu tells what to do.
        let middle = at(&harness, 1.5 * BAR);
        right_click(&mut harness, middle);
        let shape = *rects_of(&harness, "Shape")
            .first()
            .expect("the menu has Shape");
        click_at(&mut harness, shape.center(), Modifiers::NONE);
        assert!(rects_of(&harness, "Pump").is_empty());
        press_key(&mut harness, Key::Escape, Modifiers::NONE);

        let (from, to) = (at(&harness, 1.02 * BAR), at(&harness, 1.98 * BAR));
        play(
            &mut harness,
            ui_driver::drag_events(from, to, Modifiers::SHIFT),
        );
        right_click(&mut harness, middle);
        click_exact(&mut harness, "Shape");
        frames(&mut harness, 2);
        click_exact(&mut harness, "Pump");
        frames(&mut harness, 2);
        let pump = points(&harness);
        assert!(pump.len() > flat.len() + 2, "{pump:?}");
        let value = |points: &[sounder_model::AutomationPoint], tick: f64| {
            let envelope = sounder_model::Envelope::new(points.to_vec());
            envelope.value_at(tick, false).unwrap()
        };
        assert!(value(&pump, BAR + 1.0) < 0.05);
        for outside in [0.5 * BAR, BAR, 2.0 * BAR, 3.0 * BAR] {
            assert_eq!(value(&pump, outside), flat[0].value, "{outside}");
        }

        // The points inside the range: half as deep from the top.
        right_click(&mut harness, middle);
        click_exact(&mut harness, "Scale the values");
        frames(&mut harness, 2);
        click_exact(&mut harness, "Top");
        click_exact(&mut harness, "50 %");
        frames(&mut harness, 2);
        let scaled = value(&points(&harness), BAR + 1.0);
        assert!(scaled > value(&pump, BAR + 1.0) + 0.01, "{scaled}");
        press_key(&mut harness, Key::Z, Modifiers::COMMAND);
        assert_eq!(points(&harness), pump);

        right_click(&mut harness, middle);
        click_exact(&mut harness, "Stretch the points");
        frames(&mut harness, 2);
        click_exact(&mut harness, "× 0.5");
        frames(&mut harness, 2);
        assert_ne!(points(&harness), pump);
        press_key(&mut harness, Key::Z, Modifiers::COMMAND);
        press_key(&mut harness, Key::Z, Modifiers::COMMAND);
        assert_eq!(points(&harness), flat);
    }
}

/// B2: the section bar moves a section with a drag, copies it with Ctrl+drag,
/// loops it with a double-click and deletes it with Delete. A line and a
/// text show the place during the drag, and the bar moves no control.
#[test]
fn the_section_bar_moves_copies_loops_and_deletes_a_section() {
    for (theme, zoom) in [
        (Theme::Dark, 1.0),
        (Theme::Light, 1.25),
        (Theme::HighContrast, 1.0),
    ] {
        let (mut harness, [a, _]) = midi_window();
        settings::apply_theme(&harness.ctx, theme);
        scale_interface(&mut harness, zoom);
        frames(&mut harness, 3);
        let clip = controller(&harness).project().track(a).unwrap().clips[0].id;
        let place = timeline_clip(&harness, clip);
        assert!(shows_text(&harness, "Sections: right-click the ruler"));
        let c = controller_mut(&mut harness);
        c.insert_timeline_midi_clip(a, 2.0 * BAR, 2.0 * BAR)
            .unwrap();
        c.add_locator(0.0, "Verse");
        c.add_locator(2.0 * BAR, "Drop");
        frames(&mut harness, 2);
        assert_eq!(timeline_clip(&harness, clip), place);
        let before = controller(&harness).project_file_text();
        let names = |harness: &Harness<'static, SounderApp>| -> Vec<String> {
            let sections = controller(harness).sections();
            sections.into_iter().map(|s| s.name).collect()
        };
        let block = |harness: &Harness<'static, SounderApp>, index: usize| {
            let section = &controller(harness).sections()[index];
            harness.state().arrangement.section_rect(section)
        };

        let (verse, drop_block) = (block(&harness, 0), block(&harness, 1));
        let to = Pos2::new(verse.left() + 4.0, verse.center().y);
        let mut events = ui_driver::drag_events(drop_block.center(), to, Modifiers::NONE);
        let release = events.split_off(events.len() - 2);
        for list in events {
            harness.input_mut().events.extend(list);
            frames(&mut harness, 1);
        }
        assert!(shows_text(&harness, "Move Drop before Verse"));
        play(&mut harness, release);
        assert_eq!(names(&harness), ["Drop", "Verse"]);
        assert_eq!(clip_starts(&harness, a), [0.0, 2.0 * BAR]);
        press_key(&mut harness, Key::Z, Modifiers::COMMAND);
        assert_eq!(controller(&harness).project_file_text(), before);

        // Ctrl+drag to the end of the song.
        let to = Pos2::new(drop_block.right() - 2.0, verse.center().y);
        play(
            &mut harness,
            ui_driver::drag_events(verse.center(), to, Modifiers::COMMAND),
        );
        assert_eq!(names(&harness), ["Verse", "Drop", "Verse"]);
        press_key(&mut harness, Key::Z, Modifiers::COMMAND);

        // One frame takes 0.25 s: both clicks come in one frame.
        let clicks = ui_driver::click_events(
            drop_block.center(),
            PointerButton::Primary,
            Modifiers::NONE,
            2,
        );
        play(
            &mut harness,
            VecDeque::from([clicks.into_iter().flatten().collect()]),
        );
        let settings = controller(&harness).settings();
        assert!(settings.loop_enabled);
        assert_eq!(
            (settings.loop_range.start(), settings.loop_range.end()),
            (2.0 * BAR, 4.0 * BAR)
        );

        // Escape clears the selection: Delete then removes no section.
        click_at(&mut harness, verse.center(), Modifiers::NONE);
        press_key(&mut harness, Key::Escape, Modifiers::NONE);
        press_key(&mut harness, Key::Delete, Modifiers::NONE);
        assert_eq!(names(&harness), ["Verse", "Drop"]);
        click_at(&mut harness, verse.center(), Modifiers::NONE);
        press_key(&mut harness, Key::Delete, Modifiers::NONE);
        assert_eq!(names(&harness), ["Drop"]);
        assert_eq!(clip_starts(&harness, a), [0.0]);

        // The same edits are in the menu.
        let only = block(&harness, 0).center();
        right_click(&mut harness, only);
        click_label(&mut harness, "Duplicate section");
        assert_eq!(names(&harness), ["Drop", "Drop"]);
    }
}
