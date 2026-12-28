//! Warp of audio clips: on, off, the original tempo and its length in bars.

use sounder_model::{
    AudioTimelineClip, ClipId, ClipSource, ClipTempo, Project, TimelineContent, WARP_TEMPO_RANGE,
};

use crate::controller::undo::Step;
use crate::controller::{ClipRef, Controller, NoticeKind};

impl Controller {
    /// Turn warp on with the original tempo `bpm` of the audio, or off (`None`).
    ///
    /// With warp, the clip follows the project tempo. A stretch in a worker
    /// thread makes the audio for the tempo: until it is ready, the engine
    /// stretches the audio in real time. A clip that streams from disk always
    /// plays the real-time stretch. The changes of one clip within a short
    /// time (a drag of the BPM field) make one undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not an audio clip, or the tempo is not valid.
    pub fn set_warp(&mut self, id: ClipId, bpm: Option<f64>) -> Result<(), String> {
        let (_, clip) = self
            .project
            .clip(id)
            .ok_or_else(|| format!("Clip {id} is gone. Select another clip."))?;
        let TimelineContent::Audio(audio) = &clip.content else {
            return Err("Warp is for audio clips only.".into());
        };
        if let Some(bpm) = bpm
            && !WARP_TEMPO_RANGE.contains(&bpm)
        {
            return Err("The original tempo must be 20 to 999 BPM.".into());
        }
        // Only a change of the tempo merges with a drag: "Warp off" or "on" is its own step (D75).
        let merge = (audio.warp.is_some() && bpm.is_some()).then(|| format!("warp clip {id}"));
        self.clip_track(id)?;
        self.edit(Step::quiet("Warp").merge(merge), |project| {
            set_clip_warp(project, id, bpm);
        });
        self.refresh_warp();
        self.rebuild_graph();
        Ok(())
    }

    /// Turn warp on with the original tempo of the audio (see
    /// [`crate::sample_info::warp_tempo`]): the tempo in the file name, a
    /// clear beat, else the length rule. A notice tells the tempo and how
    /// Sounder found it. Give the tempo.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not an audio clip.
    pub fn turn_warp_on(&mut self, id: ClipId) -> Result<f64, String> {
        let (_, clip) = self
            .project
            .clip(id)
            .ok_or_else(|| format!("Clip {id} is gone. Select another clip."))?;
        let TimelineContent::Audio(audio) = &clip.content else {
            return Err("Warp is for audio clips only.".into());
        };
        let name = clip
            .file
            .as_ref()
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .unwrap_or(&clip.name);
        let found = clip_warp_tempo(name, audio, self.settings.tempo);
        self.set_warp(id, Some(found.bpm()))?;
        self.notice(NoticeKind::Info, found.message());
        Ok(found.bpm())
    }

    /// Turn warp of the audio clips `ids` on (with the tempo of each audio,
    /// see [`Controller::turn_warp_on`]) or off. One undo step and one notice
    /// for all clips. MIDI clips stay as they are.
    ///
    /// # Errors
    ///
    /// Gives a message if no clip of `ids` is an audio clip.
    pub fn set_clips_warp(&mut self, ids: &[ClipId], on: bool) -> Result<(), String> {
        let tempo = self.settings.tempo;
        let changes: Vec<(ClipId, Option<f64>)> = ids
            .iter()
            .filter_map(|&id| {
                let (_, clip) = self.project.clip(id)?;
                let TimelineContent::Audio(audio) = &clip.content else {
                    return None;
                };
                let name = (clip.file.as_ref())
                    .and_then(|path| path.file_name())
                    .and_then(|name| name.to_str())
                    .unwrap_or(&clip.name);
                let bpm = on.then(|| clip_warp_tempo(name, audio, tempo).bpm());
                Some((id, bpm))
            })
            .collect();
        if changes.is_empty() {
            return Err("Select an audio clip: warp is for audio clips only.".into());
        }
        let label = if on { "Warp on" } else { "Warp off" };
        self.edit(Step::quiet(label), |project| {
            for &(id, bpm) in &changes {
                set_clip_warp(project, id, bpm);
            }
        });
        let count = changes.len();
        let text = match (on, count) {
            (true, 1) => "Warp on: the clip follows the project tempo.".to_owned(),
            (true, _) => format!("Warp on for {count} clips: they follow the project tempo."),
            (false, 1) => "Warp off: the clip plays at its own speed.".to_owned(),
            (false, _) => format!("Warp off for {count} clips: they play at their own speed."),
        };
        self.notice(NoticeKind::Info, text);
        self.refresh_warp();
        self.rebuild_graph();
        Ok(())
    }

