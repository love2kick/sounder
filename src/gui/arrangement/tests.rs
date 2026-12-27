use super::*;
use crate::overview::PEAK_BLOCK;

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

#[test]
fn paste_goes_to_the_insert_position_and_moves_it() {
    let mut state = ArrangementUi::default();
    // Without a click the paste uses the play position.
    assert_eq!(state.paste_position(0.0), 0.0);
    // A click on a clip from 0 to 1920 puts the insert position at its end.
    state.insert = Some(1920.0);
    assert_eq!(state.paste_position(0.0), 1920.0);
    // The pasted clips are selected, and the next paste goes after them.
    state.select_pasted(&[
        (TrackId(1), ClipId(7), 1920.0, 3840.0),
        (TrackId(2), ClipId(8), 1920.0, 5760.0),
    ]);
    assert_eq!(state.selected, Some(ClipId(7)));
    assert_eq!(state.extra, [ClipId(8)]);
    assert_eq!(state.paste_position(0.0), 5760.0);
}

/// Give a controller with three MIDI tracks and an arrangement state
/// with rows of 50 points from the top 100, and one clip per bar on
/// the first track.
fn three_rows() -> (Controller, ArrangementUi, Vec<TrackId>, Vec<ClipId>) {
    use crate::controller::{NewTrack, offline_controller};
    let mut controller = offline_controller();
    let tracks: Vec<TrackId> = (0..3)
        .map(|_| controller.add_track(NewTrack::Midi(None), None).unwrap())
        .collect();
    let clips: Vec<ClipId> = (0..3)
        .map(|bar| {
            controller
                .insert_timeline_midi_clip(tracks[0], f64::from(bar) * 1_920.0, 960.0)
                .unwrap()
        })
        .collect();
    let rows = tracks
        .iter()
        .enumerate()
        .map(|(row, id)| {
            let top = 100.0 + 50.0 * row as f32;
            (*id, Rect::from_x_y_ranges(0.0..=1_000.0, top..=top + 50.0))
        })
        .collect();
    let state = ArrangementUi {
        timeline: Rect::from_min_max(Pos2::new(0.0, 100.0), Pos2::new(1_000.0, 250.0)),
        rows,
        ..ArrangementUi::default()
    };
    (controller, state, tracks, clips)
}

#[test]
fn row_drag_selects_one_track_or_more_with_shift() {
    let (controller, state, tracks, _) = three_rows();
    let drag = RowDrag {
        row: 0,
        tick: 1_920.0,
        at: 1_920.0,
        y: 20.0,
        band: false,
    };
    // A drag to the third row without Shift keeps the first track.
    let range = drag_range(&controller, &state, drag, 220.0, 960.0, false).unwrap();
    assert_eq!(range.tracks, [tracks[0]]);
    assert_eq!(
        (range.start, range.end),
        (960.0, 1_920.0),
        "the ends are sorted"
    );
    let range = drag_range(&controller, &state, drag, 220.0, 3_840.0, true).unwrap();
    assert_eq!(range.tracks, tracks);
    assert!(drag_range(&controller, &state, drag, 120.0, 1_920.0, false).is_none());
}

#[test]
fn shift_click_selects_the_clips_between_on_one_track() {
    let (controller, _, tracks, clips) = three_rows();
    let track = controller.project().track(tracks[0]).unwrap();
    assert_eq!(clips_between(track, clips[2], clips[0]).unwrap(), clips);
    assert_eq!(
        clips_between(track, clips[1], clips[2]).unwrap(),
        [clips[1], clips[2]]
    );
    let other = controller.project().track(tracks[1]).unwrap();
    assert!(clips_between(other, clips[0], clips[1]).is_none());
}

#[test]
fn new_clips_follow_the_snap() {
    let signature = TimeSignature::default();
    let bar = f64::from(signature.ticks_per_bar());
    let mut state = ArrangementUi::default();
    assert_eq!(state.new_clip_length(signature), bar, "one bar at 1/4");
    state.snap = Quantization::Bar;
    assert_eq!(state.new_clip_length(signature), 2.0 * bar);
    // A drag to the left draws the clip from the end of the drag.
    assert_eq!(
        state.drawn_clip(4.0 * bar, bar, signature),
        (bar, 3.0 * bar)
    );
    // A short drag gives one snap step.
    assert_eq!(state.drawn_clip(bar, bar, signature), (bar, bar));
}

