//! The solo of a band: one band of a distortion or of a multiband compressor
//! sounds alone.
//!
//! The project never has this state. The controller sends it to the engine
//! that plays, and adds it to each new graph of this engine. An export, a
//! render and a freeze make their own graph from the project, so they do not have it.

use sounder_dsp::effects::{distortion, multiband};
use sounder_engine::{Command, DeviceId, DeviceKind, RenderGraph};

use super::Controller;

/// A device and one of its bands (from 0).
pub(super) type BandRef = (DeviceId, usize);

/// Give the index of the value that selects the band of the solo, or `None`
/// for a device without bands.
fn solo_index(kind: DeviceKind) -> Option<usize> {
    match kind {
        DeviceKind::Distortion => Some(distortion::SOLO),
        DeviceKind::Multiband => Some(multiband::SOLO),
        _ => None,
    }
}

impl Controller {
    /// Let one band (from 0) of a device sound alone, or all bands (`None`),
    /// until the next call. The project does not change, and an export never
    /// has it. The solo ends by itself when its band does not run any more
    /// (see [`Self::check_band_solo`]). A device without bands changes nothing.
    pub fn solo_band(&mut self, band: Option<BandRef>) {
        let band = band.filter(|(id, _)| self.solo_index(*id).is_some());
        let old = std::mem::replace(&mut self.band_solo, band);
        if old == band {
            return;
        }
        if let Some((id, _)) = old {
            self.send_solo(id, 0.0);
        }
        if let Some((id, band)) = band {
            self.send_solo(id, (band + 1) as f32);
        }
    }

    /// Send the number of the band that sounds alone (0 for all bands) to a device.
    fn send_solo(&mut self, id: DeviceId, number: f32) {
        // A device that is gone has no solo to end.
        if let Some(index) = self.solo_index(id) {
            self.send(Command::SetDeviceParam(id, index, number));
        }
    }

    /// The band that sounds alone and its device.
    pub fn band_solo(&self) -> Option<BandRef> {
        self.band_solo
    }

    /// Give the name of a band (from 0) of a device in a sentence: `band 2` or `band Mid`.
    pub fn band_name(&self, id: DeviceId, band: usize) -> String {
        let kind = self.project.device(id).map(|device| device.kind);
        match multiband::BAND_NAMES.get(band) {
            Some(name) if kind == Some(DeviceKind::Multiband) => format!("band {name}"),
            _ => format!("band {}", band + 1),
        }
    }

    /// Give the index of the solo value of a device of the project.
    fn solo_index(&self, id: DeviceId) -> Option<usize> {
        solo_index(self.project.device(id)?.kind)
    }

    /// End the solo if nobody can hear or see it: the device is gone or
    /// bypassed, or its band does not run. An edit, an undo and a new state of
    /// the project can do this. Each tick calls it.
    pub(super) fn check_band_solo(&mut self) {
        if self.band_solo.is_some_and(|solo| !self.can_solo(solo)) {
            self.solo_band(None);
        }
    }

    /// Tell if a band runs and its device is on.
    fn can_solo(&self, (id, band): BandRef) -> bool {
        let Some(device) = self.project.device(id).filter(|device| !device.bypass) else {
            return false;
        };
        let count = match device.kind {
            DeviceKind::Multiband => multiband::BANDS,
            _ => self.distortion_bands(id),
        };
        band < count
    }

    /// Forget the solo and the shown level of a band before another project
    /// comes: its devices can have the same IDs.
    pub(super) fn forget_bands(&mut self) {
        self.band_solo = None;
        self.distortion = super::distortion::DistortionState::default();
    }

    /// Give the solo to a new graph for the engine. A graph has the values of
    /// the project, so it ends the solo of the running device without this.
    pub(super) fn add_band_solo(&mut self, graph: &mut RenderGraph) {
        self.check_band_solo();
        if let Some((id, band)) = self.band_solo
            && let Some(index) = self.solo_index(id)
        {
            graph.add_device_value(id, index, (band + 1) as f32);
        }
    }
}

#[cfg(test)]
mod tests {
    use sounder_engine::{ChannelTarget, Engine, EngineSettings, InstrumentKind};
    use sounder_model::{MidiArrangementClip, MidiClip, Note, TimelineContent};

    use super::*;
    use crate::controller::{DeviceChoice, InstrumentChoice, NewTrack, offline_controller};

    /// The devices with bands, and the parameter of their highest split.
    const KINDS: [(DeviceKind, usize); 2] = [
        (DeviceKind::Distortion, distortion::SPLIT),
        (DeviceKind::Multiband, multiband::HIGH_SPLIT),
    ];

    fn with(kind: DeviceKind) -> (Controller, DeviceId) {
        let mut c = offline_controller();
        let choice = DeviceChoice::Builtin(kind);
        let id = c
            .insert_device(ChannelTarget::Master, None, &choice)
            .unwrap();
        (c, id)
    }

