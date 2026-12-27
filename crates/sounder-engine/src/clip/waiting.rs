//! The short path of a clip that is silent: before its start and after its end.
//!
//! A track can have some hundreds of clips on the timeline, for example the repeats of a short sample
//! that "Make song" wrote. At most one or two of them sound, so all others must cost nearly
//! nothing for each sample.

use super::{ClipPlayer, TransportFrame};

impl TransportFrame {
    /// Tell if both frames are in one part of the transport: no jump, start, stop or change of
    /// the tempo between them.
    pub(crate) fn is_steady_with(&self, other: &Self) -> bool {
        self.playing == other.playing
            && self.generation == other.generation
            && self.tempo_generation == other.tempo_generation
            && self.samples_per_tick == other.samples_per_tick
    }
}

impl ClipPlayer {
    /// Move a clip that waits or has ended one sample on, and give `true`. Give `false` when the
    /// clip can sound or something changed: then [`ClipPlayer::next_frame`] does the full work,
    /// with the same result.
    #[inline]
    pub(super) fn skip_silent_frame(&mut self, transport: &TransportFrame) -> bool {
        self.skip_silent_frames(transport, 1)
    }

    /// Do the work of [`ClipPlayer::next_frame`] for `count` frames of one steady part of the
    /// transport, when the clip is silent in all of them. Give `false`, and do nothing, when it is not.
    pub(crate) fn skip_silent_frames(&mut self, transport: &TransportFrame, count: usize) -> bool {
        let voice = &self.current;
        let before = voice.frame + count as i64 <= 0;
        // The end of a loop can depend on the tempo: a loop does the full work.
        let after = !self.params.looped && voice.frame >= self.params.content_frames() as i64;
        let skips = (before || after)
            && self.generation == Some(transport.generation)
            && self.tempo_generation == transport.tempo_generation
            && transport.playing
            && self.playing
            && voice.frac == 0.0
            && voice.stretch.is_none()
            && voice.envelope.current() == 1.0
            && voice.envelope.is_still()
            && !self.fading.is_active()
            && self.handover.as_ref().is_none_or(|h| !h.voice.is_active())
            && (self.timeline.is_some()
                || (self.render_samples_per_tick)
                    .is_none_or(|render| render / transport.samples_per_tick == 1.0));
        if skips {
            self.current.frame += count as i64;
        }
        skips
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sounder_core::buffer::AudioBuffer;
    use sounder_model::{ClipParams, ClipSource};

    use super::*;

    const RATE: f64 = 48_000.0;

    /// A clip of 1000 frames at 100 ticks (2500 frames at 120 BPM and 960 ticks in a beat).
    fn player(params: impl Fn(&mut ClipParams)) -> ClipPlayer {
        let samples = (0..1_000).map(|i| (i as f32 * 0.05).sin()).collect();
        let source = ClipSource::Memory(Arc::new(AudioBuffer::new(48_000, vec![samples])));
        let mut settings = ClipParams::full(1_000, 100.0, RATE as f32);
        params(&mut settings);
        ClipPlayer::new(source, settings, RATE as f32)
    }

    /// A part is skipped only when the clip is silent in all its frames.
    #[test]
    fn a_part_with_sound_is_not_skipped() {
        let mut player = player(|_| {});
        let transport = TransportFrame {
            playing: true,
            position: 0.0,
            samples_per_tick: 25.0,
            generation: 1,
            tempo_generation: 0,
            loop_start: None,
            read_ahead: 0.0,
        };
        assert!(
            !player.skip_silent_frames(&transport, 1),
            "it must sync first"
        );
        player.next_frame(&transport);
        assert_eq!(player.current.frame, -2_499);
        assert!(!player.skip_silent_frames(&transport, 2_500));
        assert!(player.skip_silent_frames(&transport, 2_499));
        assert!(
            !player.skip_silent_frames(&transport, 1),
            "the first frame sounds"
        );
        for _ in 0..1_000 {
            player.next_frame(&transport);
        }
        assert!(player.skip_silent_frames(&transport, 512));
        assert_eq!(player.current.frame, 1_512);
    }

    /// The short path gives the same samples as the full work: with a jump back, a stop, a tempo
    /// change, a loop and a render of another tempo.
    #[test]
    fn the_short_path_has_the_same_samples() {
        let mut skipped = 0;
        for (looped, render) in [(false, None), (true, None), (false, Some(120.0))] {
            let make = || {
                let mut player = player(|p| {
                    p.looped = looped;
                    p.loop_length = 70.0;
                });
                player.set_render_tempo(render, false);
                player
            };
            let (mut short, mut full) = (make(), make());
            let (mut position, mut generation, mut tempo_generation) = (0.0, 1, 0);
            let mut rate = 25.0;
            let mut sound = 0.0_f32;
            for frame in 0..24_000 {
                match frame {
                    3_000 | 9_000 => (position, generation) = (40.0, generation + 1),
                    6_000 => (rate, tempo_generation) = (24.0, 1),
                    7_000 => (position, generation) = (0.0, generation + 1),
                    _ => {}
                }
                let transport = TransportFrame {
                    playing: !(12_000..12_500).contains(&frame),
                    position,
                    samples_per_tick: rate,
                    generation,
                    tempo_generation,
                    loop_start: None,
                    read_ahead: 0.0,
                };
                let before = short.current.frame;
                let expected = full.full_frame(&transport);
                assert_eq!(short.next_frame(&transport), expected, "frame {frame}");
                assert_eq!(short.current.frame, full.current.frame, "frame {frame}");
                let still = short.current.frame == before + 1 && expected == (0.0, 0.0);
                skipped += u32::from(still);
                sound = sound.max(expected.0.abs());
                if transport.playing {
                    position += 1.0 / rate;
                }
            }
            assert!(sound > 0.9);
        }
        assert!(skipped > 20_000, "{skipped}");
    }
}
