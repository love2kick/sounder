//! Window tests of the groups in the three views (phase 151): the frames hold
//! exactly their tracks, the fold, the scroll, groups in groups, a member away
//! from its group, and the drag of a track into a group and out of it.

use std::collections::HashSet;

use sounder_engine::ChannelParam;
use sounder_model::AutomationTarget;

use super::mixer::Window;
use super::*;
use crate::controller::NewTrack;
use crate::gui::groups::Runs;
use crate::settings::Settings;

/// The tracks of the test project, in their order.
#[derive(Debug, Clone, Copy)]
struct Tracks {
    drums: TrackId,
    kick: TrackId,
    hats: TrackId,
    open: TrackId,
    rides: TrackId,
    bell: TrackId,
    lead: TrackId,
    /// In the group Drums, but after Lead.
    snare: TrackId,
    pad: TrackId,
}

/// Make a window with three levels of groups: Drums (Kick, Hats (Open, Rides
/// (Bell))), Lead, Snare (in Drums) and Pad.
fn group_window(view: View, settings: Settings) -> (Window, Tracks) {
    let mut c = offline_controller();
    c.stop_autosave();
    let mut add = |name: &str| {
        let id = c.add_track(NewTrack::Midi(None), None).unwrap();
        c.rename_track(id, name).unwrap();
        id
    };
    let [kick, open, bell, lead, snare, pad] =
        ["Kick", "Open", "Bell", "Lead", "Snare", "Pad"].map(&mut add);
    let mut group = |members: &[TrackId], name: &str| {
        let id = c.group_tracks(members).unwrap();
        c.rename_track(id, name).unwrap();
        id
    };
    let rides = group(&[bell], "Rides");
    let hats = group(&[open, rides], "Hats");
    let drums = group(&[kick, hats, snare], "Drums");
    let mut saved = settings;
    whats_new_title().clone_into(&mut saved.whats_new_seen);
    let mut harness = open_window(c, saved, view);
    harness.set_size(Vec2::new(2000.0, 1200.0));
    frames(&mut harness, 4);
    let tracks = Tracks {
        drums,
        kick,
        hats,
        open,
        rides,
        bell,
        lead,
        snare,
        pad,
    };
    (harness, tracks)
}

fn names(harness: &Window) -> Vec<String> {
    let tracks = controller(harness).project().tracks().iter();
    tracks.map(|t| t.name.clone()).collect()
}

fn row(harness: &Window, track: TrackId) -> Rect {
    harness.state().arrangement.row_rect(track).unwrap()
}

/// The header of `track` in the Arrangement view.
fn header(harness: &Window, track: TrackId) -> Rect {
    let row = row(harness, track);
    row.with_max_x(row.left() + 150.0)
}

/// The column of the cells of `track` in the Session view.
fn column(harness: &Window, track: TrackId) -> Rect {
    harness.state().session.slot_rect((track, 0)).unwrap()
}

/// The painted text `text` in `area`.
fn text(harness: &Window, area: Rect, text: &str) -> Option<Rect> {
    let found = texts_in(harness, area).into_iter().find(|(t, _)| t == text);
    found.map(|(_, rect)| rect)
}

fn view_rect(harness: &Window) -> Rect {
    harness.state().layout_rects.0
}

/// The drag handle of `track`, left of or right of its name.
fn handle(harness: &Window, track: TrackId, view: View) -> Pos2 {
    let project = controller(harness).project();
    let name = format!("{track} {}", project.track(track).unwrap().name);
    let name = text(harness, view_rect(harness), &name)
        .expect("the name")
        .center();
    let handles = texts_in(harness, view_rect(harness));
    let handles = handles.iter().filter(|(t, _)| t == "⠿");
    handles
        .map(|(_, rect)| rect.center())
        .filter(|at| (at.y - name.y).abs() < 12.0)
        .filter(|at| (at.x < name.x) != (view == View::Arrangement))
        .min_by(|a, b| a.distance_sq(name).total_cmp(&b.distance_sq(name)))
        .expect("the handle")
}

/// The rectangles of the frames in the light color of the last frame.
fn lights(harness: &Window) -> Vec<Rect> {
    let color = crate::gui::theme::Palette::of_ctx(&harness.ctx).selected;
    let shapes = harness.output().shapes.iter();
    shapes
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Rect(r) if r.stroke.color == color && r.stroke.width == 2.5 => {
                Some(r.rect)
            }
            _ => None,
        })
        .collect()
}

fn window_area() -> Rect {
    Rect::from_min_size(Pos2::ZERO, Vec2::new(2000.0, 1200.0))
}

