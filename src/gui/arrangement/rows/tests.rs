use sounder_model::AutomationLane;

use super::*;
#[test]
fn track_heights_scale_and_fit_in_the_limits() {
    // Alt+wheel: at least one point for each step, never out of the limits.
    assert_eq!(scaled_height(56.0, 1.5), 84.0);
    assert_eq!(scaled_height(24.0, 1.01), 25.0);
    assert_eq!(scaled_height(24.0, 0.5), 24.0);
    assert_eq!(scaled_height(190.0, 2.0), 200.0);
    // "Fit tracks": two plain tracks and one with a lane share 300 points.
    let mut project = sounder_model::Project::new();
    for name in ["a", "b", "c"] {
        project.add_track(name);
    }
    let mut tracks: Vec<TrackModel> = project.tracks().to_vec();
    tracks[2]
        .automation
        .push(AutomationLane::new(sounder_model::AutomationTarget::Volume));
    let refs: Vec<&TrackModel> = tracks.iter().collect();
    let height = fit_height(300.0, &refs);
    let total: f32 = refs.iter().map(|t| track_height(t, height)).sum();
    assert!((total - 300.0).abs() < 0.01, "{total}");
    assert_eq!(fit_height(10_000.0, &refs), sounder_model::MAX_TRACK_HEIGHT);
    assert_eq!(fit_height(10.0, &refs), sounder_model::MIN_TRACK_HEIGHT);
    // The strip of folded lanes has its own height.
    tracks[2].lanes_folded = true;
    let refs: Vec<&TrackModel> = tracks.iter().collect();
    let folded = fit_height(300.0, &refs);
    let total: f32 = refs.iter().map(|t| track_height(t, folded)).sum();
    assert!((total - 300.0).abs() < 0.01, "{total}");
    assert!(folded > height);
}
