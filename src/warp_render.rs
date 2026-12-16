//! The warp render of an audio clip: the audio for the project tempo, the
//! warp markers, the warp mode and the transpose.
//!
//! The render runs in a worker thread (see `Controller::refresh_warp`) or in
//! the export. It allocates and can take a second for a long clip.

use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_dsp::onset;
use sounder_dsp::warp::{self, TimeMap, WarpMode};
use sounder_model::{AudioTimelineClip, ClipSource, ClipTempo, Stretched};

/// The transient sensitivity of the Beats mode, from 0 to 1.
pub const BEATS_SENSITIVITY: f32 = 0.5;

/// Render `original` with the settings of `audio` for the project tempo `tempo` over the clip.
pub fn render(audio: &AudioTimelineClip, original: &AudioBuffer, tempo: &ClipTempo) -> Stretched {
    let plan = audio.render_plan(tempo);
    let transients = if audio.warp_mode == WarpMode::Beats {
        onset::transients(original, BEATS_SENSITIVITY)
    } else {
        Vec::new()
    };
    let map = TimeMap::new(plan.points, plan.end_slope);
    let buffer = warp::render(
        original,
        &map,
        plan.frames,
        audio.warp_mode,
        audio.transpose,
        &transients,
    );
    Stretched {
        tempo: tempo.clone(),
        key: audio.render_key(),
        source: ClipSource::Memory(Arc::new(buffer)),
    }
}

#[cfg(test)]
mod tests {
    use sounder_model::{ClipModel, ClipParams, WarpMarker};

    use super::*;

    fn clip(frames: usize) -> AudioTimelineClip {
        let buffer = Arc::new(AudioBuffer::new(48_000, vec![vec![0.1; frames]]));
        AudioTimelineClip::new(ClipModel {
            source: ClipSource::Memory(buffer),
            sample_rate: 48_000,
            params: ClipParams::full(frames as u64, 0.0, 48_000.0),
        })
    }

    #[test]
    fn render_follows_tempo_markers_and_transpose() {
        let mut audio = clip(48_000);
        let ClipSource::Memory(original) = audio.clip.source.clone() else {
            unreachable!()
        };
        audio.warp = Some(120.0);
        audio.warp_mode = WarpMode::RePitch;
        let done = render(&audio, &original, &ClipTempo::constant(60.0));
        assert_eq!(done.source.frames(), 96_000);
        audio.stretched = Some(done);
        assert!(audio.is_rendered(&ClipTempo::constant(60.0)));
        assert!(!audio.is_rendered(&ClipTempo::constant(90.0)));

        audio.markers = vec![WarpMarker {
            frame: 24_000,
            tick: 1_440.0,
        }];
        assert!(!audio.is_rendered(&ClipTempo::constant(60.0)));
        // 1440 ticks plus 960 ticks for the second half, at 50 frames per tick.
        assert_eq!(
            render(&audio, &original, &ClipTempo::constant(60.0))
                .source
                .frames(),
            120_000
        );

        // A tempo change inside the clip: 120 BPM for 960 ticks (24000
        // frames), then 60 BPM for the rest (960 ticks at 50 frames a tick).
        audio.markers.clear();
        audio.warp_mode = WarpMode::RePitch;
        let tempo = ClipTempo {
            start: 120.0,
            changes: vec![(960.0, 60.0)],
        };
        let done = render(&audio, &original, &tempo);
        assert_eq!(done.source.frames(), 72_000);
        audio.stretched = Some(done);
        assert!(audio.is_rendered(&tempo));
        assert!(!audio.is_rendered(&ClipTempo::constant(120.0)));
        let map = sounder_core::time::TempoTimeline::new(
            48_000.0,
            120.0,
            Default::default(),
            &[(960.0 + 480.0, 60.0)],
            &[],
        );
        assert_eq!(
            audio.clip_tempo(&map, 480.0),
            tempo,
            "the change is 960 ticks after the clip start"
        );

        audio.warp = None;
        audio.transpose = 5.0;
        assert_eq!(
            render(&audio, &original, &ClipTempo::constant(60.0))
                .source
                .frames(),
            48_000
        );
    }
}
