//! The bands of the distortion: split, remove and copy a band, the band that
//! sounds alone and the band whose level the window shows.
//!
//! The bands are in the order of their frequencies, so a new band or a
//! removed band moves the values of the bands above it to another number.
//! Automation, controllers and modulators stay with the number. A text tells it.

use std::cmp::Ordering;
use std::time::{Duration, Instant};

use sounder_dsp::effects::crossover::MIN_RATIO;
use sounder_dsp::effects::distortion::{self, BAND, BANDS, COUNT, Response, SPLIT, bands_of_value};
use sounder_engine::{Command, DeviceId, DeviceKind, RenderGraph, device_params};

use super::{Controller, NoticeKind};

/// A device and one of its bands (from 0).
type BandRef = (DeviceId, usize);

/// The state of the distortion functions that is not in the project.
#[derive(Debug, Default)]
pub(super) struct DistortionState {
    solo: Option<BandRef>,
    /// The band whose level the window shows, and the time of the last command.
    watched: Option<(BandRef, Instant)>,
}

/// The time after which the controller asks again for a level that does not
/// come: a new device instance does not know the band.
const WATCH_AGAIN: Duration = Duration::from_millis(500);

/// The parameters that take a value from another band or split: (from, to).
type Moves = Vec<(usize, usize)>;

/// Give the moves of all values of a band into another one.
fn band_moves(from: usize, to: usize) -> impl Iterator<Item = (usize, usize)> {
    BAND[from].all().into_iter().zip(BAND[to].all())
}

/// Give the lowest and the highest frequency for split `n` (from 0) between
/// its neighbors in `splits` (all splits in use, in Hz).
pub fn split_range(splits: &[f32], n: usize) -> (f32, f32) {
    let info = &device_params(DeviceKind::Distortion)[SPLIT];
    let low = n.checked_sub(1).map(|n| splits[n] * MIN_RATIO);
    let high = splits.get(n + 1).map(|hz| hz / MIN_RATIO);
    (
        low.unwrap_or(info.min).max(info.min),
        high.unwrap_or(info.max).min(info.max),
    )
}

impl Controller {
    /// Give the parameter values of a distortion.
    fn distortion_values(&self, id: DeviceId) -> Result<Vec<f32>, String> {
        let device = (self.project.device(id))
            .filter(|device| device.kind == DeviceKind::Distortion)
            .ok_or_else(|| format!("Device {id} is not a Distortion. Select a Distortion."))?;
        let infos = device_params(device.kind);
        let value = |n: usize| device.params.get(n).copied().unwrap_or(infos[n].default);
        Ok((0..infos.len()).map(value).collect())
    }

    /// Split the band of a distortion at `hz` in one undo step. Both parts
    /// have the values of the band. The bands above it move one number up.
    /// Give the new band (from 0): the upper part.
    ///
    /// # Errors
    ///
    /// Gives a message if the device is no distortion, if all bands are in
    /// use, or if the band is too small.
    pub fn split_distortion_band(&mut self, id: DeviceId, hz: f32) -> Result<usize, String> {
        let values = self.distortion_values(id)?;
        let rate = self.sample_rate().unwrap_or(48_000) as f32;
        let splits = Response::new(&values, rate).splits().to_vec();
        let count = splits.len() + 1;
        if count == BANDS {
            return Err(format!(
                "All {BANDS} bands are in use. Remove a band first."
            ));
        }
        let band = splits.iter().filter(|split| **split <= hz).count();
        // The new split is between the two splits of the band.
        let mut new = splits.clone();
        new.insert(band, hz);
        let (low, high) = split_range(&new, band);
        if low > high {
            return Err("This band is too small to split. Move a split line first.".to_owned());
        }
        new[band] = hz.clamp(low, high);

        let mut moves: Moves = Vec::new();
        for from in band + 1..count {
            moves.extend(band_moves(from, from + 1));
        }
        for from in band..splits.len() {
            moves.push((SPLIT + from, SPLIT + from + 1));
        }
        let copy = band_moves(band, band + 1).map(|(from, to)| (to, values[from]));
        let mut changes: Vec<(usize, f32)> = copy.collect();
        changes.extend(moves.iter().map(|(from, to)| (*to, values[*from])));
        // The splits as the engine uses them: automation can have crossed two of them.
        changes.extend((new.iter().enumerate()).map(|(n, hz)| (SPLIT + n, *hz)));
        changes.push((COUNT, count as f32));
        self.move_distortion_bands(id, "Split band", &changes, &moves)?;
        self.move_distortion_solo(id, |n| Some(if n > band { n + 1 } else { n }));
        Ok(band + 1)
    }