/// Drag `track` to `to`, and give the lit frames and the texts before the release.
fn drag_track(
    harness: &mut Window,
    (track, view): (TrackId, View),
    to: Pos2,
) -> (Vec<Rect>, Vec<String>) {
    let mut events = ui_driver::drag_events(handle(harness, track, view), to, Modifiers::NONE);
    let release = events.split_off(events.len() - 2);
    play(harness, events);
    let lit = lights(harness);
    let texts = texts_in(harness, window_area())
        .into_iter()
        .map(|(t, _)| t)
        .collect();
    play(harness, release);
    frames(harness, 2);
    (lit, texts)
}

fn group_of(harness: &Window, track: TrackId) -> Option<TrackId> {
    controller(harness).project().group_of(track)
}

/// GF-1, GF-3: each frame holds exactly its tracks, also with the smallest rows
/// and an automation lane. The snare is alone, so its frame has the name again.
#[test]
fn the_frames_of_the_arrangement_hold_exactly_their_tracks() {
    let (mut harness, t) = group_window(View::Arrangement, Settings::default());
    let all = [
        t.drums, t.kick, t.hats, t.open, t.rides, t.bell, t.lead, t.snare, t.pad,
    ];
    let expected: [(TrackId, &[TrackId]); 4] = [
        (t.drums, &all[..6]),
        (t.drums, &[t.snare]),
        (t.hats, &all[2..6]),
        (t.rides, &all[4..6]),
    ];
    for step in 0..3 {
        match step {
            1 => {
                let c = controller_mut(&mut harness);
                let target = AutomationTarget::Volume;
                c.add_automation_lane(sounder_model::AutomationOwner::Track(t.bell), target)
                    .unwrap();
            }
            2 => {
                let low = all.map(|id| (id, Some(sounder_model::MIN_TRACK_HEIGHT)));
                controller_mut(&mut harness).set_track_heights(&low);
            }
            _ => {}
        }
        frames(&mut harness, 3);
        let rects = harness.state().arrangement.group_rects();
        assert_eq!(rects.len(), 4);
        for ((group, rect), (wanted, inside)) in rects.iter().zip(expected) {
            assert_eq!(*group, wanted);
            for id in all {
                let row = row(&harness, id);
                let held = rect.top() <= row.top() && rect.bottom() >= row.bottom();
                let touches = rect.y_range().shrink(0.5).intersects(row.y_range());
                assert_eq!(held, inside.contains(&id), "step {step}: {id}");
                assert_eq!(touches, inside.contains(&id), "step {step}: {id}");
            }
        }
        let lane = harness.state().arrangement.lane_rect(t.bell, 0);
        if step > 0 {
            assert!(rects[3].1.bottom() >= lane.unwrap().bottom());
        }
        // A frame in a frame: more to the right, and the ends are apart.
        let [drums, _, hats, rides] = [0, 1, 2, 3].map(|n| rects[n].1);
        assert!(drums.left() < hats.left() && hats.left() < rides.left());
        assert!(drums.bottom() > hats.bottom() && hats.bottom() > rides.bottom());
        // The names of all tracks show, the members to the right of the free tracks.
        let name = |id: TrackId, name: &str| {
            text(&harness, header(&harness, id), &format!("{id} {name}")).expect(name)
        };
        let lead = name(t.lead, "Lead");
        assert!(name(t.kick, "Kick").left() > lead.left());
        assert!(name(t.bell, "Bell").left() > name(t.open, "Open").left());
        // The band over the snare has the name of its group.
        let snare = row(&harness, t.snare);
        let band = Rect::from_x_y_ranges(snare.x_range(), snare.top() - 17.0..=snare.top() - 1.0);
        assert!(text(&harness, band, "Drums").is_some(), "step {step}");
    }
}

/// The controls of all headers stand in line and do not overlap at three levels,
/// and a click on a rail selects its group.
#[test]
fn the_controls_of_the_headers_keep_their_line_and_their_room() {
    for scale in [1.0, 1.25] {
        let mut settings = Settings::default();
        settings.zoom = scale;
        let (mut harness, t) = group_window(View::Arrangement, settings);
        for label in ["M", "S", "A"] {
            let lefts: HashSet<i32> = rects_of(&harness, label)
                .iter()
                .filter(|r| r.right() < header(&harness, t.kick).right() + 20.0)
                .filter(|r| r.top() > row(&harness, t.drums).top())
                .map(|r| r.left().round() as i32)
                .collect();
            assert_eq!(lefts.len(), 1, "{label}: {lefts:?}");
        }
        let area = Rect::from_min_max(
            row(&harness, t.drums).min,
            Pos2::new(
                header(&harness, t.pad).right() + 18.0,
                row(&harness, t.pad).bottom(),
            ),
        );
        let found = overlaps(&texts_in(&harness, area));
        assert!(found.is_empty(), "{found:?}");
        let at = row(&harness, t.bell).left_center() + egui::vec2(8.0, 0.0);
        click_at(&mut harness, at, Modifiers::NONE);
        frames(&mut harness, 2);
        let selected = harness.state().selected_channel();
        assert_eq!(selected, Some(ChannelTarget::Track(t.hats)));
    }
}

