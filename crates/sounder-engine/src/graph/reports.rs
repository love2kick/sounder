//! What the graph gives to the window: meters, loads, traces, scopes and recorded notes.

use rtrb::Producer;
use sounder_dsp::TracePoint;
use sounder_model::{ChannelTarget, DeviceId, InstrumentKind, RecordedEvent, TrackId};

use super::RenderGraph;
use super::instrument::InstrumentMeter;
use crate::devices::{DeviceChain, DeviceMeter};
use crate::midi_fx::trace::MidiPoint;
use crate::mixer::MeterLevels;
use crate::trace::TracedDevices;

/// What a track measures for the window.
#[derive(Default)]
pub(super) struct TrackReports {
    /// The processing time since the last load report, in nanoseconds.
    pub(super) busy_nanos: u64,
    /// The instrument meter of the current meter interval.
    pub(super) instrument: InstrumentMeter,
    /// The queue of the instrument scope, if this track has it.
    pub(super) scope: Option<Producer<f32>>,
}

impl RenderGraph {
    /// Give the note events that the tracks recorded in the last block to `report`.
    pub(crate) fn take_recorded(&mut self, mut report: impl FnMut(TrackId, RecordedEvent)) {
        for track in &mut self.tracks {
            for event in track.midi_in.recorded.drain(..) {
                report(track.id, event);
            }
        }
    }

    /// Give the processing time of each track since the last call (in
    /// nanoseconds) to `report`, and start a new interval.
    pub(crate) fn take_loads(&mut self, mut report: impl FnMut(TrackId, u64)) {
        for track in &mut self.tracks {
            report(track.id, std::mem::take(&mut track.reports.busy_nanos));
        }
    }

    /// Give the meter values of each effect device to `report` and start a new meter interval.
    pub(crate) fn take_device_meters(&mut self, mut report: impl FnMut(DeviceId, DeviceMeter)) {
        for chain in self.chains_mut() {
            chain.take_meters(&mut report);
        }
        for rack in self.instrument_racks_mut() {
            rack.take_meters(&mut report);
        }
    }

    /// Trace the devices of `traced` and no other one (see [`crate::Command::SetTraced`]).
    /// `rate` is the sample rate in Hz.
    pub(crate) fn set_traced(&mut self, traced: &TracedDevices, rate: f32) {
        for chain in self.chains_mut() {
            chain.set_traced(traced, rate);
        }
        for rack in self.instrument_racks_mut() {
            for chain in rack.device_chains_mut() {
                chain.set_traced(traced, rate);
            }
        }
        for track in &mut self.tracks {
            track.midi_fx.set_traced(traced);
        }
    }

    /// Give the new notes and the state of the traced MIDI effects to `report`.
    pub(crate) fn take_midi_traces(&mut self, mut report: impl FnMut(DeviceId, MidiPoint)) {
        for track in &mut self.tracks {
            track.midi_fx.take_traces(&mut report);
        }
    }

    /// Give the new points of the traced devices to `report`, the oldest first.
    pub(crate) fn take_traces(&mut self, mut report: impl FnMut(DeviceId, TracePoint)) {
        for chain in self.chains_mut() {
            chain.take_traces(&mut report);
        }
        for rack in self.instrument_racks_mut() {
            for chain in rack.device_chains_mut() {
                chain.take_traces(&mut report);
            }
        }
    }

    /// Give the instrument meter of each MIDI track to `report` and start a new meter interval.
    pub(crate) fn take_instrument_meters(
        &mut self,
        mut report: impl FnMut(TrackId, InstrumentMeter),
    ) {
        for track in self.tracks.iter_mut().filter(|t| t.midi) {
            let mut meter = std::mem::take(&mut track.reports.instrument);
            meter.held = track.held_notes;
            if let Some(node) = &track.instrument {
                meter.voices = node.instrument.active_voices().min(usize::from(u16::MAX)) as u16;
                meter.display = node.instrument.display_value();
            }
            report(track.id, meter);
        }
    }

    /// Give the drum pads that started a hit since the last call to `report`,
    /// for each track with a hit: bit `n` is pad `n` (from 0).
    pub(crate) fn take_pad_hits(&mut self, mut report: impl FnMut(TrackId, u16)) {
        for track in &mut self.tracks {
            if let Some(node) = &mut track.instrument
                && node.kind == InstrumentKind::Drums
            {
                let hits = node.instrument.take_pad_hits();
                if hits != 0 {
                    report(track.id, hits);
                }
            }
        }
    }

    /// Send the output of device `id`, also in a rack, to the spectrum queue `scope`.
    ///
    /// # Errors
    ///
    /// Gives the queue back if the graph has no such device.
    pub(crate) fn set_scope(
        &mut self,
        id: DeviceId,
        mut scope: Producer<[f32; 2]>,
    ) -> Result<(), Producer<[f32; 2]>> {
        for chain in self.chains_mut() {
            match chain.set_scope(id, scope) {
                Ok(()) => return Ok(()),
                Err(back) => scope = back,
            }
        }
        for rack in self.instrument_racks_mut() {
            for chain in rack.device_chains_mut() {
                match chain.set_scope(id, scope) {
                    Ok(()) => return Ok(()),
                    Err(back) => scope = back,
                }
            }
        }
        Err(scope)
    }

    /// Take the spectrum queue back from the device that has it.
    pub(crate) fn take_scope(&mut self) -> Option<Producer<[f32; 2]>> {
        let found = self.chains_mut().find_map(DeviceChain::take_scope);
        found.or_else(|| {
            let mut racks = self.instrument_racks_mut();
            racks.find_map(|rack| rack.device_chains_mut().find_map(DeviceChain::take_scope))
        })
    }

    /// Send the output of the instrument of `track` to the instrument scope queue `scope`.
    ///
    /// # Errors
    ///
    /// Gives the queue back if the graph has no such track.
    pub(crate) fn set_instrument_scope(
        &mut self,
        track: TrackId,
        scope: Producer<f32>,
    ) -> Result<(), Producer<f32>> {
        match self.track_mut(track) {
            Some(node) => {
                node.reports.scope = Some(scope);
                Ok(())
            }
            None => Err(scope),
        }
    }

    /// Take the instrument scope queue back from the track that has it.
    pub(crate) fn take_instrument_scope(&mut self) -> Option<Producer<f32>> {
        self.tracks.iter_mut().find_map(|t| t.reports.scope.take())
    }

    /// Give the meter levels of all channels to `report` and start new meter intervals.
    pub(crate) fn take_meters(&mut self, mut report: impl FnMut(ChannelTarget, MeterLevels)) {
        for track in &mut self.tracks {
            report(ChannelTarget::Track(track.id), track.strip.meter.take());
        }
        for ret in &mut self.returns {
            report(ChannelTarget::Return(ret.id), ret.strip.meter.take());
        }
        report(ChannelTarget::Master, self.master.meter.take());
    }
}
