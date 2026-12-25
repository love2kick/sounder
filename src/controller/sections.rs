//! Edits of the song form: move, copy and delete a section with all its
//! content, and delete a time range. See [`sounder_model::sections`].

use sounder_engine::{instrument_model_params, model_params};
use sounder_model::{
    AutomationTarget, DeviceModel, MAX_BARS, Project, Section, SongTime, TrackModel,
};

use super::Controller;

/// The time after the start of a section in which a second jump back goes to
/// the start of the song. It is longer than the pause between two presses, and
/// short enough to hear the start of a section again.
const JUMP_SECONDS: f64 = 1.0;

/// Tell if the values of an automation target hold between the points. A
/// target that is gone does not hold.
pub(super) fn holds(
    track: Option<&TrackModel>,
    devices: &[DeviceModel],
    target: AutomationTarget,
) -> bool {
    let stepped = |params: &[sounder_dsp::ParamInfo], index: usize| {
        params.get(index).is_some_and(|info| !info.steps.is_empty())
    };
    match target {
        AutomationTarget::Device(id, index) => {
            let device = match track {
                Some(track) => track.automation_device(id),
                None => sounder_model::rack::find_device(devices, id),
            };
            device.is_some_and(|device| stepped(model_params(device), index))
        }
        AutomationTarget::Instrument(index) => track
            .and_then(|track| track.instrument.as_ref())
            .is_some_and(|instrument| stepped(instrument_model_params(instrument), index)),
        _ => target.is_toggle(),
    }
}

impl Controller {
    /// Give the sections of the song in time order (see
    /// [`sounder_model::Project::sections`]).
    pub fn sections(&self) -> Vec<Section> {
        self.project.sections(&self.tempo_timeline_48k())
    }

    /// Give the place of a jump back from `tick` (Shift+Space): the start of the
    /// section there. At this start, and before the first section, give the start of
    /// the song.
    ///
    /// `playing` tells that the song plays on: then a place less than
    /// [`JUMP_SECONDS`] after the start counts as the start, for a second press.
    pub fn jump_back(&self, tick: f64, playing: bool) -> f64 {
        let sections = self.sections();
        let Some(start) = sections
            .iter()
            .map(|section| section.start)
            // The engine rounds a position to a sample: it can be before the start.
            .rfind(|start| *start <= tick + 1.0)
        else {
            return 0.0;
        };
        let near = if playing {
            let map = self.tempo_timeline_48k();
            map.samples_to_ticks(map.ticks_to_samples(start) + JUMP_SECONDS * map.sample_rate())
        } else {
            start + 1.0
        };
        if tick < near { 0.0 } else { start }
    }

    /// Move the section `index` with all tracks, automation, tempo points and
    /// locators to the place before the section `before` (the number of
    /// sections is the end of the song). One undo step. Give the section at
    /// its new place, or `None` if it is there already.
    ///
    /// # Errors
    ///
    /// Gives a message if a section does not exist.
    pub fn move_section(&mut self, index: usize, before: usize) -> Result<Option<Section>, String> {
        let count = self.check_section(index, before)?;
        if before == index || before == index + 1 {
            return Ok(None);
        }
        let mut order: Vec<usize> = (0..count).filter(|i| *i != index).collect();
        let place = if before > index { before - 1 } else { before };
        order.insert(place, index);
        self.arrange_sections("Move section", &order);
        Ok(self.sections().get(place).cloned())
    }

    /// Put a copy of the section `index` before the section `before` (see
    /// [`Controller::move_section`]). One undo step. Give the copy.
    ///
    /// # Errors
    ///
    /// Gives a message if a section does not exist.
    pub fn duplicate_section(&mut self, index: usize, before: usize) -> Result<Section, String> {
        let count = self.check_section(index, before)?;
        let sections = self.sections();
        let end =
            sections.last().map_or(0.0, |s| s.end) + sections[index].end - sections[index].start;
        let bars = end / f64::from(self.settings.time_signature.ticks_per_bar());
        if bars > MAX_BARS as f64 {
            return Err(format!("The song would be longer than {MAX_BARS} bars."));
        }
        let mut order: Vec<usize> = (0..count).collect();
        order.insert(before, index);
        self.arrange_sections("Duplicate section", &order);
        self.sections()
            .get(before)
            .cloned()
            .ok_or_else(|| "The copy of the section is not in the song.".to_owned())
    }