/// GF-1: a folded group tells the number of its tracks at each row height. An
/// empty group does not. A click on the number unfolds the group.
#[test]
fn a_folded_group_counts_its_tracks() {
    let (mut harness, t) = group_window(View::Arrangement, Settings::default());
    let empty = {
        let c = controller_mut(&mut harness);
        let empty = c.group_tracks(&[t.pad]).unwrap();
        c.set_track_output(t.pad, None).unwrap();
        c.set_track_heights(&[(t.drums, Some(sounder_model::MIN_TRACK_HEIGHT))]);
        empty
    };
    frames(&mut harness, 3);
    let kick = row(&harness, t.kick);
    let arrow = text(&harness, header(&harness, t.drums), "▾").expect("the arrow");
    click_at(&mut harness, arrow.center(), Modifiers::NONE);
    frames(&mut harness, 3);
    assert!(controller(&harness).project().is_hidden(t.bell));
    assert!(controller(&harness).project().is_hidden(t.snare));
    assert_eq!(harness.state().arrangement.group_rects().len(), 2);
    let note = rects_of(&harness, "6 tracks");
    assert_eq!(note.len(), 1);
    assert!(note[0].top() >= row(&harness, t.drums).bottom() - 1.0);
    assert!(note[0].bottom() <= row(&harness, t.lead).top());
    assert!(
        labels_with(&harness, "0 tracks").is_empty(),
        "{empty} is empty"
    );
    for (view, at) in [(View::Session, "6 tracks"), (View::Mixer, "6 tracks")] {
        harness.state_mut().view = view;
        frames(&mut harness, 4);
        assert!(
            text(&harness, view_rect(&harness), at).is_some(),
            "{view:?}"
        );
    }
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 4);
    click_at(&mut harness, note[0].center(), Modifiers::NONE);
    frames(&mut harness, 3);
    assert_eq!(row(&harness, t.kick), kick, "the same place as before");
}

/// GF-4: while the title of a group is over the view, the chip over the headers
/// has the name of the innermost group. A click goes to its title.
#[test]
fn the_chip_names_the_group_while_its_title_is_out_of_the_view() {
    let (mut harness, t) = group_window(View::Arrangement, Settings::default());
    harness.set_size(Vec2::new(1400.0, 600.0));
    frames(&mut harness, 3);
    assert!(labels_with(&harness, "⏶ ").is_empty());
    let top = row(&harness, t.drums).top();
    let place = harness.state().arrangement.view_place();
    let way = row(&harness, t.open).top() - top;
    let arrangement = &mut harness.state_mut().arrangement;
    arrangement.set_view_place((place.0, place.1, way));
    frames(&mut harness, 3);
    assert_eq!(labels_with(&harness, "⏶ "), ["⏶ Hats"]);
    let chip = rects_of(&harness, "⏶ Hats")[0];
    assert!(chip.bottom() <= top, "the chip covers no track");
    click_at(&mut harness, chip.center(), Modifiers::NONE);
    frames(&mut harness, 3);
    assert_eq!(row(&harness, t.hats).top(), top);
    assert_eq!(labels_with(&harness, "⏶ "), ["⏶ Drums"]);
}

