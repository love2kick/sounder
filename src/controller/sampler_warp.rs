//! "Loop follows the tempo" for the sampler: a warped sample plays its warp
//! render for the project tempo.
//!
//! The warp queue renders the sample like a timeline clip (see
//! [`super::warp_queue`]). Until the render for a new tempo is ready, the
//! sampler plays the render of the old tempo: the pitch stays, only the
//! length is off for a moment. Each key still changes the pitch of the
//! render, as without warp.

use std::sync::Arc;

use sounder_model::{
    AudioTimelineClip, ClipModel, ClipParams, ClipSource, ClipTempo, InstrumentKind, SampleRender,
    SampleWarp, SamplerSample, Stretched, TrackId, WARP_TEMPO_RANGE,
};

use super::{Controller, NoticeKind};

/// Give the audio clip that the warp render of a sampler sample uses: the
/// whole sample with the warp of the sample. `None` without warp.
fn sample_clip(sample: &SamplerSample) -> Option<AudioTimelineClip> {
    let warp = sample.warp?;
    let buffer = &sample.buffer;
    let rate = buffer.sample_rate();
    let clip = ClipModel {
        source: ClipSource::Memory(Arc::clone(buffer)),
        sample_rate: rate,
        params: ClipParams::full(buffer.frames() as u64, 0.0, rate as f32),
    };
    Some(AudioTimelineClip {
        warp: Some(warp.tempo),
        warp_mode: warp.mode,
        ..AudioTimelineClip::new(clip)
    })
}

impl Controller {
    /// Put `sample` into sample `index` of the instrument of `track` without
    /// an undo step, for the tests of other modules.
    #[cfg(test)]
    pub(crate) fn set_sample_for_test(
        &mut self,
        track: TrackId,
        index: usize,
        sample: SamplerSample,
    ) {
        if let Some(instrument) = self
            .project
            .track_mut(track)
            .and_then(|t| t.instrument.as_mut())
        {
            instrument.set_sample(index, Some(sample));
        }
        self.rebuild_graph();
    }

    /// Check that `track` has a sampler with a sample at `index`.
    fn sampler_sample(&self, track: TrackId, index: usize) -> Result<&SamplerSample, String> {
        let instrument = self
            .project
            .track(track)
            .and_then(|t| t.instrument.as_ref())
            .filter(|i| i.kind == InstrumentKind::Sampler)
            .ok_or_else(|| format!("Track {track} has no sampler. Add a sampler first."))?;
        instrument.sample(index).ok_or_else(|| {
            format!(
                "The sampler of track {track} has no sample {}. Load a sample first.",
                index + 1
            )
        })
    }

    /// Set the warp of sample `index` of the sampler of `track`: the sample
    /// follows the project tempo ("Loop follows the tempo"), or plays at its
    /// own speed (`None`). One undo step. A drag of the tempo field is one step.
    ///
    /// # Errors
    ///
    /// Gives a message if the track has no sampler with this sample, or the
    /// tempo is not 20 to 999 BPM.
    pub fn set_sample_warp(
        &mut self,
        track: TrackId,
        index: usize,
        warp: Option<SampleWarp>,
    ) -> Result<(), String> {
        let old = self.sampler_sample(track, index)?.warp;
        if let Some(warp) = warp
            && !WARP_TEMPO_RANGE.contains(&warp.tempo)
        {
            return Err(format!(
                "{:.1} BPM is not a tempo. Give 20 to 999 BPM.",
                warp.tempo
            ));
        }
        // A drag of the tempo is one step. On and off are steps of their own.
        let merge = format!("sample warp {track} {index}");
        let merge = (old.is_some() && warp.is_some()).then_some(merge.as_str());
        self.checkpoint("Sampler warp", merge);
        if let Some(sample) = self
            .project
            .track_mut(track)
            .and_then(|t| t.instrument.as_mut())
            .and_then(|i| i.samples.get_mut(index))
            .and_then(Option::as_mut)
        {
            sample.warp = warp;
            // A render of other warp settings is not used. The old render
            // plays on while the tempo is the same settings.
            if sample.render.as_ref().is_some_and(|r| Some(r.warp) != warp) {
                sample.render = None;
            }
        }
        self.refresh_warp();
        self.rebuild_graph();
        Ok(())
    }

