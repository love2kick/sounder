//! Drum machine functions: kits, pad samples, pad preview and the step view.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use sounder_dsp::drums::{self, NOTE, PADS, pad_param};
use sounder_model::{
    InstrumentKind, MidiClip, Note, SamplerSample, SlotClip, SlotModel, StepSettings, TrackId,
};

use sounder_engine::Command;

use super::{ClipRef, Controller, NoticeKind};
use crate::importer::ImportKind;
use crate::kit::{self, Kit};

impl Controller {
    /// Give the MIDI note of each pad of the drum machine of a track, or `None`
    /// if the track has no drum machine.
    pub fn pad_notes(&self, track: TrackId) -> Option<[u8; PADS]> {
        let instrument = self.project.track(track)?.instrument.as_ref()?;
        if instrument.kind != InstrumentKind::Drums {
            return None;
        }
        Some(std::array::from_fn(|pad| {
            let note = instrument.params.get(pad_param(pad, NOTE)).copied();
            note.map_or(drums::FIRST_NOTE + pad as u8, |n| {
                n.round().clamp(0.0, 127.0) as u8
            })
        }))
    }

    /// Give the note repeat step of a track in ticks, or `None` if the repeat is off.
    pub fn note_repeat(&self, track: TrackId) -> Option<f64> {
        self.note_repeat
            .filter(|&(id, _)| id == track)
            .map(|(_, rate)| rate)
    }

    /// Turn the note repeat of a MIDI track on with a step length in ticks,
    /// or off (`None`). Only one track repeats: the repeat of another track
    /// stops. The setting is not part of the project and has no undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the track is not a MIDI track.
    pub fn set_note_repeat(&mut self, track: TrackId, rate: Option<f64>) -> Result<(), String> {
        self.midi_track(track)?;
        if let Some((old, _)) = self.note_repeat.take() {
            self.send(Command::NoteRepeat(old, 0.0));
        }
        if let Some(rate) = rate.filter(|r| *r >= 1.0) {
            self.note_repeat = Some((track, rate));
            self.send(Command::NoteRepeat(track, rate));
        }
        Ok(())
    }

    /// Play a pad of the drum machine of a track, or end it (velocity 0).
    pub fn preview_pad(&mut self, track: TrackId, pad: usize, velocity: u8) {
        if let Some(note) = self
            .pad_notes(track)
            .and_then(|notes| notes.get(pad).copied())
        {
            // A pad plays like the MIDI input: it repeats, and the keys track or an armed track records it.
            self.send(Command::PadNote(track, note.min(127), velocity.min(127)));
        }
    }

    /// Load a kit file into the drum machine of a track. One undo step.
    ///
    /// The parameters change at once. The samples load in the background.
    ///
    /// # Errors
    ///
    /// Gives a message if the track has no drum machine, the file is not a
    /// kit, or the audio output does not run.
    pub fn load_kit(&mut self, track: TrackId, path: &Path) -> Result<(), String> {
        self.pad_notes(track)
            .ok_or_else(|| format!("Track {track} has no drum machine."))?;
        let kit = kit::read_kit(path)?;
        self.checkpoint("Load kit", None);
        let infos = drums::params();
        let Some(instrument) = self
            .project
            .track_mut(track)
            .and_then(|t| t.instrument.as_mut())
        else {
            return Ok(());
        };
        instrument.params = infos
            .iter()
            .enumerate()
            .map(|(index, info)| info.clamp(kit.params.get(index).copied().unwrap_or(info.default)))
            .collect();
        let files = self.put_kit_samples(track, kit.samples);
        self.rebuild_graph();
        self.import_kit_samples(track, files);
        Ok(())
    }

