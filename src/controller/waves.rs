//! The user wavetables and the remap curves of Synth v2.
//!
//! A Synth v2 keeps a [`WavePatch`] in its instrument model: a user table
//! and a remap curve for each oscillator. The tables come from a WAV file
//! (frames, a `clm` chunk, one cycle or a sample cut into frames) or from an
//! audio clip of the project. The import and the band-limited copies run
//! here, in the window thread. A change makes one undo step and a new
//! render graph: the new synth gets its tables when the graph is made, the
//! audio thread never loads a table.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;

use sounder_core::wave::{MAX_REMAP_POINTS, OSCILLATORS, TableData, WavePatch};
use sounder_dsp::synth2::{TABLE, USER_TABLE, WAVE, osc_param};
use sounder_dsp::wavebank::{self, TableForm};
use sounder_engine::{InstrumentKind, TrackId};
use sounder_model::{ClipId, ClipSource, RackOwner, TimelineContent};

use super::Controller;
use super::mods::ModOwner;

/// The step of the "Table" wave of an oscillator.
const TABLE_WAVE: f32 = 4.0;

/// The longest part of a clip that a table reads, in seconds.
const MAX_CLIP_SECONDS: f64 = 20.0;

impl Controller {
    /// Give the wavetables and the remap curves of the Synth v2 of `owner`.
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument does not exist or is not a Synth v2.
    pub fn waves(&self, owner: ModOwner) -> Result<&WavePatch, String> {
        let (kind, plugin, waves) = match owner {
            ModOwner::Track(track) => {
                let instrument = self
                    .project
                    .track(track)
                    .and_then(|t| t.instrument.as_ref())
                    .ok_or_else(|| format!("Track {track} is not a MIDI track."))?;
                (
                    instrument.kind,
                    instrument.plugin.is_some(),
                    &instrument.waves,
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
                    instrument.plugin.is_some(),
                    &instrument.waves,
                )
            }
        };
        if kind != InstrumentKind::Synth2 || plugin {
            return Err(format!(
                "The instrument of the {owner} has no wavetables. Synth v2 has them."
            ));
        }
        Ok(waves)
    }

    /// Replace the wavetables and the remap curves of the Synth v2 of
    /// `owner` in one undo step. Then set the parameters `changes` (a
    /// track instrument only) and make a new render graph.
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument is not a Synth v2.
    pub fn set_waves(
        &mut self,
        owner: ModOwner,
        waves: WavePatch,
        changes: &[(usize, f32)],
    ) -> Result<(), String> {
        let waves = waves.normalized();
        if *self.waves(owner)? == waves && changes.is_empty() {
            return Ok(());
        }
        self.checkpoint("Wavetable", None);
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
                    for &(index, value) in changes {
                        if let Some(slot) = instrument.params.get_mut(index) {
                            *slot = value;
                        }
                    }
                }
            }
        }
        self.rebuild_graph();
        Ok(())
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
        check_osc(osc)?;
        let mut waves = self.waves(owner)?.clone();
        let changes = if table.is_some() {
            vec![
                (osc_param(osc, WAVE), TABLE_WAVE),
                (osc_param(osc, TABLE), USER_TABLE as f32),
            ]
        } else {
            Vec::new()
        };
        waves.tables[osc] = table.map(Arc::new);
        self.set_waves(owner, waves, &changes)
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
        check_osc(osc)?;
        self.waves(owner)?;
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
        check_osc(osc)?;
        self.waves(owner)?;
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
        let longest = (MAX_CLIP_SECONDS * f64::from(rate)) as u64;
        let end = params.source_end.min(params.source_start + longest);
        let samples = mono_samples(&audio.clip.source, params.source_start, end)?;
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
        check_osc(osc)?;
        if points.len() > MAX_REMAP_POINTS {
            return Err(format!(
                "A remap curve has at most {MAX_REMAP_POINTS} points."
            ));
        }
        let mut waves = self.waves(owner)?.clone();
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

/// Check that `osc` is an oscillator number from 0.
fn check_osc(osc: usize) -> Result<(), String> {
    if osc < OSCILLATORS {
        Ok(())
    } else {
        Err(format!("The oscillator must be 1 to {OSCILLATORS}."))
    }
}