    /// Remove a band (from 0) of a distortion in one undo step. The band below
    /// it (for the lowest band, the one above it) takes its range. The bands
    /// above it move one number down.
    ///
    /// # Errors
    ///
    /// Gives a message if the device is no distortion, or if the band is not
    /// in use or the last one.
    pub fn remove_distortion_band(&mut self, id: DeviceId, band: usize) -> Result<(), String> {
        let values = self.distortion_values(id)?;
        let count = bands_of_value(values[COUNT]);
        if band >= count {
            return Err(format!("Band {} is not in use.", band + 1));
        }
        if count == 1 {
            return Err(
                "The last band stays. Set its type to Clean, or remove the device.".to_owned(),
            );
        }
        let mut moves: Moves = Vec::new();
        for from in band + 1..count {
            moves.extend(band_moves(from, from - 1));
        }
        for from in band.max(1)..count - 1 {
            moves.push((SPLIT + from, SPLIT + from - 1));
        }
        let mut changes: Vec<(usize, f32)> = (moves.iter())
            .map(|(from, to)| (*to, values[*from]))
            .collect();
        changes.push((COUNT, count as f32 - 2.0));
        self.move_distortion_bands(id, "Remove band", &changes, &moves)?;
        self.move_distortion_solo(id, |n| match n.cmp(&band) {
            Ordering::Less => Some(n),
            Ordering::Equal => None,
            Ordering::Greater => Some(n - 1),
        });
        Ok(())
    }

    /// Change the values of a distortion in one undo step, and tell the user
    /// which automation stays with the old number of its band or split.
    fn move_distortion_bands(
        &mut self,
        id: DeviceId,
        label: &str,
        changes: &[(usize, f32)],
        moves: &[(usize, usize)],
    ) -> Result<(), String> {
        // `Band 3` of `Band 3 drive`, or the full name of a split.
        let name = |index: usize| {
            let info = &device_params(DeviceKind::Distortion)[index];
            match distortion::band_of(index) {
                Some(_) => info.group,
                None => info.name,
            }
        };
        let mut texts: Vec<String> = Vec::new();
        for (from, to) in moves
            .iter()
            .filter(|(from, _)| self.is_controlled(id, *from))
        {
            let (old, new) = (name(*from), name(*to).to_lowercase());
            let number = old.rsplit(' ').next().unwrap_or(old);
            let text =
                format!("{old} is now {new}. Its automation stays with the number {number}.");
            if !texts.contains(&text) {
                texts.push(text);
            }
        }
        self.edit_device(id, label, changes)?;
        if !texts.is_empty() {
            self.notice(NoticeKind::Info, texts.join(" "));
        }
        Ok(())
    }

    /// Copy all values of a band (from 0) to the other bands in use in one undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the device is no distortion or the band is not in use.
    pub fn copy_distortion_band(&mut self, id: DeviceId, band: usize) -> Result<(), String> {
        let values = self.distortion_values(id)?;
        let count = bands_of_value(values[COUNT]);
        if band >= count {
            return Err(format!("Band {} is not in use.", band + 1));
        }
        let changes: Vec<(usize, f32)> = (0..count)
            .filter(|to| *to != band)
            .flat_map(|to| band_moves(band, to))
            .map(|(from, to)| (to, values[from]))
            .collect();
        self.edit_device(id, "Copy band", &changes)
    }

    /// Let one band (from 0) of a distortion sound alone, or all bands
    /// (`None`), until the next call. The project does not change, and an export
    /// never has it. The solo ends by itself when its band does not run any more
    /// (see [`Self::check_distortion_solo`]).
    pub fn solo_distortion_band(&mut self, band: Option<BandRef>) {
        let old = std::mem::replace(&mut self.distortion.solo, band);
        if old == band {
            return;
        }
        if let Some((id, _)) = old {
            self.send(Command::SetDeviceParam(id, distortion::SOLO, 0.0));
        }
        if let Some((id, band)) = band {
            let number = (band + 1) as f32;
            self.send(Command::SetDeviceParam(id, distortion::SOLO, number));
        }
    }

    /// Give the solo its new band number after a split or a remove.
    fn move_distortion_solo(&mut self, id: DeviceId, place: impl Fn(usize) -> Option<usize>) {
        if let Some((device, band)) = self.distortion.solo
            && device == id
        {
            self.solo_distortion_band(place(band).map(|band| (id, band)));
        }
    }