    /// Give the drum machine of a track the samples of a kit: a pad keeps
    /// no old sample. The samples have no audio yet: give the files to
    /// [`Self::import_kit_samples`] after the graph build.
    pub(super) fn put_kit_samples(
        &mut self,
        track: TrackId,
        samples: Vec<Option<PathBuf>>,
    ) -> Vec<(usize, PathBuf)> {
        let rate = self.import_rate();
        let Some(instrument) = self
            .project
            .track_mut(track)
            .and_then(|t| t.instrument.as_mut())
        else {
            return Vec::new();
        };
        instrument.samples = vec![None; PADS];
        let files: Vec<(usize, PathBuf)> = samples
            .into_iter()
            .take(PADS)
            .enumerate()
            .filter_map(|(pad, file)| file.map(|file| (pad, file)))
            .collect();
        for (pad, file) in &files {
            instrument.set_sample(
                *pad,
                Some(SamplerSample {
                    buffer: Arc::new(sounder_core::buffer::AudioBuffer::new(rate, Vec::new())),
                    file: Some(file.clone()),
                    warp: None,
                    render: None,
                }),
            );
        }
        files
    }

    /// Load the pad samples `files` of a track in the background (off the audio thread).
    pub(super) fn import_kit_samples(&mut self, track: TrackId, files: Vec<(usize, PathBuf)>) {
        let rate = self.import_rate();
        for (pad, file) in files {
            self.importer
                .start(file, ImportKind::ReloadSample(track, pad), rate);
        }
    }

    /// Give the pad samples of the drum machine of a track as a kit gives
    /// them, or `None` if the track has no drum machine.
    pub(super) fn pad_samples(&self, track: TrackId) -> Option<Vec<Option<PathBuf>>> {
        self.pad_notes(track)?;
        let instrument = self.project.track(track)?.instrument.as_ref()?;
        Some(
            (0..PADS)
                .map(|pad| instrument.sample(pad).and_then(|s| s.file.clone()))
                .collect(),
        )
    }

    /// Save the drum machine of a track as a kit file.
    ///
    /// # Errors
    ///
    /// Gives a message if the track has no drum machine or the file cannot be written.
    pub fn save_kit(&mut self, track: TrackId, path: &Path) -> Result<(), String> {
        self.pad_notes(track)
            .ok_or_else(|| format!("Track {track} has no drum machine."))?;
        let instrument = self
            .project
            .track(track)
            .and_then(|t| t.instrument.as_ref())
            .ok_or_else(|| format!("Track {track} has no drum machine."))?;
        let kit = Kit {
            params: instrument.params.clone(),
            samples: self.pad_samples(track).unwrap_or_default(),
        };
        kit::write_kit(path, &kit)?;
        self.notice(
            NoticeKind::Info,
            format!("Saved the kit {}", path.display()),
        );
        Ok(())
    }

    /// Copy a drum pad onto another pad: all parameters except the note, and
    /// the sample. The pads can be on different tracks. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if a track has no drum machine or a pad does not exist.
    pub fn copy_pad(
        &mut self,
        (from_track, from): (TrackId, usize),
        (to_track, to): (TrackId, usize),
    ) -> Result<(), String> {
        if from >= PADS || to >= PADS {
            return Err(format!("Pads are 1 to {PADS}."));
        }
        let source = self
            .pad_notes(from_track)
            .and(self.project.track(from_track))
            .and_then(|t| t.instrument.as_ref())
            .ok_or_else(|| format!("Track {from_track} has no drum machine."))?;
        let values: Vec<f32> = source.params[pad_param(from, 0)..][..drums::PAD_PARAMS].to_vec();
        let sample = source.sample(from).cloned();
        self.pad_notes(to_track)
            .ok_or_else(|| format!("Track {to_track} has no drum machine."))?;
        self.checkpoint("Copy pad", None);
        if let Some(instrument) = self
            .project
            .track_mut(to_track)
            .and_then(|t| t.instrument.as_mut())
        {
            for (param, value) in values.into_iter().enumerate().filter(|(p, _)| *p != NOTE) {
                if let Some(slot) = instrument.params.get_mut(pad_param(to, param)) {
                    *slot = value;
                }
            }
            instrument.set_sample(to, sample);
        }
        self.rebuild_graph();
        Ok(())
    }