    /// Delete the section `index` with its time: all tracks lose the range,
    /// and the later sections move earlier. One undo step. Give the section.
    ///
    /// # Errors
    ///
    /// Gives a message if the section does not exist.
    pub fn delete_section(&mut self, index: usize) -> Result<Section, String> {
        let count = self.check_section(index, index)?;
        let section = self.sections().swap_remove(index);
        let order: Vec<usize> = (0..count).filter(|i| *i != index).collect();
        self.arrange_sections("Delete section", &order);
        Ok(section)
    }

    /// Check a section index and a place. Give the number of sections.
    fn check_section(&self, index: usize, before: usize) -> Result<usize, String> {
        let count = self.sections().len();
        if count == 0 {
            return Err(
                "The song has no sections. Add a locator at the start of each part.".into(),
            );
        }
        if index >= count {
            return Err(format!(
                "Section {} is not in the song. It has the sections 1 to {count}.",
                index + 1
            ));
        }
        if before > count {
            return Err(format!(
                "The place must be before one of the sections 1 to {count}, or the song end."
            ));
        }
        Ok(count)
    }

    fn arrange_sections(&mut self, label: &str, order: &[usize]) {
        self.edit_time(label, |project, time| {
            project.arrange_sections(order, time);
            true
        });
    }

    /// Change the time of the song in one undo step. `edit` tells if it
    /// changed the project. Give the same.
    pub(super) fn edit_time(
        &mut self,
        label: &str,
        edit: impl FnOnce(&mut Project, &SongTime<'_>) -> bool,
    ) -> bool {
        let time = SongTime {
            tempo: self.settings.tempo,
            signature: self.settings.time_signature,
            holds: &holds,
        };
        let mut project = self.project.clone();
        if !edit(&mut project, &time) {
            return false;
        }
        self.checkpoint(label, None);
        self.project = project;
        // A clip can have another tempo at its new place.
        self.tempo_map_changed();
        true
    }
}

#[cfg(test)]
mod tests {
    use sounder_model::{AutomationOwner, ChannelTarget, ClipId, TimelineContent, TrackId};

    use super::*;
    use crate::controller::{NewTrack, offline_controller};

    const BAR: f64 = 3_840.0;

    /// Verse in bars 1 and 2, Drop in bar 3, with a clip in each, a return
    /// automation and a tempo point in the Drop.
    fn song() -> (Controller, TrackId, [ClipId; 2]) {
        let mut c = offline_controller();
        let track = c.add_track(NewTrack::Midi(None), None).unwrap();
        let verse = c.insert_timeline_midi_clip(track, 0.0, 2.0 * BAR).unwrap();
        let drop = c.insert_timeline_midi_clip(track, 2.0 * BAR, BAR).unwrap();
        c.add_locator(0.0, "Verse");
        c.add_locator(2.0 * BAR, "Drop");
        c.add_tempo_point(2.0 * BAR, 140.0, false).unwrap();
        (c, track, [verse, drop])
    }

    fn starts(c: &Controller, track: TrackId) -> Vec<(ClipId, f64)> {
        let clips = &c.project().track(track).unwrap().clips;
        clips.iter().map(|clip| (clip.id, clip.start())).collect()
    }

    fn names(c: &Controller) -> Vec<String> {
        c.sections().into_iter().map(|s| s.name).collect()
    }

    #[test]
    fn a_jump_back_goes_to_the_section_and_then_to_the_song_start() {
        let (mut c, ..) = song();
        // The Drop plays at 140 BPM: one second is 2240 ticks.
        let drop = 2.0 * BAR;
        c.add_locator(BAR, "Fill");
        for (tick, playing, target) in [
            (drop + 100.0, false, drop),
            (drop, false, 0.0),
            (drop + 2_200.0, true, 0.0),
            (drop + 2_300.0, true, drop),
            (9.0 * BAR, true, drop),
            (drop - 0.5, false, 0.0),
            (drop - 2.0, false, BAR),
        ] {
            assert_eq!(c.jump_back(tick, playing), target, "{tick} {playing}");
        }
        // The song starts before its first section.
        c.remove_locator(0).unwrap();
        assert_eq!(c.jump_back(BAR / 2.0, false), 0.0);
        c.remove_locator(0).unwrap();
        c.remove_locator(0).unwrap();
        assert_eq!(c.jump_back(5.0 * BAR, false), 0.0);
    }