    /// End the solo if nobody can hear or see it: the device is gone or
    /// bypassed, or its band does not run. An edit, an undo and a new state of
    /// the project can do this. Each tick calls it.
    pub(super) fn check_distortion_solo(&mut self) {
        if self
            .distortion
            .solo
            .is_some_and(|solo| !self.can_solo(solo))
        {
            self.solo_distortion_band(None);
        }
    }

    /// Tell if a band of a distortion runs and the device is on.
    fn can_solo(&self, (id, band): BandRef) -> bool {
        let is_on = self.project.device(id).is_some_and(|device| !device.bypass);
        is_on
            && self
                .distortion_values(id)
                .is_ok_and(|values| band < bands_of_value(values[COUNT]))
    }

    /// Forget the solo before another project comes: its devices can have the same IDs.
    pub(super) fn forget_distortion_solo(&mut self) {
        self.distortion = DistortionState::default();
    }

    /// Give the solo to a new graph for the engine. A graph has the values of
    /// the project, so it ends the solo of the running device without this.
    pub(super) fn add_distortion_solo(&mut self, graph: &mut RenderGraph) {
        self.check_distortion_solo();
        if let Some((id, band)) = self.distortion.solo {
            graph.add_device_value(id, distortion::SOLO, (band + 1) as f32);
        }
    }

    /// The band of a distortion that sounds alone.
    pub fn distortion_solo(&self) -> Option<BandRef> {
        self.distortion.solo
    }

    /// Tell if [`Self::watch_distortion_band`] has something to do for a band.
    pub fn needs_distortion_watch(&self, band: BandRef) -> bool {
        match self.distortion.watched {
            Some((watched, time)) if watched == band => {
                self.device_status(band.0).is_some()
                    && self.distortion_level(band).is_none()
                    && time.elapsed() > WATCH_AGAIN
            }
            _ => true,
        }
    }

    /// Ask the engine for the level of a band (from 0) of a distortion (see
    /// [`Self::distortion_level`]).
    pub fn watch_distortion_band(&mut self, band: BandRef) {
        self.distortion.watched = Some((band, Instant::now()));
        let number = (band.1 + 1) as f32;
        self.send(Command::SetDeviceParam(band.0, distortion::WATCH, number));
    }

    /// The peak level of the watched band after its drive in dB, or `None` if
    /// the engine does not send it.
    pub fn distortion_level(&self, band: BandRef) -> Option<f32> {
        (self.distortion.watched).filter(|(watched, _)| *watched == band)?;
        let level = self.device_status(band.0)?.display;
        level.is_finite().then_some(level)
    }
}

#[cfg(test)]
mod tests {
    use sounder_engine::ChannelTarget;
    use sounder_model::{AutomationOwner, AutomationTarget};

    use super::*;
    use crate::controller::{DeviceChoice, InstrumentChoice, NewTrack, offline_controller};

    /// A controller with a new distortion on the master.
    fn with_distortion() -> (Controller, DeviceId) {
        let mut c = offline_controller();
        let choice = DeviceChoice::Builtin(DeviceKind::Distortion);
        let id = c
            .insert_device(ChannelTarget::Master, None, &choice)
            .unwrap();
        (c, id)
    }

    fn params(c: &Controller, id: DeviceId) -> Vec<f32> {
        c.project().device(id).unwrap().params.clone()
    }

    /// The drives of the bands in use and the splits.
    fn state(c: &Controller, id: DeviceId) -> (Vec<f32>, Vec<f32>) {
        let values = params(c, id);
        let count = bands_of_value(values[COUNT]);
        let drives = BAND[..count].iter().map(|band| values[band.drive]);
        (drives.collect(), values[SPLIT..SPLIT + count - 1].to_vec())
    }

    #[test]
    fn a_split_moves_the_bands_above_it_in_one_undo_step() {
        let (mut c, id) = with_distortion();
        c.set_device_params(id, &[(BAND[0].drive, 1.0), (BAND[1].drive, 2.0)])
            .unwrap();
        let (before, depth) = (params(&c, id), c.history_depth());
        assert_eq!(c.split_distortion_band(id, 2_000.0), Ok(2));
        assert_eq!(state(&c, id), (vec![1.0, 2.0, 2.0], vec![150.0, 2_000.0]));
        assert_eq!(c.history_depth(), depth + 1);
        c.set_device_param(id, BAND[2].drive, 3.0).unwrap();
        // The lowest band: all others move up.
        assert_eq!(c.split_distortion_band(id, 60.0), Ok(1));
        let expected = (vec![1.0, 1.0, 2.0, 3.0], vec![60.0, 150.0, 2_000.0]);
        assert_eq!(state(&c, id), expected);
        let error = c.split_distortion_band(id, 700.0).unwrap_err();
        assert_eq!(error, "All 4 bands are in use. Remove a band first.");
        for _ in 0..3 {
            c.undo().unwrap();
        }
        assert_eq!(params(&c, id), before);
    }