    /// Put an empty looped MIDI clip of one bar into a slot of a MIDI track. One undo step.
    ///
    /// A clip on a drum machine track gets step view settings of 16 steps (1/16 notes).
    ///
    /// # Errors
    ///
    /// Gives a message if the track is not a MIDI track or the slot does not exist.
    pub fn insert_midi_clip(&mut self, track: TrackId, scene: usize) -> Result<(), String> {
        self.require_midi_track(track)?;
        let bar = f64::from(self.settings().time_signature.ticks_per_bar());
        let mut clip = MidiClip::new(Vec::new(), bar, true);
        if self.pad_notes(track).is_some() {
            clip = clip.with_steps(Vec::new(), bar, StepSettings::new(bar / 16.0));
        }
        self.checkpoint("Insert MIDI clip", None);
        let slot = SlotModel::new("MIDI clip", None, SlotClip::Midi(Arc::new(clip)));
        if self.project.set_slot(track, scene, Some(slot)).is_none() {
            return Err(format!("Slot {} does not exist.", scene + 1));
        }
        self.rebuild_graph();
        Ok(())
    }

    /// Give the step view settings of a MIDI clip on a drum track: the clip
    /// settings, or 1/16 steps if the step view did not edit the clip yet.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not a MIDI clip on a drum track.
    pub fn step_settings(&self, clip: ClipRef) -> Result<(StepSettings, [u8; PADS]), String> {
        let (track, midi) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        let notes = self
            .pad_notes(track)
            .ok_or_else(|| format!("Track {track} has no drum machine."))?;
        let settings = midi.steps().cloned().unwrap_or_else(|| {
            StepSettings::new(f64::from(sounder_core::time::TICKS_PER_QUARTER) / 4.0)
        });
        Ok((settings, notes))
    }

    /// Set step `index` of pad `pad` in a MIDI clip on a drum track, or clear
    /// it (`velocity` 0). One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not a MIDI clip on a drum track, or the step does not exist.
    pub fn set_step(
        &mut self,
        clip: ClipRef,
        pad: usize,
        index: usize,
        velocity: u8,
    ) -> Result<(), String> {
        let (settings, pitches) = self.step_settings(clip)?;
        let (_, midi) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        let count = settings.count(midi.length());
        if index >= count {
            return Err(format!("The clip has {count} steps."));
        }
        let step = (velocity > 0).then(|| sounder_model::Step {
            velocity,
            ..sounder_model::Step::default()
        });
        let pitch = pitches.get(pad).copied().ok_or("Pads are 1 to 16.")?;
        let notes = settings.write(midi.notes(), pitch, index, step, midi.length());
        let length = midi.length();
        self.set_steps(clip, notes, length, settings, "Set step")
    }

