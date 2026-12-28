use sounder_engine::TrackId;

use super::layout::{EFFECT_LINES, GAP, GROUP_GAP, MIN_FADER, fit_width, track_row};
use super::*;
use crate::settings::MIN_STRIP_WIDTH;

#[test]
fn strips_get_narrower_until_all_channels_fit() {
    // Few channels: the largest width.
    assert_eq!(fit_width(1100.0, (2, 2.0), 0, 124.0), 124.0);
    // 19 tracks in a group and alone, 2 return tracks and the master.
    let gaps = 18.0 * GAP + 6.0;
    let width = fit_width(1624.0, (19, gaps), 2, 124.0);
    assert!((70.0..73.0).contains(&width), "{width}");
    assert!(22.0 * width + gaps + 2.0 * GROUP_GAP + GAP <= 1624.0);
    // Too many channels: the smallest width, and the tracks scroll.
    assert_eq!(fit_width(900.0, (19, gaps), 2, 124.0), MIN_STRIP_WIDTH);
}

#[test]
fn a_low_area_has_one_line_for_the_effects() {
    let layout = Layout {
        width: 80.0,
        bands: 1,
        routing: false,
        effect_lines: 1,
        rows: strip::Rows::HIGH,
        send_rows: 2,
        fader: 0.0,
    };
    let high = layout.fit(760.0);
    assert_eq!(high.effect_lines, EFFECT_LINES);
    assert!((high.height() - 760.0).abs() <= 1.0);
    let low = layout.fit(390.0);
    assert_eq!((low.effect_lines, low.rows), (1, strip::Rows::HIGH));
    assert!(low.fader > MIN_FADER && low.height() <= 390.0);
    let lower = layout.fit(316.0);
    assert_eq!(lower.rows, strip::Rows::LOW);
    assert!(lower.fader >= MIN_FADER && lower.height() <= 316.0);
    // Too low: the fader keeps its height, and the strips scroll.
    let small = layout.fit(200.0);
    assert_eq!(small.fader, MIN_FADER);
    assert!(small.height() > 200.0);
}

#[test]
fn a_track_row_has_gaps_at_the_groups() {
    let mut project = Project::new();
    let ids: Vec<TrackId> = (0..4).map(|n| project.add_track(n.to_string())).collect();
    project.track_mut(ids[0]).unwrap().routing.group = true;
    for id in &ids[1..3] {
        project.track_mut(*id).unwrap().routing.output = Some(ids[0]);
    }
    let mut row = track_row(&project);
    place_tracks(&mut row, 100.0);
    let lefts: Vec<f32> = row.iter().map(|t| t.left).collect();
    assert_eq!(lefts, [0.0, 102.0, 204.0, 312.0]);
    assert_eq!(row[2].groups, [ids[0]]);
    assert!(row[3].groups.is_empty());
    assert_eq!(channel_order(&project).len(), 5);
    // A group in a group has the space too.
    project.track_mut(ids[2]).unwrap().routing.group = true;
    let mut row = track_row(&project);
    place_tracks(&mut row, 100.0);
    let lefts: Vec<f32> = row.iter().map(|t| t.left).collect();
    assert_eq!(lefts, [0.0, 102.0, 210.0, 318.0]);
    project.track_mut(ids[0]).unwrap().routing.folded = true;
    assert_eq!(track_row(&project).len(), 2);
}
