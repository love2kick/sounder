//! The user wavetables and the remap curves of Synth v2 and Supernova.
//!
//! A Synth v2 keeps a [`WavePatch`] in its instrument model: a user table
//! and a remap curve for each oscillator. The tables come from a WAV file
//! (frames, a `clm` chunk, one cycle or a sample cut into frames) or from an
//! audio clip of the project. The import and the band-limited copies run
//! here, in the window thread. A change makes one undo step and a new
//! render graph: the new synth gets its tables when the graph is made, the
//! audio thread never loads a table.
//!
//! The plugin Supernova keeps the patch in its plugin state (see
//! [`sounder_synths::waves`]): one user table for its wavetable oscillator
//! (oscillator 1 here). A change loads the state with the new patch into
//! the running plugin, which makes the band-limited copies in its main
//! thread, and keeps the state in the plugin reference of the model.

use std::borrow::Cow;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;

use sounder_core::wave::{MAX_REMAP_POINTS, OSCILLATORS, TableData, WavePatch};
use sounder_dsp::synth2::{TABLE, USER_TABLE, WAVE, osc_param};
use sounder_dsp::wavebank::{self, TableForm};
use sounder_dsp::wavedit::{self, WaveEdit};
use sounder_dsp::wavefactory;
use sounder_engine::{InstrumentKind, TrackId};
use sounder_model::{ClipId, ClipSource, PluginRef, RackOwner, TimelineContent};
use sounder_plugin::Owner;
use sounder_synths::waves::{decode_waves, replace_waves};

use super::Controller;
use super::mods::ModOwner;
use super::racks::set_chain_param;

/// The step of the "Table" wave of an oscillator.
const TABLE_WAVE: f32 = 4.0;

/// The longest part of a clip that a table reads, in seconds.
const MAX_CLIP_SECONDS: f64 = 20.0;

/// The synth of an instrument with wavetables.
enum WaveSynth<'a> {
    /// A Synth v2 with its patch in the model.
    Synth2(&'a WavePatch),
    /// The plugin Supernova: its instance (`None` for a chain instrument
    /// without an ID), its reference with the state and its parameter values.
    Supernova(Option<Owner>, &'a PluginRef, &'a [f32]),
}

impl WaveSynth<'_> {
    /// The number of oscillators with a user table.
    fn oscillators(&self) -> usize {
        match self {
            Self::Synth2(_) => OSCILLATORS,
            Self::Supernova(..) => 1,
        }
    }
}