    /// Turn "Loop follows the tempo" on for sample `index` of the sampler of
    /// `track` with the original tempo of the sample: the tempo in the file
    /// name, a clear beat, else the length rule. A notice tells the tempo.
    /// Give the tempo.
    ///
    /// # Errors
    ///
    /// Gives a message if the track has no sampler with this sample.
    pub fn turn_sample_warp_on(&mut self, track: TrackId, index: usize) -> Result<f64, String> {
        let sample = self.sampler_sample(track, index)?;
        let name = sample
            .file
            .as_ref()
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .unwrap_or("sample")
            .to_owned();
        let buffer = Arc::clone(&sample.buffer);
        let seconds = buffer.frames() as f64 / f64::from(buffer.sample_rate().max(1));
        let found =
            crate::sample_info::warp_tempo(&name, seconds, Some(&buffer), self.settings.tempo);
        let warp = SampleWarp {
            tempo: found.bpm(),
            mode: crate::sample_info::loop_warp_mode(&name),
        };
        self.set_sample_warp(track, index, Some(warp))?;
        self.notice(NoticeKind::Info, found.message());
        Ok(warp.tempo)
    }

    /// Give the warp render jobs of the sampler samples with warp that have
    /// no render for the current tempo: (track, sample index, source, clip).
    pub(super) fn sample_warp_jobs(&self) -> Vec<(TrackId, usize, AudioTimelineClip)> {
        let tempo = ClipTempo::constant(self.play_tempo());
        let mut jobs = Vec::new();
        for track in self.project.tracks() {
            let Some(instrument) = track
                .instrument
                .as_ref()
                .filter(|i| i.kind == InstrumentKind::Sampler)
            else {
                continue;
            };
            for (index, sample) in instrument.samples.iter().enumerate() {
                let Some(sample) = sample else { continue };
                let (Some(warp), Some(audio)) = (sample.warp, sample_clip(sample)) else {
                    continue;
                };
                let rendered = sample
                    .render
                    .as_ref()
                    .is_some_and(|r| r.fits(&warp, self.play_tempo()));
                if !rendered && sample.buffer.frames() > 0 && audio.render_key_for(&tempo) != 0 {
                    jobs.push((track.id, index, audio));
                }
            }
        }
        jobs
    }

