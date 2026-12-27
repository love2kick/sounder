//! The patches of the Sounder Patch instruments and effects.
//!
//! A Sounder Patch instrument keeps its [`Patch`] in its instrument model, a
//! Sounder Patch effect in its device model. An edit makes one undo step and
//! a new render graph: the new device compiles the patch, and the graph swap
//! moves the program into the running device (see `sounder_patch::runtime`).
//! An edit can leave a patch that does not compile (a cable is still
//! missing): the device is silent then, and [`Controller::patch_errors`]
//! gives the errors.

use std::fmt;
use std::path::Path;

use sounder_core::buffer::AudioBuffer;
use sounder_engine::{DeviceId, DeviceKind, InstrumentKind, TrackId};
use sounder_io::import::{ImportOptions, ImportedSource};
use sounder_model::SamplerSample;
use sounder_patch::Patch;
use sounder_patch::model::EditError;
use sounder_plugin::Owner;

use super::Controller;

/// The device that has a patch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchOwner {
    /// The Sounder Patch instrument of a MIDI track.
    Track(TrackId),
    /// A Sounder Patch effect device, or the Sounder Patch in a chain of an
    /// instrument rack: both have a device ID.
    Device(DeviceId),
}

impl fmt::Display for PatchOwner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Track(track) => write!(f, "track {track}"),
            Self::Device(device) => write!(f, "device {device}"),
        }
    }
}

impl Controller {
    /// Give the patch of `owner`, or `None` if it has none (a new device
    /// has the default patch of its kind, see [`Self::patch`]). It does not copy.
    pub fn patch_ref(&self, owner: PatchOwner) -> Option<&Patch> {
        match owner {
            PatchOwner::Track(track) => self
                .project
                .track(track)?
                .instrument
                .as_ref()
                .filter(|i| i.kind == InstrumentKind::Patch)?
                .patch
                .as_deref(),
            PatchOwner::Device(id) => {
                if let Some(chain) = self.project.chain_patch(id) {
                    return chain.patch.as_deref();
                }
                let device = self.project.device(id);
                device
                    .filter(|d| d.kind == DeviceKind::Patch)?
                    .patch
                    .as_deref()
            }
        }
    }

    /// Give the patch owner of the device of `owner`, or `None` if it is not a Sounder Patch.
    pub fn patch_owner(&self, owner: Owner) -> Option<PatchOwner> {
        match owner {
            Owner::Instrument(track) => self
                .project
                .track(track)?
                .instrument
                .as_ref()
                .filter(|i| i.kind == InstrumentKind::Patch)
                .map(|_| PatchOwner::Track(track)),
            Owner::Device(id) => self
                .project
                .device(id)
                .filter(|d| d.kind == DeviceKind::Patch)
                .map(|_| PatchOwner::Device(id)),
            Owner::Chain(id) => (self.project.chain_patch(id)).map(|_| PatchOwner::Device(id)),
        }
    }

    /// Give the patch of `owner`. A Sounder Patch without a patch gives the
    /// default patch of its kind.
    ///
    /// # Errors
    ///
    /// Gives a message if the owner is not a Sounder Patch instrument or effect.
    pub fn patch(&self, owner: PatchOwner) -> Result<Patch, String> {
        match owner {
            PatchOwner::Track(track) => {
                let instrument = self
                    .project
                    .track(track)
                    .and_then(|t| t.instrument.as_ref())
                    .filter(|i| i.kind == InstrumentKind::Patch)
                    .ok_or_else(|| format!("Track {track} has no Sounder Patch instrument."))?;
                Ok(instrument
                    .patch
                    .as_deref()
                    .cloned()
                    .unwrap_or_else(sounder_patch::factory::init_instrument))
            }
            PatchOwner::Device(id) => {
                if let Some(chain) = self.project.chain_patch(id) {
                    let patch = chain.patch.as_deref().cloned();
                    return Ok(patch.unwrap_or_else(sounder_patch::factory::init_instrument));
                }
                let device = self
                    .project
                    .device(id)
                    .filter(|d| d.kind == DeviceKind::Patch)
                    .ok_or_else(|| format!("Device {id} is not a Sounder Patch."))?;
                Ok(device
                    .patch
                    .as_deref()
                    .cloned()
                    .unwrap_or_else(sounder_patch::factory::init_effect))
            }
        }
    }