#[test]
fn the_overview_of_a_render_stays_while_its_clip_plays_it() {
    // Before phase 68 the view kept only the overview of the source and
    // made the overview of each render again in each frame.
    let source = Arc::new(AudioBuffer::new(48_000, vec![vec![0.0; 48_000]]));
    let render = Arc::new(AudioBuffer::new(48_000, vec![vec![0.0; 41_143]]));
    let mut project = sounder_model::Project::new();
    let id = project.add_audio_track(
        "loop",
        None,
        sounder_model::ClipModel {
            source: ClipSource::Memory(source),
            sample_rate: 48_000,
            params: ClipParams::full(48_000, 0.0, 48_000.0),
        },
    );
    let track = project.track_mut(id).unwrap();
    let TimelineContent::Audio(audio) = &mut track.clips[0].content else {
        panic!("an audio clip");
    };
    audio.warp = Some(120.0);
    audio.stretched = Some(sounder_model::Stretched {
        tempo: sounder_model::ClipTempo::constant(140.0),
        key: audio.render_key(),
        source: ClipSource::Memory(Arc::clone(&render)),
    });
    assert_eq!(audio.playback().source.frames(), 41_143);
    let mut state = ArrangementUi::default();
    let peaks = state.peaks_of(&render);
    state.forget_unused_peaks(project.tracks());
    assert!(Arc::ptr_eq(&peaks, &state.peaks_of(&render)));
}

#[test]
fn wave_mesh_has_one_column_of_the_block_peak_for_each_pixel() {
    // Four blocks: silence, a full peak, a half peak, silence.
    let mut samples = vec![0.0; PEAK_BLOCK * 4];
    samples[PEAK_BLOCK + 3] = 1.0;
    samples[PEAK_BLOCK * 2 + 3] = -0.5;
    let frames = samples.len() as u64;
    let peaks = Peaks::new(&AudioBuffer::new(48_000, vec![samples]));
    let body = Rect::from_min_size(Pos2::new(10.0, 0.0), Vec2::new(4.0, 40.0));
    let key = WaveKey {
        buffer: 0,
        params: ClipParams::full(frames, 0.0, 48_000.0),
        // One pixel column is one block of frames.
        frames_per_tick: PEAK_BLOCK as f64,
        points_per_tick: 1.0,
        size: body.size(),
    };
    let mesh = wave_mesh(&peaks, &key, body, body, Color32::BLACK);
    assert_eq!(mesh.vertices.len(), 4 * 4);
    let heights: Vec<f32> = mesh
        .vertices
        .chunks(4)
        .map(|quad| {
            let (top, bottom) = quad.iter().fold((f32::MAX, f32::MIN), |(t, b), v| {
                (t.min(v.pos.y), b.max(v.pos.y))
            });
            bottom - top
        })
        .collect();
    // Silence keeps a line of one point, a full peak fills the body.
    assert_eq!(heights, [1.0, 40.0, 20.0, 1.0]);
}

#[test]
fn positions_convert_both_ways_and_snap() {
    let mut state = ArrangementUi {
        timeline: Rect::from_min_size(Pos2::new(100.0, 0.0), Vec2::new(800.0, 400.0)),
        ..ArrangementUi::default()
    };
    state.scroll = 960.0;
    // 24 points for a quarter note: tick 1920 is one quarter after the left edge.
    assert_eq!(state.x_of(1_920.0), 124.0);
    assert_eq!(state.tick_of(124.0), 1_920.0);
    let four_four = TimeSignature::default();
    assert_eq!(state.snapped(1_400.0, four_four), 960.0);
    state.snap = Quantization::Bar;
    assert_eq!(state.snapped(2_000.0, four_four), 3_840.0);
    state.snap = Quantization::None;
    assert_eq!(state.snapped(2_000.4, four_four), 2_000.0);
    assert_eq!(state.snapped(-50.0, four_four), 0.0);
}

#[test]
fn follow_moves_view_to_play_head() {
    let mut state = ArrangementUi {
        timeline: Rect::from_min_size(Pos2::ZERO, Vec2::new(240.0, 100.0)),
        ..ArrangementUi::default()
    };
    // 240 points are 10 quarter notes: 9600 ticks.
    follow_play_head(&mut state, 20_000.0);
    assert!(state.scroll <= 20_000.0 && state.scroll + 9_600.0 > 20_000.0);
    let before = state.scroll;
    follow_play_head(&mut state, before + 1_000.0);
    assert_eq!(state.scroll, before);
}