    /// Use a finished warp render of sample `index` of the sampler of
    /// `track`. A render for an old tempo, old settings or an old sample is
    /// not used. Give `true` if the sample took the render.
    pub(super) fn take_sample_render(
        &mut self,
        track: TrackId,
        index: usize,
        original: &Arc<sounder_core::buffer::AudioBuffer>,
        stretched: &Stretched,
    ) -> bool {
        let ClipSource::Memory(buffer) = &stretched.source else {
            return false;
        };
        let tempo = self.play_tempo();
        let mut taken = false;
        self.apply_everywhere(|project| {
            let Some(sample) = project
                .track_mut(track)
                .and_then(|t| t.instrument.as_mut())
                .and_then(|i| i.samples.get_mut(index))
                .and_then(Option::as_mut)
            else {
                return;
            };
            let fits = sample_clip(sample).is_some_and(|audio| {
                audio.render_key_for(&stretched.tempo) == stretched.key
                    && stretched.tempo == ClipTempo::constant(tempo)
                    && Arc::ptr_eq(&sample.buffer, original)
            });
            if let (true, Some(warp)) = (fits, sample.warp) {
                sample.render = Some(SampleRender {
                    tempo,
                    warp,
                    buffer: Arc::clone(buffer),
                });
                taken = true;
            }
        });
        taken
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use sounder_core::buffer::AudioBuffer;
    use sounder_core::warp::WarpMode;

    use super::*;
    use crate::controller::{InstrumentChoice, NewTrack, offline_controller};

    /// A click loop of 2 s (one bar at 120 BPM): one click on each beat.
    fn click_loop(rate: u32) -> AudioBuffer {
        let frames = rate as usize * 2;
        let mut samples = vec![0.0; frames];
        for beat in 0..4 {
            let at = beat * frames / 4;
            for (i, s) in samples[at..at + 200].iter_mut().enumerate() {
                *s = (i as f32 * 0.3).sin() * 0.8;
            }
        }
        AudioBuffer::new(rate, vec![samples])
    }

    fn sampler_track(controller: &mut Controller, buffer: AudioBuffer) -> TrackId {
        let choice = InstrumentChoice::Builtin(InstrumentKind::Sampler);
        let track = controller
            .add_track(NewTrack::Midi(Some(choice)), None)
            .unwrap();
        let sample = SamplerSample::new(Arc::new(buffer), Some("/loops/clicks_120.wav".into()));
        controller
            .project
            .track_mut(track)
            .and_then(|t| t.instrument.as_mut())
            .unwrap()
            .set_sample(0, Some(sample));
        track
    }

    fn sample_of(controller: &Controller, track: TrackId) -> SamplerSample {
        let track = controller.project().track(track).unwrap();
        track
            .instrument
            .as_ref()
            .unwrap()
            .sample(0)
            .unwrap()
            .clone()
    }

    /// Wait for a render of the sample for `tempo` BPM.
    fn wait_for_render(controller: &mut Controller, track: TrackId, tempo: f64) -> SampleRender {
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            controller.handle_warp_results();
            if let Some(render) = sample_of(controller, track)
                .render
                .filter(|r| r.tempo == tempo)
            {
                return render;
            }
            assert!(Instant::now() < until, "no render for {tempo} BPM");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn warp_on_takes_the_name_tempo_and_renders_for_the_project_tempo() {
        let mut controller = offline_controller();
        let track = sampler_track(&mut controller, click_loop(48_000));
        let bpm = controller.turn_sample_warp_on(track, 0).unwrap();
        assert_eq!(bpm, 120.0);
        let render = wait_for_render(&mut controller, track, 120.0);
        assert_eq!(render.buffer.frames(), 96_000, "120 BPM keeps the length");

        controller.set_tempo(150.0);
        let render = wait_for_render(&mut controller, track, 150.0);
        // 150 BPM: the loop is 4/5 as long.
        let frames = render.buffer.frames() as i64;
        assert!((frames - 76_800).abs() < 100, "{frames}");
    }

    /// D213: a finished render stayed in the list. Another sample with the same settings then
    /// hid that the first one needs its render again.
    #[test]
    fn a_finished_render_does_not_hold_back_the_next_one() {
        let mut c = offline_controller();
        let first = sampler_track(&mut c, click_loop(48_000));
        let second = sampler_track(&mut c, click_loop(48_000));
        let warp = SampleWarp {
            tempo: 100.0,
            mode: WarpMode::Beats,
        };
        c.set_sample_warp(first, 0, Some(warp)).unwrap();
        let tempo = c.play_tempo();
        wait_for_render(&mut c, first, tempo);
        assert_eq!(c.warp_renders_pending(), 0);
        c.set_sample_warp(first, 0, None).unwrap();
        c.set_sample_warp(second, 0, Some(warp)).unwrap();
        c.set_sample_warp(first, 0, Some(warp)).unwrap();
        assert_eq!(c.warp_renders_pending(), 2);
        wait_for_render(&mut c, first, tempo);
        wait_for_render(&mut c, second, tempo);
    }

    #[test]
    fn warp_off_plays_the_sample_and_an_undo_brings_warp_back() {
        let mut controller = offline_controller();
        let track = sampler_track(&mut controller, click_loop(48_000));
        let warp = SampleWarp {
            tempo: 100.0,
            mode: WarpMode::Beats,
        };
        controller.set_sample_warp(track, 0, Some(warp)).unwrap();
        controller.set_sample_warp(track, 0, None).unwrap();
        assert_eq!(sample_of(&controller, track).warp, None);
        controller.undo().unwrap();
        assert_eq!(sample_of(&controller, track).warp, Some(warp));
        let slow = SampleWarp { tempo: 5.0, ..warp };
        assert!(controller.set_sample_warp(track, 0, Some(slow)).is_err());
        assert!(controller.set_sample_warp(track, 3, Some(warp)).is_err());
    }
}
