//! Listen to the side-chain of a dynamics device: the user hears what its
//! detector hears, after the side-chain filter. The mute of a tuner works in the same way:
//! while it is on, the output of the tuner is silent.
//!
//! The project never has this state. The controller sends it to the engine
//! that plays, and adds it to each new graph of this engine. An export, a
//! render and a freeze make their own graph from the project, so they do not have it.

use sounder_dsp::effects::{compressor, gate, glue, tools};
use sounder_engine::{Command, DeviceId, DeviceKind, RenderGraph};

use super::Controller;

/// Give the index of the value that lets the user listen to the side-chain or mutes a tuner,
/// or `None` for a device without this function.
fn listen_index(kind: DeviceKind) -> Option<usize> {
    match kind {
        DeviceKind::Compressor => Some(compressor::LISTEN),
        DeviceKind::Glue => Some(glue::LISTEN),
        DeviceKind::Gate => Some(gate::LISTEN),
        DeviceKind::Tuner => Some(tools::TUNER_MUTE),
        _ => None,
    }
}

impl Controller {
    /// Listen to the side-chain of a device, or to the full sound (`None`),
    /// until the next call. It ends by itself when the device is gone or
    /// bypassed. A device without this function changes nothing.
    pub fn listen_to_side_chain(&mut self, device: Option<DeviceId>) {
        let device = device.filter(|id| self.side_listen_index(*id).is_some());
        let old = std::mem::replace(&mut self.side_listening, device);
        if old == device {
            return;
        }
        for (id, value) in [(old, 0.0), (device, 1.0)] {
            if let Some(id) = id
                && let Some(index) = self.side_listen_index(id)
            {
                self.send(Command::SetDeviceParam(id, index, value));
            }
        }
    }

    /// The device whose side-chain the user hears.
    pub fn side_listening(&self) -> Option<DeviceId> {
        self.side_listening
    }

    /// Give the index of the listen value of a device of the project.
    fn side_listen_index(&self, id: DeviceId) -> Option<usize> {
        listen_index(self.project.device(id)?.kind)
    }

    /// End the listening if nobody can hear it. An edit, an undo and a new
    /// state of the project can do this. Each tick calls it.
    pub(super) fn check_side_listen(&mut self) {
        if let Some(id) = self.side_listening {
            let is_on = self.project.device(id).is_some_and(|device| !device.bypass);
            if !is_on {
                self.listen_to_side_chain(None);
            }
        }
    }

