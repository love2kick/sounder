use super::*;
use crate::overview::PEAK_BLOCK;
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