/// GF-2: the frames of the Session hold exactly the columns of their tracks and
/// have their names in bands. The cells keep their size, and the mixer row and the
/// stop buttons stay in the column of their track.
#[test]
fn the_frames_of_the_session_hold_exactly_their_columns() {
    let (mut harness, t) = group_window(View::Session, Settings::default());
    let all = [
        t.drums, t.kick, t.hats, t.open, t.rides, t.bell, t.lead, t.snare, t.pad,
    ];
    let expected: [&[TrackId]; 4] = [&all[..6], &[t.snare], &all[2..6], &all[4..6]];
    for mixer_row in [false, true] {
        harness.state_mut().session.mixer_row = mixer_row;
        frames(&mut harness, 3);
        let rects = harness.state().session.group_rects().to_vec();
        assert_eq!(rects.len(), 4);
        for ((_, rect), inside) in rects.iter().zip(expected) {
            for id in all {
                let cell = column(&harness, id);
                assert_eq!(cell.size(), egui::vec2(120.0, 30.0));
                let held = rect.contains_rect(cell);
                let touches = rect.x_range().intersects(cell.x_range());
                assert_eq!(held, inside.contains(&id), "{id}");
                assert_eq!(touches, inside.contains(&id), "{id}");
            }
        }
        for (_, a) in &rects {
            for (_, b) in &rects {
                let apart = |x: f32, y: f32| x == y && a == b || (x - y).abs() >= 2.0;
                assert!(apart(a.left(), b.left()) && apart(a.right(), b.right()));
            }
        }
        let view = view_rect(&harness);
        let bands = texts_in(&harness, view).into_iter();
        assert_eq!(bands.filter(|(text, _)| text == "Drums").count(), 2);
        let stops = rects_of(&harness, "■ Stop clip");
        for (stop, id) in stops.iter().zip(all) {
            assert_eq!(stop.left(), column(&harness, id).left());
        }
        assert_eq!(stops.len(), all.len());
    }
    click_exact(&mut harness, "▾");
    frames(&mut harness, 3);
    assert_eq!(harness.state().session.group_rects().len(), 1);
    assert!(text(&harness, view_rect(&harness), "6 tracks").is_some());
}

/// GF-4: a drop on the lower half of a member puts the track into the group, a
/// drop on a free track takes it out. The frame lights before the release, the
/// label tells the drop, and one undo step gives all back.
#[test]
fn a_drag_in_the_arrangement_goes_into_a_group_and_out_of_it() {
    let (mut harness, t) = group_window(View::Arrangement, Settings::default());
    let before = names(&harness);
    let drums = harness.state().arrangement.group_rects()[0].1;
    let low = |rect: Rect| rect.center_bottom() - egui::vec2(20.0, 8.0);
    let high = |rect: Rect| rect.center_top() + egui::vec2(-20.0, 8.0);
    let to = low(header(&harness, t.kick));
    let (lit, texts) = drag_track(&mut harness, (t.pad, View::Arrangement), to);
    assert_eq!(lit, [drums]);
    let label = format!("Move {} Pad into the group Drums", t.pad);
    assert!(texts.contains(&label), "{texts:?}");
    assert_eq!(names(&harness)[..3], ["Drums", "Kick", "Pad"]);
    assert_eq!(group_of(&harness, t.pad), Some(t.drums));
    let done = format!("{} Pad moved into the group Drums", t.pad);
    assert!(text(&harness, window_area(), &done).is_some());
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    frames(&mut harness, 3);
    assert_eq!(names(&harness), before);
    assert_eq!(group_of(&harness, t.pad), None);
    // Out of the innermost of three groups, and before the group again.
    let to = high(header(&harness, t.lead));
    let (lit, _) = drag_track(&mut harness, (t.bell, View::Arrangement), to);
    assert!(lit.is_empty(), "no group takes it");
    assert_eq!(group_of(&harness, t.bell), None);
    let to = high(header(&harness, t.drums));
    drag_track(&mut harness, (t.kick, View::Arrangement), to);
    assert_eq!(names(&harness)[..2], ["Kick", "Drums"]);
    assert_eq!(group_of(&harness, t.kick), None);
    // The free place under the last track: the end of the list.
    let to = header(&harness, t.pad).center_bottom() + egui::vec2(0.0, 40.0);
    drag_track(&mut harness, (t.open, View::Arrangement), to);
    assert_eq!(names(&harness).last().unwrap(), "Open");
    assert_eq!(group_of(&harness, t.open), None);
    // A group goes with its tracks, but not into itself.
    let to = low(header(&harness, t.rides));
    let order = names(&harness);
    let (lit, texts) = drag_track(&mut harness, (t.drums, View::Arrangement), to);
    assert!(lit.is_empty());
    let text = "The group Drums cannot go into itself.";
    assert!(texts.iter().any(|t| t == text), "{texts:?}");
    assert_eq!(names(&harness), order);
    let to = low(header(&harness, t.lead));
    drag_track(&mut harness, (t.drums, View::Arrangement), to);
    let expected = ["Kick", "Bell", "Lead", "Drums", "Hats", "Rides", "Snare"];
    assert_eq!(names(&harness)[..7], expected);
    // Drums and the snare are together now: one frame for each group.
    assert_eq!(harness.state().arrangement.group_rects().len(), 3);
}