    #[test]
    fn a_section_edit_is_one_undo_step_and_undo_gives_the_same_project() {
        let edits: [fn(&mut Controller); 3] = [
            |c| assert_eq!(c.move_section(1, 0).unwrap().unwrap().start, 0.0),
            |c| assert_eq!(c.duplicate_section(0, 2).unwrap().start, 3.0 * BAR),
            |c| assert_eq!(c.delete_section(0).unwrap().name, "Verse"),
        ];
        for edit in edits {
            let (mut c, ..) = song();
            let steps = c.history_labels().0.len();
            let before = c.project_file_text();
            edit(&mut c);
            assert_ne!(c.project_file_text(), before);
            assert_eq!(c.history_labels().0.len(), steps + 1);
            assert!(c.undo().is_ok());
            assert_eq!(c.project_file_text(), before);
        }
    }

    #[test]
    fn a_move_takes_the_clips_the_tempo_and_the_locator() {
        let (mut c, track, [verse, drop]) = song();
        c.move_section(1, 0).unwrap();
        assert_eq!(names(&c), ["Drop", "Verse"]);
        assert_eq!(starts(&c, track), [(drop, 0.0), (verse, BAR)]);
        let map = c.tempo_timeline_48k();
        assert_eq!((map.tempo_at(0.0), map.tempo_at(BAR)), (140.0, 120.0));
        // The place of now is no edit.
        let steps = c.history_labels().0.len();
        assert_eq!(c.move_section(0, 1), Ok(None));
        assert_eq!(c.history_labels().0.len(), steps);
        for (index, before) in [(2, 0), (0, 3)] {
            assert!(c.move_section(index, before).is_err());
        }
    }

    #[test]
    fn a_song_without_locators_tells_what_to_do() {
        let mut c = offline_controller();
        assert!(c.delete_section(0).unwrap_err().contains("Add a locator"));
    }

    #[test]
    fn a_stepped_parameter_holds_and_a_volume_does_not() {
        let (mut c, track, _) = song();
        let target = ChannelTarget::Track(track);
        let owner = AutomationOwner::Track(track);
        let info = |c: &Controller, target| c.target_info(owner.channel(), target).unwrap();
        c.insert_device(
            target,
            None,
            &crate::controller::DeviceChoice::Builtin(sounder_engine::DeviceKind::Delay),
        )
        .unwrap();
        let model = c.project().track(track).unwrap();
        let device = &model.devices[0];
        for index in 0..model_params(device).len() {
            let target = AutomationTarget::Device(device.id, index);
            assert_eq!(
                holds(Some(model), &model.devices, target),
                info(&c, target).scale.holds(),
                "{target}"
            );
        }
        assert!(!holds(
            Some(model),
            &model.devices,
            AutomationTarget::Volume
        ));
        assert!(holds(Some(model), &model.devices, AutomationTarget::Mute));
    }

    #[test]
    fn a_stretch_turns_warp_on_in_one_undo_step_and_tells_it() {
        let mut c = offline_controller();
        let track = c.add_track(NewTrack::Audio, None).unwrap();
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("demo/audio/vocal_word_up.wav");
        c.add_clip_from_file(track, path, 0.0).unwrap();
        assert!(c.wait_for_imports(std::time::Duration::from_secs(20)));
        let id = c.project().track(track).unwrap().clips[0].id;
        let state = |c: &Controller| {
            let (_, clip) = c.project().clip(id).unwrap();
            let TimelineContent::Audio(audio) = &clip.content else {
                panic!("an audio clip");
            };
            (audio.warp.is_some(), clip.end_on(&c.tempo_timeline_48k()))
        };
        if state(&c).0 {
            c.set_warp(id, None).unwrap();
        }
        c.take_notices();
        let (_, end) = state(&c);
        let steps = c.history_labels().0.len();
        c.stretch_clip(id, 1.5).unwrap();
        let (warped, stretched) = state(&c);
        assert!(warped);
        assert!((stretched - 1.5 * end).abs() < 1.0, "{stretched} {end}");
        assert_eq!(c.history_labels().0.len(), steps + 1);
        assert!(c.take_notices().iter().any(|n| n.text.contains("Warp on")));
        assert!(c.undo().is_ok());
        let (warped, old) = state(&c);
        assert!(!warped && (old - end).abs() < 1e-6);
        assert!(c.stretch_clip(ClipId(999), 0.5).is_err());
    }
}