impl Controller {
    /// Give the synth with wavetables of the instrument of `owner`.
    fn wave_synth(&self, owner: ModOwner) -> Result<WaveSynth<'_>, String> {
        let (kind, plugin, waves, params, plugin_owner) = match owner {
            ModOwner::Track(track) => {
                let instrument = self
                    .project
                    .track(track)
                    .and_then(|t| t.instrument.as_ref())
                    .ok_or_else(|| format!("Track {track} is not a MIDI track."))?;
                (
                    instrument.kind,
                    &instrument.plugin,
                    &instrument.waves,
                    &instrument.params,
                    Some(Owner::Instrument(track)),
                )
            }
            ModOwner::Chain(track, chain) => {
                let instrument = self
                    .project
                    .rack(RackOwner::Instrument(track))
                    .and_then(|r| r.chains.get(chain))
                    .and_then(|c| c.instrument.as_ref())
                    .ok_or_else(|| format!("The {owner} has no instrument."))?;
                (
                    instrument.kind,
                    &instrument.plugin,
                    &instrument.waves,
                    &instrument.params,
                    instrument.id.map(Owner::Chain),
                )
            }
        };
        match plugin {
            None if kind == InstrumentKind::Synth2 => Ok(WaveSynth::Synth2(waves)),
            Some(plugin) if plugin.id == sounder_supernova::ID => {
                Ok(WaveSynth::Supernova(plugin_owner, plugin, params))
            }
            _ => Err(format!(
                "The {owner} has no wavetables. Synth v2 and Supernova have them."
            )),
        }
    }

    /// Give the wavetables and the remap curves of the Synth v2 or the
    /// Supernova of `owner`.
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument does not exist or has no wavetables.
    pub fn waves(&self, owner: ModOwner) -> Result<Cow<'_, WavePatch>, String> {
        Ok(match self.wave_synth(owner)? {
            WaveSynth::Synth2(waves) => Cow::Borrowed(waves),
            WaveSynth::Supernova(_, plugin, _) => Cow::Owned(
                plugin
                    .state
                    .as_deref()
                    .map(|state| decode_waves(&String::from_utf8_lossy(state)))
                    .unwrap_or_default(),
            ),
        })
    }

    /// Give the number of oscillators with a user table of the instrument
    /// of `owner`: 3 for Synth v2, 1 for Supernova.
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument does not exist or has no wavetables.
    pub fn wave_oscillators(&self, owner: ModOwner) -> Result<usize, String> {
        Ok(self.wave_synth(owner)?.oscillators())
    }

    /// Replace the wavetables and the remap curves of the Synth v2 or the
    /// Supernova of `owner` in one undo step. Then set the parameters
    /// `changes` and make a new render graph (Synth v2) or load the tables
    /// into the plugin (Supernova).
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument has no wavetables or the plugin
    /// cannot load them.
    pub fn set_waves(
        &mut self,
        owner: ModOwner,
        waves: WavePatch,
        changes: &[(usize, f32)],
    ) -> Result<(), String> {
        self.replace_waves(owner, waves, changes, "Wavetable")
    }

    /// Replace the wavetables like [`Self::set_waves`] with the undo label `label`.
    fn replace_waves(
        &mut self,
        owner: ModOwner,
        waves: WavePatch,
        changes: &[(usize, f32)],
        label: &str,
    ) -> Result<(), String> {
        let waves = waves.normalized();
        if *self.waves(owner)? == waves && changes.is_empty() {
            return Ok(());
        }
        if let WaveSynth::Supernova(plugin, ..) = self.wave_synth(owner)? {
            return self.replace_plugin_waves(owner, plugin, &waves, changes, label);
        }
        self.checkpoint(label, None);
        match owner {
            ModOwner::Track(track) => {
                if let Some(instrument) = self
                    .project
                    .track_mut(track)
                    .and_then(|t| t.instrument.as_mut())
                {
                    instrument.waves = waves;
                }
                for &(index, value) in changes {
                    self.apply_instrument_param(track, index, value)?;
                }
            }
            ModOwner::Chain(track, chain) => {
                if let Some(instrument) = self
                    .project
                    .rack_mut(RackOwner::Instrument(track))
                    .and_then(|r| r.chains.get_mut(chain))
                    .and_then(|c| c.instrument.as_mut())
                {
                    instrument.waves = waves;
                }
                let owner = RackOwner::Instrument(track);
                for &(index, value) in changes {
                    set_chain_param(&mut self.project, owner, chain, index, value);
                }
            }
        }
        self.rebuild_graph();
        Ok(())
    }

    /// Replace the wavetables of the Supernova of `owner` (instance
    /// `plugin`) in one undo step: the plugin state of the model gets the
    /// new line, the running plugin loads it. Then set the parameters `changes`.
    fn replace_plugin_waves(
        &mut self,
        owner: ModOwner,
        plugin: Option<Owner>,
        waves: &WavePatch,
        changes: &[(usize, f32)],
        label: &str,
    ) -> Result<(), String> {
        let plugin =
            plugin.ok_or_else(|| format!("The instrument of the {owner} does not run."))?;
        let state = self
            .plugin_state_with(plugin, |state| replace_waves(state, waves))
            .map_err(|e| format!("The plugin cannot load the wavetable: {e}."))?;
        self.checkpoint(label, None);
        if let Some(plugin_ref) = self.plugin_ref_mut(plugin) {
            plugin_ref.state = Some(state);
        }
        for &(index, value) in changes {
            match owner {
                ModOwner::Track(track) => {
                    self.apply_instrument_param(track, index, value)?;
                }
                ModOwner::Chain(track, chain) => {
                    if let Some(slot) = self
                        .project
                        .rack_mut(RackOwner::Instrument(track))
                        .and_then(|r| r.chains.get_mut(chain))
                        .and_then(|c| c.instrument.as_mut())
                        .and_then(|i| i.params.get_mut(index))
                    {
                        *slot = value;
                    }
                    self.plugins.sync_param(plugin, index, value);
                }
            }
        }
        Ok(())
    }

    /// Give the parameter changes that make oscillator `osc` of the
    /// instrument of `owner` play its user table.
    pub(crate) fn user_table_changes(
        &self,
        owner: ModOwner,
        osc: usize,
    ) -> Result<Vec<(usize, f32)>, String> {
        Ok(match self.wave_synth(owner)? {
            WaveSynth::Synth2(_) => user_table_params(osc),
            WaveSynth::Supernova(.., values) => {
                use sounder_supernova::{index, table::USER_TABLE};
                let mut changes = vec![(index::TABLE, USER_TABLE as f32)];
                // A table that the mix leaves out is not heard: the mix goes to the table.
                if values.get(index::TABLE_MIX).is_none_or(|mix| *mix <= 0.0) {
                    changes.push((index::TABLE_MIX, 1.0));
                }
                changes
            }
        })
    }

    /// Check that `osc` is an oscillator with a user table of the instrument of `owner`.
    fn check_osc(&self, owner: ModOwner, osc: usize) -> Result<(), String> {
        let count = self.wave_oscillators(owner)?;
        if osc < count {
            Ok(())
        } else if count == 1 {
            Err("The synth has one wavetable oscillator: use oscillator 1.".into())
        } else {
            Err(format!("The oscillator must be 1 to {count}."))
        }
    }

    /// Put `table` on oscillator `osc` (0 to 2) of the Synth v2 of `owner`
    /// and switch the oscillator to its user table, in one undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument is not a Synth v2 or `osc` is out of range.
    pub fn set_wavetable(
        &mut self,
        owner: ModOwner,
        osc: usize,
        table: Option<TableData>,
    ) -> Result<(), String> {
        self.check_osc(owner, osc)?;
        let mut waves = self.waves(owner)?.into_owned();
        let changes = if table.is_some() {
            self.user_table_changes(owner, osc)?
        } else {
            Vec::new()
        };
        waves.tables[osc] = table.map(Arc::new);
        self.set_waves(owner, waves, &changes)
    }

    /// Apply the editor edit `edit` to the table of oscillator `osc` of the
    /// Synth v2 of `owner` in one undo step. An oscillator without a table
    /// gets a new table of one silent frame first, and switches to it.
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument is not a Synth v2, `osc` is out of
    /// range or the edit does not fit the table (see [`wavedit::apply`]).
    pub fn edit_wavetable(
        &mut self,
        owner: ModOwner,
        osc: usize,
        edit: &WaveEdit,
    ) -> Result<(), String> {
        self.check_osc(owner, osc)?;
        let mut waves = self.waves(owner)?.into_owned();
        let old = waves.tables[osc].take();
        let table = wavedit::apply(old.as_deref(), edit)?;
        let changes = if old.is_none() {
            self.user_table_changes(owner, osc)?
        } else {
            Vec::new()
        };
        waves.tables[osc] = Some(Arc::new(table));
        self.replace_waves(owner, waves, &changes, edit.label())
    }

    /// Put the factory table `name` (see [`wavefactory`]) on oscillator
    /// `osc` of the Synth v2 of `owner` in one undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if there is no factory table with this name or the
    /// instrument is not a Synth v2.
    pub fn factory_wavetable(
        &mut self,
        owner: ModOwner,
        osc: usize,
        name: &str,
    ) -> Result<(), String> {
        self.check_osc(owner, osc)?;
        let table = wavefactory::table(name).ok_or_else(|| {
            format!("No factory wavetable '{name}'. Type `wavetable <TRACK> <OSC> factory` for the list.")
        })?;
        self.put_wavetable(owner, osc, table)
    }

    /// Import a WAV file as the table of oscillator `osc` of the Synth v2
    /// of `owner` in the form `form`. A notice tells the frames.
    ///
    /// # Errors
    ///
    /// Gives a message if the file cannot be read, has no frames, or the
    /// instrument is not a Synth v2.
    pub fn import_wavetable(
        &mut self,
        owner: ModOwner,
        osc: usize,
        path: &Path,
        form: TableForm,
    ) -> Result<(), String> {
        self.check_osc(owner, osc)?;
        let file = sounder_io::wavetable::read_wavetable_file(path)
            .map_err(|e| format!("Cannot import {}: {e}.", path.display()))?;
        let name = path
            .file_stem()
            .map_or_else(|| "Table".to_owned(), |s| s.to_string_lossy().into_owned());
        let table = wavebank::make_table(
            &name,
            &file.samples,
            file.sample_rate as f32,
            form,
            file.clm_frame,
        )
        .map_err(|e| format!("Cannot import {}: {e}", path.display()))?;
        self.put_wavetable(owner, osc, table)
    }

    /// Make the table of oscillator `osc` of the Synth v2 of `owner` from
    /// the audio clip `clip` (at most 20 s of it) in the form `form`. A
    /// notice tells the frames.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not an audio clip, its audio cannot
    /// be read, or the instrument is not a Synth v2.
    pub fn wavetable_from_clip(
        &mut self,
        owner: ModOwner,
        osc: usize,
        clip: ClipId,
        form: TableForm,
    ) -> Result<(), String> {
        self.wavetable_from_clip_part(owner, osc, clip, None, form)
    }

    /// Make the table of oscillator `osc` like [`Self::wavetable_from_clip`]
    /// from a part of the clip: `part` is the start in the clip and the
    /// length, in seconds (`None`: from the clip start). The part reads at
    /// most 20 s.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not an audio clip, the part is not in
    /// the clip, its audio cannot be read, or the instrument is not a Synth v2.
    pub fn wavetable_from_clip_part(
        &mut self,
        owner: ModOwner,
        osc: usize,
        clip: ClipId,
        part: Option<(f64, f64)>,
        form: TableForm,
    ) -> Result<(), String> {
        self.check_osc(owner, osc)?;
        let (_, timeline) = self
            .project
            .clip(clip)
            .ok_or_else(|| format!("No clip {clip}."))?;
        let TimelineContent::Audio(audio) = &timeline.content else {
            return Err(format!("Clip {clip} is not an audio clip."));
        };
        let name = timeline.name.clone();
        let rate = audio.clip.sample_rate;
        let params = &audio.clip.params;
        let (offset, length) = part.unwrap_or((0.0, MAX_CLIP_SECONDS));
        if !(offset.is_finite() && length.is_finite() && offset >= 0.0 && length > 0.0) {
            return Err("The part of the clip needs a start of 0 s or more and a length.".into());
        }
        let frames = |seconds: f64| (seconds * f64::from(rate)) as u64;
        let start = params.source_start + frames(offset);
        if start >= params.source_end {
            return Err(format!("Clip {clip} is shorter than {offset} s."));
        }
        let end = params
            .source_end
            .min(start + frames(length.min(MAX_CLIP_SECONDS)));
        let samples = mono_samples(&audio.clip.source, start, end)?;
        let table = wavebank::make_table(&name, &samples, rate as f32, form, None)
            .map_err(|e| format!("Cannot make a table from clip {clip}: {e}"))?;
        self.put_wavetable(owner, osc, table)
    }

    /// Put a new table on oscillator `osc` and tell its frames in a notice.
    fn put_wavetable(
        &mut self,
        owner: ModOwner,
        osc: usize,
        table: TableData,
    ) -> Result<(), String> {
        let text = format!(
            "Oscillator {} plays the table '{}' with {} frame(s).",
            osc + 1,
            table.name,
            table.frame_count()
        );
        self.set_wavetable(owner, osc, Some(table))?;
        self.notice(super::NoticeKind::Info, text);
        Ok(())
    }

    /// Set the remap curve of oscillator `osc` of the Synth v2 of `owner`
    /// (points `[x, y]` from 0 to 1, empty for none) in one undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument is not a Synth v2, `osc` is out of
    /// range or the curve has too many points.
    pub fn set_remap(
        &mut self,
        owner: ModOwner,
        osc: usize,
        points: Vec<[f32; 2]>,
    ) -> Result<(), String> {
        self.check_osc(owner, osc)?;
        if points.len() > MAX_REMAP_POINTS {
            return Err(format!(
                "A remap curve has at most {MAX_REMAP_POINTS} points."
            ));
        }
        let mut waves = self.waves(owner)?.into_owned();
        waves.remaps[osc] = points;
        self.set_waves(owner, waves, &[])
    }

    /// Give the audio clips of the project (ID and name) for the table import.
    pub fn audio_clips(&self) -> Vec<(ClipId, TrackId, String)> {
        self.project
            .tracks()
            .iter()
            .flat_map(|track| {
                track
                    .clips
                    .iter()
                    .filter(|clip| matches!(clip.content, TimelineContent::Audio(_)))
                    .map(move |clip| (clip.id, track.id, clip.name.clone()))
            })
            .collect()
    }
}