/// Give the mean of the channels of frames `start` to `end` of `source`.
///
/// # Errors
///
/// Gives a message if a stream has no cache file or the file cannot be read.
fn mono_samples(source: &ClipSource, start: u64, end: u64) -> Result<Vec<f32>, String> {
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
mod tests {
    use std::f32::consts::TAU;

    use sounder_core::buffer::AudioBuffer;
    use sounder_core::wave::FRAME_SIZE;
    use sounder_model::{ClipModel, ClipParams};

    use super::*;
    use crate::controller::{InstrumentChoice, NewTrack, offline_controller};
    use crate::presets;

    fn synth_track(controller: &mut Controller) -> TrackId {
        controller
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth2))),
                None,
            )
            .unwrap()
    }

    /// Write a 16-bit WAV file of `frames` frames of 2048 samples: a sine
    /// that gets more harmonics from frame to frame.
    fn write_table(path: &Path, frames: usize) {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 44_100,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(path, spec).unwrap();
        for n in 0..frames * FRAME_SIZE {
            let (frame, x) = (n / FRAME_SIZE, (n % FRAME_SIZE) as f32 / FRAME_SIZE as f32);
            let value: f32 = (1..=1 + frame)
                .map(|h| (TAU * h as f32 * x).sin() / h as f32)
                .sum();
            writer.write_sample((value * 16_000.0) as i16).unwrap();
        }
        writer.finalize().unwrap();
    }

    #[test]
    fn a_wav_file_becomes_the_table_of_an_oscillator_with_undo() {
        let folder = std::env::temp_dir().join(format!("sounder-wt-import-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("Glass.wav");
        write_table(&path, 4);
        let mut c = offline_controller();
        let track = synth_track(&mut c);
        let owner = ModOwner::Track(track);
        c.sent.clear();
        c.import_wavetable(owner, 1, &path, TableForm::Auto)
            .unwrap();
        let table = c.waves(owner).unwrap().tables[1].clone().unwrap();
        assert_eq!((table.name.as_str(), table.frame_count()), ("Glass", 4));
        let params = &c
            .project
            .track(track)
            .unwrap()
            .instrument
            .as_ref()
            .unwrap()
            .params;
        assert_eq!(params[osc_param(1, WAVE)], TABLE_WAVE);
        assert_eq!(params[osc_param(1, TABLE)], USER_TABLE as f32);
        // The project file keeps the table.
        let text = c.project_file_text();
        assert!(text.contains("version: 18") && text.contains("waves:"));
        c.undo().unwrap();
        assert!(c.waves(owner).unwrap().is_empty());
        let params = &c
            .project
            .track(track)
            .unwrap()
            .instrument
            .as_ref()
            .unwrap()
            .params;
        assert_eq!(params[osc_param(1, TABLE)], 0.0);
        c.redo().unwrap();
        assert_eq!(c.waves(owner).unwrap().tables[1].as_deref(), Some(&*table));
        // Errors: a missing file, an oscillator out of range, a synth without tables.
        assert!(
            c.import_wavetable(owner, 0, &folder.join("none.wav"), TableForm::Auto)
                .is_err()
        );
        assert!(
            c.import_wavetable(owner, 3, &path, TableForm::Auto)
                .is_err()
        );
        let classic = c
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth))),
                None,
            )
            .unwrap();
        assert!(c.waves(ModOwner::Track(classic)).is_err());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn an_audio_clip_becomes_a_table_cut_at_its_pitch() {
        let mut c = offline_controller();
        let track = synth_track(&mut c);
        let owner = ModOwner::Track(track);
        let samples: Vec<f32> = (0..48_000)
            .map(|n| (TAU * 220.0 * n as f32 / 48_000.0).sin() * 0.5)
            .collect();
        let clip = c.add_audio_clip_for_test(ClipModel {
            source: ClipSource::Memory(Arc::new(AudioBuffer::new(
                48_000,
                vec![samples.clone(), samples],
            ))),
            sample_rate: 48_000,
            params: ClipParams::full(48_000, 0.0, 48_000.0),
        });
        assert_eq!(c.audio_clips().len(), 1);
        c.wavetable_from_clip(owner, 0, clip, TableForm::Cut(8))
            .unwrap();
        let table = c.waves(owner).unwrap().tables[0].clone().unwrap();
        assert_eq!(table.frame_count(), 8);
        // One cycle of a sine in each frame: harmonic 1, no harmonic 2.
        let frame = table.frame(3);
        let harmonic = |h: f32| {
            let (mut re, mut im) = (0.0, 0.0);
            for (n, value) in frame.iter().enumerate() {
                let phase = TAU * h * n as f32 / FRAME_SIZE as f32;
                re += value * phase.cos();
                im += value * phase.sin();
            }
            (re * re + im * im).sqrt()
        };
        assert!(harmonic(2.0) < 0.01 * harmonic(1.0));
        assert!(
            c.wavetable_from_clip(owner, 0, ClipId(999), TableForm::Auto)
                .is_err()
        );
    }

    #[test]
    fn remap_curves_and_presets_keep_the_tables() {
        let folder = std::env::temp_dir().join(format!("sounder-wt-preset-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("Two.wav");
        write_table(&path, 2);
        let mut c = offline_controller();
        let track = synth_track(&mut c);
        let owner = ModOwner::Track(track);
        c.import_wavetable(owner, 0, &path, TableForm::Auto)
            .unwrap();
        c.set_remap(owner, 2, vec![[0.5, 0.9], [0.0, 0.0]]).unwrap();
        // The points come in order of x.
        assert_eq!(c.waves(owner).unwrap().remaps[2], [[0.0, 0.0], [0.5, 0.9]]);
        assert!(c.set_remap(owner, 2, vec![[0.0, 0.0]; 65]).is_err());
        let state = c
            .preset_state(sounder_plugin::Owner::Instrument(track))
            .unwrap();
        let text = String::from_utf8(state).unwrap();
        assert!(text.contains("\nwaves 1 ("), "{}", &text[..200]);
        assert_eq!(presets::decode_waves(&text), *c.waves(owner).unwrap());
        // The values of the preset still read: the wavetable line is not a value.
        let values = presets::decode_values(&sounder_dsp::synth2::PARAMS, text.as_bytes()).unwrap();
        assert_eq!(values[osc_param(0, TABLE)], USER_TABLE as f32);
        // Removing the table keeps the remap curve.
        c.set_wavetable(owner, 0, None).unwrap();
        assert!(c.waves(owner).unwrap().tables[0].is_none());
        assert!(!c.waves(owner).unwrap().is_empty());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