    /// Replace the notes, the length and the step view settings of a MIDI clip.
    /// The edit is one undo step named `label`.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not a MIDI clip.
    pub fn set_steps(
        &mut self,
        clip: ClipRef,
        notes: Vec<Note>,
        length: f64,
        steps: StepSettings,
        label: &str,
    ) -> Result<(), String> {
        let (_, old) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        self.replace_midi_clip(clip, old.with_steps(notes, length, steps), label);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::{InstrumentChoice, NewTrack};

    #[test]
    fn drum_track_has_pad_notes_and_steps_edit_clip() {
        let mut controller = crate::controller::offline_controller();
        let drums = InstrumentChoice::Builtin(InstrumentKind::Drums);
        let track = controller
            .add_track(NewTrack::Midi(Some(drums)), None)
            .unwrap();
        let notes = controller.pad_notes(track).unwrap();
        assert_eq!(notes[0], 36);
        assert_eq!(notes[15], 51);
        controller.add_scene("one");
        controller.insert_midi_clip(track, 0).unwrap();
        let clip = ClipRef::Slot(track, 0);
        let (_, midi) = controller.midi_clip(clip).unwrap();
        assert_eq!(midi.steps().map(|s| s.count(midi.length())), Some(16));
        let settings = StepSettings::new(240.0);
        let step = sounder_model::Step::default();
        let written = settings.write(&[], 36, 2, Some(step), 3_840.0);
        controller
            .set_steps(clip, written, 3_840.0, settings.clone(), "Set step")
            .unwrap();
        let (_, midi) = controller.midi_clip(clip).unwrap();
        assert_eq!(midi.steps(), Some(&settings));
        assert_eq!(midi.notes()[0].start, 480.0);
        controller.undo().unwrap();
        let (_, midi) = controller.midi_clip(clip).unwrap();
        assert!(midi.notes().is_empty());
        assert!(
            controller
                .load_kit(track, Path::new("/no/such.sounderkit"))
                .is_err()
        );
    }

    #[test]
    fn factory_kit_presets_load_the_kit_samples_and_a_saved_preset_keeps_them() {
        let mut controller = crate::controller::offline_controller();
        let drums = InstrumentChoice::Builtin(InstrumentKind::Drums);
        let track = controller
            .add_track(NewTrack::Midi(Some(drums)), None)
            .unwrap();
        let owner = sounder_plugin::Owner::Instrument(track);
        let root = crate::presets::factory_root().unwrap();
        for name in ["Industrial", "Hardcore", "Electro", "Acoustic-ish"] {
            let preset = root.join(format!("builtin.drums/{name} kit.sounderpreset"));
            controller.load_preset(owner, &preset).unwrap();
            let kit = kit::read_kit(
                &Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join(format!("demo/kits/{}.sounderkit", name.to_lowercase())),
            )
            .unwrap();
            let samples = controller.pad_samples(track).unwrap();
            assert_eq!(samples, kit.samples, "{name}");
            assert!(samples.iter().flatten().all(|f| f.is_file()), "{name}");
            let instrument = controller.project.track(track).unwrap().instrument.as_ref();
            assert_eq!(instrument.unwrap().params[..PADS], kit.params[..PADS]);
        }
        // A preset state keeps the samples with paths relative to the preset folder.
        let state = controller.preset_state(owner).unwrap();
        let user = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("target/test-drum-preset-{}", std::process::id()));
        let preset = sounder_model::PluginPreset {
            plugin_id: "builtin.drums".into(),
            name: "Mine".into(),
            state: Some(state),
            rack: None,
            tags: Vec::new(),
        };
        let path = crate::presets::save(&user, &preset).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let saved = sounder_model::PluginPreset::from_ron(&text).unwrap();
        let saved = String::from_utf8(saved.state.unwrap()).unwrap();
        assert!(
            saved.contains("padsample 1 ../../../demo/audio/drums/"),
            "{saved}"
        );
        let kept = controller.pad_samples(track);
        controller.undo().unwrap();
        assert_ne!(controller.pad_samples(track), kept);
        controller.load_preset(owner, &path).unwrap();
        assert_eq!(controller.pad_samples(track), kept);
        std::fs::remove_dir_all(user).unwrap();
    }

    #[test]
    fn note_repeat_is_on_for_one_midi_track() {
        let mut controller = crate::controller::offline_controller();
        let drums = InstrumentChoice::Builtin(InstrumentKind::Drums);
        let first = controller
            .add_track(NewTrack::Midi(Some(drums.clone())), None)
            .unwrap();
        let second = controller
            .add_track(NewTrack::Midi(Some(drums)), None)
            .unwrap();
        let audio = controller.add_track(NewTrack::Audio, None).unwrap();
        assert!(controller.set_note_repeat(audio, Some(240.0)).is_err());
        controller.set_note_repeat(first, Some(240.0)).unwrap();
        assert_eq!(controller.note_repeat(first), Some(240.0));
        controller.set_note_repeat(second, Some(120.0)).unwrap();
        assert_eq!(controller.note_repeat(first), None);
        assert_eq!(controller.note_repeat(second), Some(120.0));
        controller.set_note_repeat(second, None).unwrap();
        assert_eq!(controller.note_repeat(second), None);
    }
}