/// Give the parameter changes that make oscillator `osc` play its user table.
fn user_table_params(osc: usize) -> Vec<(usize, f32)> {
    vec![
        (osc_param(osc, WAVE), TABLE_WAVE),
        (osc_param(osc, TABLE), USER_TABLE as f32),
    ]
}

/// Give the mean of the channels of frames `start` to `end` of `source`.
///
/// # Errors
///
/// Gives a message if a stream has no cache file or the file cannot be read.
pub(super) fn mono_samples(source: &ClipSource, start: u64, end: u64) -> Result<Vec<f32>, String> {
    let frames = end.saturating_sub(start) as usize;
    match source {
        ClipSource::Memory(buffer) => {
            let channels: Vec<&[f32]> = (0..buffer.channel_count())
                .filter_map(|channel| buffer.channel(channel))
                .collect();
            if channels.is_empty() {
                return Ok(Vec::new());
            }
            Ok((start as usize..start as usize + frames)
                .map(|frame| {
                    channels
                        .iter()
                        .map(|samples| samples.get(frame).copied().unwrap_or(0.0))
                        .sum::<f32>()
                        / channels.len() as f32
                })
                .collect())
        }
        ClipSource::Stream(cache) => {
            let path = cache
                .file()
                .ok_or("The clip audio is not ready. Try again in a moment.")?;
            let channels = cache.channels().max(1);
            let mut file = std::fs::File::open(path)
                .map_err(|e| format!("Cannot read the clip audio: {e}."))?;
            let width = (channels * 4) as u64;
            file.seek(SeekFrom::Start(start * width))
                .map_err(|e| format!("Cannot read the clip audio: {e}."))?;
            let mut bytes = Vec::with_capacity(frames * channels * 4);
            file.take(frames as u64 * width)
                .read_to_end(&mut bytes)
                .map_err(|e| format!("Cannot read the clip audio: {e}."))?;
            let (values, _) = bytes.as_chunks::<4>();
            Ok(values
                .chunks_exact(channels)
                .map(|frame| {
                    frame.iter().map(|b| f32::from_le_bytes(*b)).sum::<f32>() / channels as f32
                })
                .collect())
        }
    }
}

#[cfg(test)]
mod tests;