    /// Change the patch of `owner` with `edit` in one undo step `label`, and
    /// make a new render graph. Give the result of `edit`.
    ///
    /// # Errors
    ///
    /// Gives a message if the owner has no patch or the edit fails. Then
    /// nothing changes.
    pub fn edit_patch<T>(
        &mut self,
        owner: PatchOwner,
        label: &str,
        edit: impl FnOnce(&mut Patch) -> Result<T, EditError>,
    ) -> Result<T, String> {
        let mut patch = self.patch(owner)?;
        let result = edit(&mut patch).map_err(|e| e.to_string())?;
        self.set_patch(owner, patch, label)?;
        Ok(result)
    }

    /// Replace the patch of `owner` in one undo step `label`, and make a new render graph.
    ///
    /// # Errors
    ///
    /// Gives a message if the owner has no patch, or the patch is of the
    /// other kind (an effect patch for an instrument).
    pub fn set_patch(
        &mut self,
        owner: PatchOwner,
        patch: Patch,
        label: &str,
    ) -> Result<(), String> {
        self.set_patch_merged(owner, patch, label, None)
    }

    /// Replace the patch of `owner` like [`Self::set_patch`]. A change with
    /// the same `merge` key as the last change, soon after it, goes into the
    /// same undo step (a knob drag in the editor).
    ///
    /// # Errors
    ///
    /// Gives a message if the owner has no patch, or the patch is of the other kind.
    pub fn set_patch_merged(
        &mut self,
        owner: PatchOwner,
        patch: Patch,
        label: &str,
        merge: Option<&str>,
    ) -> Result<(), String> {
        let old = self.patch(owner)?;
        if old.kind != patch.kind {
            return Err(format!(
                "This Sounder Patch takes an {} patch, not an {} patch.",
                old.kind.label(),
                patch.kind.label()
            ));
        }
        let patch = patch.normalized();
        if old == patch {
            return Ok(());
        }
        self.checkpoint(label, merge);
        let slot = match owner {
            PatchOwner::Track(track) => self
                .project
                .track_mut(track)
                .and_then(|t| t.instrument.as_mut())
                .map(|i| &mut i.patch),
            PatchOwner::Device(id) if self.project.chain_patch(id).is_some() => {
                self.project.chain_patch_mut(id).map(|i| &mut i.patch)
            }
            PatchOwner::Device(id) => self.project.device_mut(id).map(|d| &mut d.patch),
        };
        if let Some(slot) = slot {
            *slot = Some(Box::new(patch));
        }
        self.rebuild_graph();
        Ok(())
    }

    /// Compile the patch of `owner` and give the errors, or an empty list.
    ///
    /// # Errors
    ///
    /// Gives a message if the owner has no patch.
    pub fn patch_errors(&self, owner: PatchOwner) -> Result<Vec<String>, String> {
        let patch = self.patch(owner)?;
        Ok(sounder_patch::compile(&patch)
            .err()
            .map(|e| e.lines)
            .unwrap_or_default())
    }

    /// Load a patch file, or the factory patch `factory:<NAME>`, into `owner`.
    ///
    /// # Errors
    ///
    /// Gives a message if the file cannot be read or has the other kind.
    pub fn load_patch(&mut self, owner: PatchOwner, source: &str) -> Result<String, String> {
        let patch = match source.strip_prefix("factory:") {
            Some(name) => sounder_patch::factory::by_name(name.trim()).ok_or_else(|| {
                let names: Vec<String> = sounder_patch::factory::all()
                    .into_iter()
                    .map(|p| p.name)
                    .collect();
                format!(
                    "No factory patch `{}`. Factory patches: {}.",
                    name.trim(),
                    names.join(", ")
                )
            })?,
            None => sounder_patch::file::load(Path::new(source))
                .map_err(|e| format!("Cannot load the patch: {e}."))?,
        };
        let name = patch.name.clone();
        self.set_patch(owner, patch, "Load patch")?;
        Ok(name)
    }

    /// Give the warnings about the samples of the Granular modules of the
    /// Sounder Patch of a track, or of the patches in the chains of its rack
    /// (D123). Empty for other tracks.
    pub fn grain_warnings(&self, track: TrackId) -> Vec<String> {
        let model = self.project.track(track);
        let Some(instrument) = model.and_then(|t| t.instrument.as_ref()) else {
            return Vec::new();
        };
        if instrument.kind == InstrumentKind::Patch {
            return self.patch_grain_warnings(PatchOwner::Track(track));
        }
        let mut warnings = Vec::new();
        for chain in instrument.rack.iter().flat_map(|rack| &rack.chains) {
            let patch = chain.instrument.as_ref().filter(|i| i.is_patch());
            if let Some(id) = patch.and_then(|i| i.id) {
                let found = self.patch_grain_warnings(PatchOwner::Device(id));
                warnings.extend(found.iter().map(|text| format!("{}: {text}", chain.name)));
            }
        }
        warnings
    }