    #[test]
    fn a_split_stays_apart_from_its_neighbors() {
        let (mut c, id) = with_distortion();
        c.split_distortion_band(id, 155.0).unwrap();
        let (_, splits) = state(&c, id);
        assert!((splits[1] / 150.0 - MIN_RATIO).abs() < 1e-4, "{splits:?}");
        // Between two lines at 1/3 octave there is no room.
        let error = c.split_distortion_band(id, 170.0).unwrap_err();
        assert!(error.starts_with("This band is too small"), "{error}");
        c.split_distortion_band(id, 20.0).unwrap();
        assert_eq!(state(&c, id).1[0], 40.0);
    }

    #[test]
    fn a_removed_band_gives_its_range_to_its_neighbor() {
        let (mut c, id) = with_distortion();
        c.split_distortion_band(id, 1_000.0).unwrap();
        c.split_distortion_band(id, 5_000.0).unwrap();
        let drives = [1.0, 2.0, 3.0, 4.0];
        let changes: Vec<_> = BAND.iter().map(|band| band.drive).zip(drives).collect();
        c.set_device_params(id, &changes).unwrap();
        let depth = c.history_depth();
        c.remove_distortion_band(id, 1).unwrap();
        assert_eq!(c.history_depth(), depth + 1);
        assert_eq!(state(&c, id), (vec![1.0, 3.0, 4.0], vec![1_000.0, 5_000.0]));
        c.remove_distortion_band(id, 0).unwrap();
        assert_eq!(state(&c, id), (vec![3.0, 4.0], vec![5_000.0]));
        c.remove_distortion_band(id, 1).unwrap();
        assert_eq!(state(&c, id), (vec![3.0], vec![]));
        assert!(c.remove_distortion_band(id, 1).is_err());
        let error = c.remove_distortion_band(id, 0).unwrap_err();
        assert!(error.starts_with("The last band stays."), "{error}");
        let eq = DeviceChoice::Builtin(DeviceKind::Eq);
        let eq = c.insert_device(ChannelTarget::Master, None, &eq).unwrap();
        let error = c.remove_distortion_band(eq, 0).unwrap_err();
        assert!(error.ends_with("Select a Distortion."), "{error}");
    }

    #[test]
    fn automation_of_a_moved_band_gives_a_text() {
        let (mut c, id) = with_distortion();
        for index in [BAND[1].drive, BAND[1].level, SPLIT] {
            let lane = AutomationTarget::Device(id, index);
            c.add_automation_lane(AutomationOwner::Master, lane)
                .unwrap();
        }
        c.take_notices();
        c.split_distortion_band(id, 60.0).unwrap();
        // The notices before it tell that the automation is off after an edit.
        let text = c.take_notices().pop().map(|notice| notice.text);
        assert_eq!(
            text.as_deref(),
            Some(
                "Band 2 is now band 3. Its automation stays with the number 2. \
              Split 1 is now split 2. Its automation stays with the number 1."
            )
        );
        let lanes: Vec<_> = c.project().all_lanes().map(|lane| lane.target).collect();
        assert!(lanes.contains(&AutomationTarget::Device(id, BAND[1].drive)));
        // Above the moved bands nothing changes.
        c.split_distortion_band(id, 9_000.0).unwrap();
        assert!(c.take_notices().is_empty());
    }

    #[test]
    fn a_copy_goes_to_the_bands_in_use() {
        let (mut c, id) = with_distortion();
        c.split_distortion_band(id, 2_000.0).unwrap();
        c.set_device_params(id, &[(BAND[2].drive, 30.0), (BAND[2].kind, 4.0)])
            .unwrap();
        c.copy_distortion_band(id, 2).unwrap();
        let values = params(&c, id);
        for band in &BAND[..3] {
            assert_eq!((values[band.drive], values[band.kind]), (30.0, 4.0));
        }
        assert_ne!(values[BAND[3].drive], 30.0);
        assert!(c.copy_distortion_band(id, 3).is_err());
    }

    #[test]
    fn solo_and_watch_change_neither_the_project_nor_the_history() {
        let (mut c, id) = with_distortion();
        let (before, depth) = (params(&c, id), c.history_depth());
        c.solo_distortion_band(Some((id, 1)));
        assert_eq!(c.distortion_solo(), Some((id, 1)));
        c.solo_distortion_band(None);
        assert_eq!(c.distortion_solo(), None);
        assert!(c.needs_distortion_watch((id, 1)));
        c.watch_distortion_band((id, 1));
        assert!(!c.needs_distortion_watch((id, 1)));
        assert_eq!(c.distortion_level((id, 1)), None, "no engine runs");
        assert_eq!((params(&c, id), c.history_depth()), (before, depth));
    }