    /// Turn warp on so that the content of an audio clip is `bars` bars long
    /// at the time signature of the project. Give the original tempo.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not an audio clip, or the tempo for
    /// `bars` is outside 20 to 999 BPM.
    pub fn set_warp_bars(&mut self, clip: ClipRef, bars: f64) -> Result<f64, String> {
        if !(bars.is_finite() && bars > 0.0) {
            return Err("Give the length in bars as a number above 0.".into());
        }
        let audio = match clip {
            ClipRef::Timeline(id) => match self.project.clip(id).map(|(_, c)| &c.content) {
                Some(TimelineContent::Audio(audio)) => audio,
                Some(_) => return Err("Warp is for audio clips only.".into()),
                None => return Err(format!("Clip {id} is gone. Select another clip.")),
            },
            ClipRef::Slot(track, scene) => self.slot_audio(track, scene)?,
        };
        let p = &audio.clip.params;
        let seconds = p.source_end.saturating_sub(p.source_start) as f64
            / f64::from(audio.clip.sample_rate.max(1));
        let signature = self.settings.time_signature;
        let quarters = f64::from(signature.ticks_per_bar())
            / f64::from(sounder_core::time::TICKS_PER_QUARTER)
            * bars;
        // The exact tempo: a loop must not drift. The answer is for people.
        let bpm = quarters * 60.0 / seconds.max(1e-3);
        if !WARP_TEMPO_RANGE.contains(&bpm) {
            return Err(format!(
                "{bars} bars give {bpm:.1} BPM. The original tempo must be 20 to 999 BPM."
            ));
        }
        match clip {
            ClipRef::Timeline(id) => self.set_warp(id, Some(bpm))?,
            ClipRef::Slot(track, scene) => self.set_slot_warp(track, scene, Some(bpm))?,
        }
        Ok((bpm * 100.0).round() / 100.0)
    }

    /// Turn warp on or off for the loops of later imports. See
    /// [`crate::sample_info::loop_tempo`].
    pub fn set_warp_new_loops(&mut self, on: bool) {
        self.timeline.warp_new_loops = on;
    }

    /// Give the warp of a new clip from the file `name`: the loop
    /// tempo and the warp mode, or `None` for a one-shot or with the setting
    /// "Warp new loops" off. A clip that streams from disk gets the real-time
    /// stretch of the engine.
    pub(in crate::controller) fn new_loop_warp(
        &self,
        name: &str,
        loop_tempo: Option<f64>,
    ) -> Option<(f64, sounder_core::warp::WarpMode)> {
        let tempo = loop_tempo.filter(|bpm| WARP_TEMPO_RANGE.contains(bpm))?;
        self.timeline
            .warp_new_loops
            .then(|| (tempo, crate::sample_info::loop_warp_mode(name)))
    }

    /// Give the project tempo over an audio clip that starts at `start`
    /// (ticks). A warped clip renders for it.
    pub fn clip_tempo(&self, audio: &AudioTimelineClip, start: f64) -> ClipTempo {
        audio.clip_tempo(&self.tempo_timeline(48_000.0), start)
    }
}

/// Set the original tempo of an audio clip, or turn its warp off (`None`).
fn set_clip_warp(project: &mut Project, id: ClipId, bpm: Option<f64>) {
    project.change_clip(id, |clip| {
        if let TimelineContent::Audio(audio) = &mut clip.content {
            audio.warp = bpm;
        }
    });
}

/// Give the original tempo of an audio clip from the file `name` for
/// "Warp" (see [`crate::sample_info::warp_tempo`]). The length rule uses the
/// part of the audio that the clip plays.
pub(in crate::controller) fn clip_warp_tempo(
    name: &str,
    audio: &AudioTimelineClip,
    project_tempo: f64,
) -> crate::sample_info::WarpTempo {
    let params = &audio.clip.params;
    let frames = params.source_end.saturating_sub(params.source_start);
    let seconds = frames as f64 / f64::from(audio.clip.sample_rate.max(1));
    let buffer = match &audio.clip.source {
        ClipSource::Memory(buffer) => Some(buffer.as_ref()),
        ClipSource::Stream(_) => None,
    };
    crate::sample_info::warp_tempo(name, seconds, buffer, project_tempo)
}