    /// Give the warnings about the samples of one Sounder Patch instrument.
    pub fn patch_grain_warnings(&self, owner: PatchOwner) -> Vec<String> {
        let Ok(patch) = self.patch(owner) else {
            return Vec::new();
        };
        // A sample of a project that is not loaded yet comes from its file.
        let options = ImportOptions {
            stream_threshold: u64::MAX,
            ..self.import_options(48_000)
        };
        let samples: Vec<Option<SamplerSample>> = (0..sounder_patch::library::SAMPLES)
            .map(|slot| {
                let sample = self.patch_sample(owner, slot)?;
                if sample.buffer.frames() > 0 {
                    return Some(sample.clone());
                }
                let file = sample.file.as_ref()?;
                match sounder_io::import::import_audio_file(file, &options)
                    .ok()?
                    .source
                {
                    ImportedSource::Memory(buffer) => {
                        Some(SamplerSample::new(buffer, Some(file.clone())))
                    }
                    ImportedSource::Stream(_) => None,
                }
            })
            .collect();
        grain_warnings(&patch, &samples)
    }

    /// Save the patch of `owner` into a `.sounderpatch` file.
    ///
    /// # Errors
    ///
    /// Gives a message if the owner has no patch or the file cannot be written.
    pub fn save_patch(&self, owner: PatchOwner, path: &Path) -> Result<(), String> {
        let patch = self.patch(owner)?;
        sounder_patch::file::save(&patch, path).map_err(|e| format!("Cannot save the patch: {e}."))
    }
}

/// The share of a sample with sound under which a Granular module that
/// reads it gets a warning: most of its grains are silent.
const MIN_SOUND_SHARE: f64 = 0.5;

/// The level under the peak of a sample in dB from which a part is silent.
const SILENT_UNDER_PEAK_DB: f32 = 40.0;

/// Give the warnings for the Granular modules of `patch` that read a
/// sample of `samples` with long silent parts: the grains that start in
/// the silence are silent (D123).
pub fn grain_warnings(patch: &Patch, samples: &[Option<SamplerSample>]) -> Vec<String> {
    use sounder_patch::ModuleKind;
    use sounder_patch::library::GRAIN_SOURCE;
    let mut warnings = Vec::new();
    for module in patch
        .graph
        .modules
        .iter()
        .filter(|m| m.kind == ModuleKind::Grain)
    {
        let param = |index: usize| module.params.get(index).copied().unwrap_or_default();
        let Some(index) = (param(GRAIN_SOURCE).round() as usize).checked_sub(1) else {
            continue;
        };
        let Some(sample) = samples.get(index).and_then(Option::as_ref) else {
            continue;
        };
        let buffer = &sample.buffer;
        let seconds = buffer.frames() as f64 / f64::from(buffer.sample_rate().max(1));
        let name = if module.name.is_empty() {
            "Granular"
        } else {
            &module.name
        };
        let file = sample
            .file
            .as_deref()
            .and_then(Path::file_name)
            .map_or_else(String::new, |f| format!(" ({})", f.display()));
        let Some((first, last, share)) = sound_span(buffer) else {
            warnings.push(format!(
                "\"{name}\" reads sample {}{file}, which is silent.",
                index + 1
            ));
            continue;
        };
        if share < MIN_SOUND_SHARE {
            warnings.push(format!(
                "\"{name}\" reads sample {}{file}: it has sound in only {:.0} % of its {seconds:.1} s \
                 ({:.1} s to {:.1} s). The grains in the silent parts are silent (the position \
                 is {:.0} %). If the track is silent, move the position into the sound, or use a \
                 sample without silence.",
                index + 1,
                share * 100.0,
                first * seconds,
                last * seconds,
                param(1) * 100.0
            ));
        }
    }
    warnings
}