    /// The solo stays with its band and ends when the band does not sound any more.
    #[test]
    fn the_solo_follows_its_band_and_ends_with_it() {
        let (mut c, id) = with_distortion();
        c.solo_distortion_band(Some((id, 1)));
        c.split_distortion_band(id, 60.0).unwrap();
        assert_eq!(c.distortion_solo(), Some((id, 2)));
        c.split_distortion_band(id, 9_000.0).unwrap();
        assert_eq!(c.distortion_solo(), Some((id, 2)));
        c.remove_distortion_band(id, 0).unwrap();
        assert_eq!(c.distortion_solo(), Some((id, 1)));
        c.sent.clear();
        c.remove_distortion_band(id, 1).unwrap();
        assert_eq!(c.distortion_solo(), None);
        let end = format!("SetDeviceParam({id:?}, {}, 0.0)", distortion::SOLO);
        assert!(c.sent.contains(&end), "{:?}", c.sent);

        // Each of these ends the solo of band 2 in the next tick.
        let ends: [fn(&mut Controller, DeviceId); 4] = [
            |c, id| c.set_device_param(id, COUNT, 0.0).map(drop).unwrap(),
            |c, id| c.set_device_bypass(id, true).unwrap(),
            |c, id| c.remove_device(id).unwrap(),
            |c, _| {
                c.undo().unwrap();
            },
        ];
        for (n, end) in ends.into_iter().enumerate() {
            let (mut c, id) = with_distortion();
            c.solo_distortion_band(Some((id, 1)));
            c.tick();
            assert_eq!(c.distortion_solo(), Some((id, 1)), "{n}");
            end(&mut c, id);
            c.tick();
            assert_eq!(c.distortion_solo(), None, "{n}");
        }
    }

    /// Another project can have a distortion with the same ID: its solo is off.
    #[test]
    fn another_project_ends_the_solo() {
        let (mut c, id) = with_distortion();
        c.solo_distortion_band(Some((id, 1)));
        c.new_project();
        assert_eq!(c.distortion_solo(), None);
    }

    /// Each new graph for the engine has the solo, also right after the swap,
    /// and a graph of the project (an export) does not have it.
    #[test]
    fn a_new_graph_keeps_the_solo_and_an_export_has_none() {
        use sounder_engine::{Engine, EngineSettings};
        use sounder_model::{MidiArrangementClip, MidiClip, Note, TimelineContent};
        let (mut c, id) = with_distortion();
        let synth = InstrumentChoice::Builtin(sounder_engine::InstrumentKind::Synth);
        let track = c.add_track(NewTrack::Midi(Some(synth)), None).unwrap();
        let notes = vec![Note::new(0.0, 7_000.0, 48, 100)];
        let content = TimelineContent::Midi(MidiArrangementClip {
            clip: std::sync::Arc::new(MidiClip::new(notes, 7_680.0, false)),
            start: 0.0,
            length: 7_680.0,
            offset: 0.0,
        });
        (c.project.add_clip(track, "Clip", None, content)).unwrap();
        // The band over 16 kHz has nearly nothing of a low note.
        c.set_device_param(id, SPLIT, 16_000.0).unwrap();
        c.solo_distortion_band(Some((id, 1)));

        let settings = EngineSettings {
            playing: true,
            ..EngineSettings::default()
        };
        let (mut engine, mut handle) = Engine::new(48_000.0, &settings);
        let play = |engine: &mut Engine| {
            let mut block = vec![0.0; 2 * 4_800];
            engine.process(&mut block, 2);
            block.iter().fold(0.0_f32, |peak, x| peak.max(x.abs()))
        };
        engine.set_graph(c.compile_graph(48_000));
        play(&mut engine);
        assert!(play(&mut engine) < 0.01);
        // The running device goes into the new graph: no block has the other band.
        let mut swap = |graph| assert!(handle.send(Command::SwapGraph(graph)).is_ok());
        swap(c.compile_graph(48_000));
        assert!(play(&mut engine) < 0.01);
        swap(sounder_engine::compile(c.project(), 48_000));
        play(&mut engine);
        assert!(play(&mut engine) > 0.05);
        assert_eq!(params(&c, id).len(), distortion::PARAMS.len());
    }
}
