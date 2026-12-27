use sounder_model::Project;

use super::*;

#[test]
fn track_color_uses_own_color_or_position() {
    let mut project = Project::new();
    let id = project.add_track("a");
    let track = project.track_mut(id).unwrap();
    assert_eq!(track_color(track, 9), TRACK_COLORS[1]);
    track.color = Some(11);
    assert_eq!(track_color(track, 0), TRACK_COLORS[11]);
    // A color index from a newer palette does not panic.
    track.color = Some(200);
    assert_eq!(
        track_color(track, 0),
        TRACK_COLORS[200 % TRACK_COLORS.len()]
    );
}