    /// The solo is not in the project: so it is not in a file, a preset or an export.
    #[test]
    fn a_solo_changes_neither_the_project_nor_the_history() {
        for (kind, _) in KINDS {
            let (mut c, id) = with(kind);
            let (device, depth) = (c.project().device(id).cloned(), c.history_depth());
            c.sent.clear();
            c.solo_band(Some((id, 1)));
            assert_eq!(c.band_solo(), Some((id, 1)));
            c.solo_band(None);
            assert_eq!(c.band_solo(), None);
            // Two small commands, no graph.
            let all = c
                .sent
                .iter()
                .all(|text| text.starts_with("SetDeviceParam("));
            assert!(all && c.sent.len() == 2, "{:?}", c.sent);
            assert_eq!(c.project().device(id).cloned(), device);
            assert_eq!(c.history_depth(), depth);
        }
        let (mut c, id) = with(DeviceKind::Eq);
        c.solo_band(Some((id, 0)));
        assert_eq!(c.band_solo(), None);
    }

    /// The solo ends with a bypass, a removal, an undo and another project.
    #[test]
    fn the_solo_ends_with_its_device() {
        let ends: [fn(&mut Controller, DeviceId); 4] = [
            |c, id| c.set_device_bypass(id, true).unwrap(),
            |c, id| c.remove_device(id).unwrap(),
            |c, _| {
                c.undo().unwrap();
            },
            |c, _| c.new_project(),
        ];
        for (kind, _) in KINDS {
            for (n, end) in ends.into_iter().enumerate() {
                let (mut c, id) = with(kind);
                c.solo_band(Some((id, 1)));
                c.tick();
                assert_eq!(c.band_solo(), Some((id, 1)), "{n}");
                end(&mut c, id);
                c.tick();
                assert_eq!(c.band_solo(), None, "{n}");
            }
        }
    }

    /// The solo goes from one device to another one: only one band sounds alone.
    #[test]
    fn a_new_solo_ends_the_one_of_another_device() {
        let (mut c, first) = with(DeviceKind::Distortion);
        let choice = DeviceChoice::Builtin(DeviceKind::Multiband);
        let second = c.insert_device(ChannelTarget::Master, None, &choice);
        let second = second.unwrap();
        c.solo_band(Some((first, 0)));
        c.sent.clear();
        c.solo_band(Some((second, 2)));
        let command = |id: DeviceId, index: usize, value: f32| {
            format!("SetDeviceParam({id:?}, {index}, {value:?})")
        };
        let wanted = [
            command(first, distortion::SOLO, 0.0),
            command(second, multiband::SOLO, 3.0),
        ];
        assert_eq!(c.sent, wanted);
        assert_eq!(c.band_name(first, 0), "band 1");
        assert_eq!(c.band_name(second, 2), "band High");
    }

    /// Each new graph for the engine has the solo, also right after the swap,
    /// and a graph of the project (an export) does not have it.
    #[test]
    fn a_new_graph_keeps_the_solo_and_an_export_has_none() {
        for (kind, split) in KINDS {
            let (mut c, id) = with(kind);
            let synth = InstrumentChoice::Builtin(InstrumentKind::Synth);
            let track = c.add_track(NewTrack::Midi(Some(synth)), None).unwrap();
            let notes = vec![Note::new(0.0, 7_000.0, 48, 100)];
            let content = TimelineContent::Midi(MidiArrangementClip {
                clip: std::sync::Arc::new(MidiClip::new(notes, 7_680.0, false)),
                start: 0.0,
                length: 7_680.0,
                offset: 0.0,
            });
            (c.project.add_clip(track, "Clip", None, content)).unwrap();
            // The highest band has nearly nothing of a low note.
            c.set_device_param(id, split, 16_000.0).unwrap();
            let last = if kind == DeviceKind::Multiband { 2 } else { 1 };
            c.solo_band(Some((id, last)));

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
            // The running device goes into the new graph: no block has the other bands.
            let mut swap = |graph| assert!(handle.send(Command::SwapGraph(graph)).is_ok());
            swap(c.compile_graph(48_000));
            assert!(play(&mut engine) < 0.01);
            swap(sounder_engine::compile(c.project(), 48_000));
            play(&mut engine);
            assert!(play(&mut engine) > 0.05);
        }
    }

    /// A drag of a value of the multiband compressor sends one small command
    /// for each step, and no new graph.
    #[test]
    fn a_value_change_of_the_multiband_compressor_makes_no_new_graph() {
        let (mut c, id) = with(DeviceKind::Multiband);
        for (index, info) in multiband::PARAMS.iter().enumerate() {
            for value in [info.max, info.min] {
                c.sent.clear();
                c.set_device_param(id, index, value).unwrap();
                assert_eq!(c.sent.len(), 1, "{}: {:?}", info.name, c.sent);
                assert!(c.sent[0].starts_with("SetDeviceParam("), "{:?}", c.sent);
            }
        }
    }
}
