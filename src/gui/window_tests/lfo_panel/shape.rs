//! Window tests of the drawn shape of the auto pan.

use super::*;

/// A person draws a gate: points come with a double-click, go to the grid and go away again.
#[test]
fn a_person_draws_a_shape() {
    let (mut harness, id) = pan();
    // A double-click on a fixed shape draws nothing.
    let free = at(&harness, 0.26, 0.6);
    super::space::double_click(&mut harness, free);
    frames(&mut harness, 2);
    assert_eq!(values(&harness, id), defaults(&auto_pan::PARAMS));

    click(&mut harness, "Drawn");
    assert_eq!(points(&harness, id), [[0.0, 1.0], [0.5, 0.0]]);
    let steps = depth(&harness);
    super::space::double_click(&mut harness, free);
    frames(&mut harness, 2);
    assert_eq!(points(&harness, id)[2..], [[0.25, 0.625]]);
    assert_eq!(depth(&harness), steps + 1);

    // A drag goes along the grid, in one undo step.
    let way = at(&harness, 0.77, 0.3) - at(&harness, 0.25, 0.625);
    drag_by(&mut harness, "Point 3", way, Modifiers::NONE);
    assert_eq!(points(&harness, id)[2], [0.75, 0.25]);
    assert_eq!(depth(&harness), steps + 2);
    undo(&mut harness);
    assert_eq!(points(&harness, id)[2], [0.25, 0.625]);

    // The grid of 8 parts, and no grid.
    let step = at(&harness, 0.07, 0.0) - at(&harness, 0.0, 0.0);
    click(&mut harness, "Grid 8");
    drag_by(&mut harness, "Point 3", step, Modifiers::NONE);
    assert_eq!(points(&harness, id)[2], [0.375, 0.625]);
    click(&mut harness, "Grid free");
    drag_by(&mut harness, "Point 3", step, Modifiers::NONE);
    let [time, level] = points(&harness, id)[2];
    assert!(
        (time - 0.445).abs() < 0.01 && (level - 0.625).abs() < 0.01,
        "{time} {level}"
    );

    // Shift is slow and has no grid.
    click(&mut harness, "Grid 8");
    drag_by(&mut harness, "Point 3", step, Modifiers::SHIFT);
    let [slow, _] = points(&harness, id)[2];
    assert!(slow > time && slow < time + 0.03, "{time} {slow}");

    // Delete removes the point under the pointer, not the device.
    let place = center(&harness, "Point 3");
    hover(&mut harness, place);
    press_key(&mut harness, Key::Delete, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(points(&harness, id), [[0.0, 1.0], [0.5, 0.0]]);
    // So do a double-click and the menu, but one point stays.
    double_click(&mut harness, "Point 1");
    assert_eq!(points(&harness, id), [[0.5, 0.0]]);
    double_click(&mut harness, "Point 1");
    let place = center(&harness, "Point 1");
    menu(&mut harness, place, "Remove point");
    assert_eq!(points(&harness, id), [[0.5, 0.0]]);
}

/// The points go up to 16. A smaller amount moves the points with the line.
#[test]
fn the_points_follow_the_amount_and_stop_at_sixteen() {
    let (mut harness, id) = pan();
    click(&mut harness, "Drawn");
    click(&mut harness, "Grid free");
    for n in 0..20 {
        let place = at(
            &harness,
            0.03 + n as f32 * 0.047,
            0.2 + 0.5 * (n % 2) as f32,
        );
        super::space::double_click(&mut harness, place);
        frames(&mut harness, 2);
    }
    assert_eq!(points(&harness, id).len(), 16);
    edit(&mut harness, id, &[(auto_pan::AMOUNT, 0.5)]);
    // The first point has the full level, the second one no level: 50 %.
    for (name, time, level) in [("Point 1", 0.0, 1.0), ("Point 2", 0.5, 0.5)] {
        let far = center(&harness, name).distance(at(&harness, time, level));
        assert!(far < 1.0, "{name}: {far}");
    }
    let up = at(&harness, 0.0, 0.25) - at(&harness, 0.0, 0.0);
    drag_by(&mut harness, "Point 2", up, Modifiers::NONE);
    assert!((points(&harness, id)[1][1] - 0.5).abs() < 0.02);
}

/// In an old song with a modulated shape the button "Drawn" tells why it is off.
#[test]
fn an_old_auto_pan_with_a_moved_shape_has_seven_shapes() {
    let (mut harness, id) = pan();
    let is_old = {
        let c = controller_mut(&mut harness);
        let channel = c.project().device_channel(id).unwrap();
        let lfo = DeviceChoice::Builtin(DeviceKind::Lfo);
        let lfo = c.insert_device(channel, None, &lfo).unwrap();
        let target = sounder_model::AutomationTarget::Device(id, auto_pan::SHAPE);
        c.set_modulation(lfo, target, Some(0.2)).unwrap();
        let folder = sounder_test_dir::TestDir::new("old_auto_pan");
        let file = folder.join("Song.sounder");
        c.save_project(Some(file.clone())).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        let version = sounder_model::project_file::FORMAT_VERSION;
        let old = text.replacen(&format!("version: {version}"), "version: 44", 1);
        assert_ne!(text, old);
        std::fs::write(&file, old).unwrap();
        c.open_project(&file).unwrap();
        c.project().device(id).unwrap().old_ranges
    };
    assert!(is_old);
    frames(&mut harness, 4);
    click(&mut harness, "Random");
    assert_eq!(value(&harness, id, auto_pan::SHAPE), 6.0);
    let steps = depth(&harness);
    click(&mut harness, "Drawn");
    assert_eq!(value(&harness, id, auto_pan::SHAPE), 6.0);
    assert_eq!(depth(&harness), steps);
    let place = center(&harness, "Drawn");
    hover(&mut harness, place);
    wait_for(&mut harness, "the reason", |h| {
        shows_text(h, "In this song of an older version")
    });
}