    /// Give the listening to a new graph for the engine. A graph has the values
    /// of the project, so it ends the listening of the running device without this.
    pub(super) fn add_side_listen(&mut self, graph: &mut RenderGraph) {
        self.check_side_listen();
        if let Some(id) = self.side_listening
            && let Some(index) = self.side_listen_index(id)
        {
            graph.add_device_value(id, index, 1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use sounder_engine::ChannelTarget;

    use super::*;
    use crate::controller::{DeviceChoice, offline_controller};

    fn with(kind: DeviceKind) -> (Controller, DeviceId) {
        let mut c = offline_controller();
        let choice = DeviceChoice::Builtin(kind);
        let id = c
            .insert_device(ChannelTarget::Master, None, &choice)
            .unwrap();
        (c, id)
    }

    /// The listening is not in the project: so it is not in a file, a preset or an export.
    #[test]
    fn listening_changes_neither_the_project_nor_the_history() {
        for kind in [
            DeviceKind::Compressor,
            DeviceKind::Glue,
            DeviceKind::Gate,
            DeviceKind::Tuner,
        ] {
            let (mut c, id) = with(kind);
            let (device, undo) = (c.project().device(id).cloned(), c.undo_label().is_some());
            c.listen_to_side_chain(Some(id));
            assert_eq!(c.side_listening(), Some(id));
            assert_eq!(c.project().device(id).cloned(), device);
            assert_eq!(c.undo_label().is_some(), undo);
            c.listen_to_side_chain(None);
            assert_eq!(c.side_listening(), None);
        }
    }

    #[test]
    fn listening_ends_with_a_bypass_and_a_removal() {
        let (mut c, id) = with(DeviceKind::Compressor);
        c.listen_to_side_chain(Some(id));
        c.set_device_bypass(id, true).unwrap();
        c.tick();
        assert_eq!(c.side_listening(), None);
        c.set_device_bypass(id, false).unwrap();
        c.listen_to_side_chain(Some(id));
        c.remove_device(id).unwrap();
        c.tick();
        assert_eq!(c.side_listening(), None);
    }

    /// A drag sends one small command for each step, and no new graph. Only a
    /// value that changes the latency needs a graph.
    #[test]
    fn a_value_change_makes_no_new_graph() {
        for kind in [
            DeviceKind::Compressor,
            DeviceKind::Glue,
            DeviceKind::Gate,
            DeviceKind::Limiter,
            DeviceKind::Clipper,
            DeviceKind::Saturator,
            DeviceKind::Redux,
            DeviceKind::Filter,
            DeviceKind::AutoFilter,
            DeviceKind::Chorus,
            DeviceKind::Phaser,
            DeviceKind::AutoPan,
            DeviceKind::GrainDelay,
            DeviceKind::FilterDelay,
            DeviceKind::BeatRepeat,
            DeviceKind::TimeShaper,
            DeviceKind::Vocoder,
            DeviceKind::Utility,
            DeviceKind::Spectrum,
            DeviceKind::Tuner,
            DeviceKind::Loudness,
        ] {
            let (mut c, id) = with(kind);
            let infos = sounder_engine::device_params(kind);
            for (index, info) in infos.iter().enumerate() {
                let is_latency = sounder_engine::param_changes_latency(kind, index);
                for value in [info.max, info.min] {
                    c.sent.clear();
                    c.set_device_param(id, index, value).unwrap();
                    let is_value = |text: &String| text.starts_with("SetDeviceParam(");
                    let values = c.sent.iter().filter(|text| is_value(text)).count();
                    assert_eq!(values, usize::from(!is_latency), "{}", info.name);
                    assert_eq!(c.sent.len(), values, "{}: {:?}", info.name, c.sent);
                }
            }
            c.sent.clear();
            c.listen_to_side_chain(Some(id));
            let expected = usize::from(listen_index(kind).is_some());
            assert_eq!(c.sent.len(), expected, "{:?}", c.sent);
        }
    }

    /// Another project can have a compressor with the same ID.
    #[test]
    fn another_project_ends_the_listening() {
        let (mut c, id) = with(DeviceKind::Glue);
        c.listen_to_side_chain(Some(id));
        c.new_project();
        assert_eq!(c.side_listening(), None);
    }

    /// Each new graph for the engine has the listening, and a graph of the
    /// project (an export) does not have it.
    #[test]
    fn a_new_graph_keeps_the_listening_and_an_export_has_none() {
        use crate::controller::{InstrumentChoice, NewTrack};
        use sounder_engine::{Engine, EngineSettings, InstrumentKind};
        use sounder_model::{MidiArrangementClip, MidiClip, Note, TimelineContent};
        let (mut c, id) = with(DeviceKind::Compressor);
        let synth = InstrumentChoice::Builtin(InstrumentKind::Synth);
        let track = c.add_track(NewTrack::Midi(Some(synth)), None).unwrap();
        let notes = vec![Note::new(0.0, 7_000.0, 36, 100)];
        let content = TimelineContent::Midi(MidiArrangementClip {
            clip: std::sync::Arc::new(MidiClip::new(notes, 7_680.0, false)),
            start: 0.0,
            length: 7_680.0,
            offset: 0.0,
        });
        (c.project.add_clip(track, "Clip", None, content)).unwrap();
        // The side-chain without the low sound is much quieter than the note.
        c.set_device_param(id, compressor::LOW_CUT, 2_000.0)
            .unwrap();
        c.listen_to_side_chain(Some(id));
        let settings = EngineSettings {
            playing: true,
            ..EngineSettings::default()
        };
        let (mut engine, mut handle) = Engine::new(48_000.0, &settings);
        let play = |engine: &mut Engine| {
            let mut block = vec![0.0; 2 * 9_600];
            engine.process(&mut block, 2);
            block.iter().map(|x| x * x).sum::<f32>()
        };
        let mut swap = |graph| assert!(handle.send(Command::SwapGraph(graph)).is_ok());
        engine.set_graph(c.compile_graph(48_000));
        play(&mut engine);
        let listened = play(&mut engine);
        swap(c.compile_graph(48_000));
        play(&mut engine);
        let again = play(&mut engine);
        swap(sounder_engine::compile(c.project(), 48_000));
        play(&mut engine);
        let full = play(&mut engine);
        assert!(listened > 0.0 && listened < full * 0.1, "{listened} {full}");
        assert!(again < full * 0.1, "{again} {full}");
    }

    #[test]
    fn a_device_without_a_side_chain_filter_has_no_listening() {
        let (mut c, id) = with(DeviceKind::Eq);
        c.listen_to_side_chain(Some(id));
        assert_eq!(c.side_listening(), None);
    }
}