/// The same drag in the Session and in the mixer.
#[test]
fn a_drag_in_the_session_and_the_mixer_follows_the_same_rule() {
    for view in [View::Session, View::Mixer] {
        let (mut harness, t) = group_window(view, Settings::default());
        let near = |harness: &Window, id: TrackId, name: &str, side: f32| {
            let name = text(harness, view_rect(harness), &format!("{id} {name}")).expect(name);
            let rect = if view == View::Session {
                let cell = column(harness, id);
                Rect::from_x_y_ranges(cell.x_range(), name.y_range())
            } else {
                Rect::from_x_y_ranges(name.left() - 14.0..=name.left() + 100.0, name.y_range())
            };
            Pos2::new(
                if side < 0.0 {
                    rect.left() + 8.0
                } else {
                    rect.right() - 12.0
                },
                rect.center().y,
            )
        };
        let to = near(&harness, t.open, "Open", 1.0);
        let (lit, _) = drag_track(&mut harness, (t.pad, view), to);
        assert_eq!(lit.len(), 1, "{view:?}");
        assert_eq!(names(&harness)[3..5], ["Open", "Pad"], "{view:?}");
        assert_eq!(group_of(&harness, t.pad), Some(t.hats));
        press_key(&mut harness, Key::Z, Modifiers::COMMAND);
        frames(&mut harness, 3);
        assert_eq!(group_of(&harness, t.pad), None);
        let to = near(&harness, t.lead, "Lead", -1.0);
        let (lit, _) = drag_track(&mut harness, (t.kick, view), to);
        assert!(lit.is_empty(), "{view:?}");
        assert_eq!(group_of(&harness, t.kick), None, "{view:?}");
        let runs = Runs::of_project(controller(&harness).project());
        assert_eq!(runs.all.len(), 4);
        // The free area after the last track: the end, out of all groups.
        let last = format!("{} Pad", t.pad);
        let last = text(&harness, view_rect(&harness), &last).expect("the last track");
        let to = Pos2::new(last.left() + 200.0, last.center().y);
        drag_track(&mut harness, (t.open, view), to);
        assert_eq!(names(&harness).last().unwrap(), "Open", "{view:?}");
        assert_eq!(group_of(&harness, t.open), None, "{view:?}");
    }
}

/// A volume that changes moves no frame, and a project without groups has the
/// same headers as before.
#[test]
fn the_frames_do_not_move_with_values_and_need_no_room_without_groups() {
    let (mut harness, t) = group_window(View::Arrangement, Settings::default());
    let rects = harness.state().arrangement.group_rects();
    let kick = ChannelTarget::Track(t.kick);
    controller_mut(&mut harness)
        .set_channel(kick, ChannelParam::Volume(0.1))
        .unwrap();
    frames(&mut harness, 3);
    assert_eq!(harness.state().arrangement.group_rects(), rects);
    let c = controller_mut(&mut harness);
    for group in [t.drums, t.hats, t.rides] {
        c.ungroup(group).unwrap();
    }
    frames(&mut harness, 3);
    assert!(harness.state().arrangement.group_rects().is_empty());
    let (first, second) = (row(&harness, t.kick), row(&harness, t.open));
    assert_eq!(first.bottom(), second.top());
    let clip = harness.state().arrangement.timeline_rect(t.kick, 0.0, 1.0);
    assert_eq!(clip.unwrap().left() - first.left(), 150.0);
}

/// A jump to a slot or to the header of a track in a folded group does nothing. The grid does not
/// jump there when the group opens later. A jump to a track that shows works.
#[test]
fn a_jump_into_a_folded_group_does_not_wait() {
    let (mut harness, tracks) = group_window(View::Session, Settings::default());
    harness.set_size(Vec2::new(900.0, 1200.0));
    controller_mut(&mut harness)
        .set_folded(tracks.drums, true)
        .unwrap();
    frames(&mut harness, 4);
    harness.state_mut().session.show_slot((tracks.snare, 0));
    harness.state_mut().session.scroll_to(tracks.snare);
    frames(&mut harness, 4);
    controller_mut(&mut harness)
        .set_folded(tracks.drums, false)
        .unwrap();
    frames(&mut harness, 1);
    let start = column(&harness, tracks.drums).left();
    frames(&mut harness, 6);
    assert_eq!(column(&harness, tracks.drums).left(), start);
    harness.state_mut().session.show_slot((tracks.snare, 0));
    frames(&mut harness, 6);
    assert!(column(&harness, tracks.drums).left() < start - 50.0);
}