/// Give the sound of a buffer in windows of 10 ms: the start and the end of
/// the sound as parts of the length, and the share of the windows with
/// sound. `None` for silence.
fn sound_span(buffer: &AudioBuffer) -> Option<(f64, f64, f64)> {
    let frames = buffer.frames();
    let window = (buffer.sample_rate() as usize / 100).max(1);
    let peaks: Vec<f32> = (0..frames.div_ceil(window))
        .map(|w| {
            let range = w * window..((w + 1) * window).min(frames);
            (0..buffer.channel_count())
                .filter_map(|c| buffer.channel(c))
                .flat_map(|c| c[range.clone()].iter())
                .fold(0.0_f32, |m, x| m.max(x.abs()))
        })
        .collect();
    let peak = peaks.iter().fold(0.0_f32, |m, x| m.max(*x));
    if peak <= 0.0 {
        return None;
    }
    let floor = peak * 10.0_f32.powf(-SILENT_UNDER_PEAK_DB / 20.0);
    let loud: Vec<usize> = (0..peaks.len()).filter(|w| peaks[*w] > floor).collect();
    let count = peaks.len() as f64;
    Some((
        *loud.first()? as f64 / count,
        (*loud.last()? + 1) as f64 / count,
        loud.len() as f64 / count,
    ))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::controller::{InstrumentChoice, NewTrack, offline_controller};
    use sounder_patch::ModuleKind;

    /// LN-1: the message in the window has no device ID.
    #[test]
    fn a_patch_of_the_other_kind_gives_a_reason_without_an_id() {
        let mut c = offline_controller();
        let kind = sounder_engine::InstrumentKind::Patch;
        let choice = InstrumentChoice::Builtin(kind);
        let track = c.add_track(NewTrack::Midi(Some(choice)), None).unwrap();
        let owner = PatchOwner::Track(track);
        let mut patch = c.patch(owner).unwrap();
        patch.kind = sounder_patch::PatchKind::Effect;
        assert_eq!(
            c.set_patch(owner, patch, "Load patch").unwrap_err(),
            "This Sounder Patch takes an instrument patch, not an effect patch."
        );
    }

    #[test]
    fn a_granular_patch_on_a_short_word_warns() {
        // D123: a word of 0.4 s in a file of 2 s. The grains at 40 % are silent.
        let rate = 48_000;
        let mut signal = vec![0.0_f32; 2 * rate as usize];
        for (i, x) in signal.iter_mut().take(rate as usize * 2 / 5).enumerate() {
            *x = 0.5 * (i as f32 * 0.05).sin();
        }
        let word = SamplerSample::new(
            Arc::new(AudioBuffer::new(rate, vec![signal])),
            Some("word.wav".into()),
        );
        let patch = sounder_patch::factory::granular();
        let warnings = grain_warnings(&patch, &[Some(word)]);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("only 20 %"), "{warnings:?}");
        assert!(warnings[0].contains("word.wav"), "{warnings:?}");
        // A sample with sound in all its length, or no sample: no warning.
        let full = SamplerSample::new(
            Arc::new(AudioBuffer::new(rate, vec![vec![0.3; rate as usize]])),
            None,
        );
        assert!(grain_warnings(&patch, &[Some(full)]).is_empty());
        assert!(grain_warnings(&patch, &[]).is_empty());
    }

    #[test]
    fn edits_of_a_patch_are_undo_steps() {
        let mut c = offline_controller();
        let track = c
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Patch))),
                None,
            )
            .unwrap();
        let owner = PatchOwner::Track(track);
        assert_eq!(c.patch(owner).unwrap().name, "Init");
        assert!(c.patch_errors(owner).unwrap().is_empty());
        let id = c
            .edit_patch(owner, "Add module", |p| p.graph.add(ModuleKind::Noise))
            .unwrap();
        assert!(c.patch(owner).unwrap().graph.module(id).is_some());
        c.undo().unwrap();
        assert!(c.patch(owner).unwrap().graph.module(id).is_none());
        assert!(
            c.edit_patch(owner, "Connect", |p| p.graph.connect_named(
                id,
                "Out",
                sounder_patch::ModuleId(1),
                "In"
            ))
            .is_err()
        );
        // An effect patch does not go into an instrument.
        assert!(c.load_patch(owner, "factory:dub delay").is_err());
        assert!(c.load_patch(owner, "factory:nothing").is_err());
        assert_eq!(
            c.load_patch(owner, "factory:Classic subtractive").unwrap(),
            "Classic subtractive"
        );
        assert!(c.patch(PatchOwner::Track(TrackId(99))).is_err());
    }
}
