//! The new graph takes the state of the old graph, so a change has no click.

use sounder_model::InstrumentKind;

use super::RenderGraph;
use super::instrument::{rack_of, sampler_of};
use crate::chain_patch::patch_synth;
use crate::devices::DeviceChain;
use crate::mixer::continued;

impl RenderGraph {
    /// Continue the play state of `old`: clip voices, instrument voices, ramps,
    /// delay lines and meters.
    ///
    /// The audio thread calls this on a graph swap. It does not allocate. An
    /// instrument of the same kind moves from `old` to
    /// this graph with its voices, and gets the new parameter values. The voices of
    /// another sample fade out: one drum pad does not stop the others. The
    /// instrument of this graph goes to `old`, which the UI thread frees.
    pub(crate) fn take_state_from(&mut self, old: &mut RenderGraph) {
        self.source = old.source;
        for track in &mut self.tracks {
            // A new or restored track plays what the others play.
            track.session.set_source(old.source);
            let Some(previous) = old.tracks.iter_mut().find(|t| t.id == track.id) else {
                continue;
            };
            for (id, player) in &mut track.players {
                if let Some((_, old_player)) = previous.players.iter().find(|(old, _)| old == id) {
                    player.take_state_from(old_player);
                }
            }
            let mut moved = false;
            // A rack compares the sample of each chain sampler or pad itself.
            if let (Some(node), Some(old_node)) = (&mut track.instrument, &mut previous.instrument)
                && node.kind == old_node.kind
                && let (Some(rack), Some(old_rack)) = (rack_of(node), rack_of(old_node))
            {
                rack.take_state_from(old_rack);
                moved = true;
            } else if let (Some(node), Some(old_node)) =
                (&mut track.instrument, &mut previous.instrument)
                && node.kind == old_node.kind
                && !matches!(node.kind, InstrumentKind::Drums | InstrumentKind::Rack)
                && node.samples == old_node.samples
                && node.zones == old_node.zones
                && node.instrument.instance_key() == old_node.instrument.instance_key()
                && node.instrument.latency() == old_node.instrument.latency()
            {
                std::mem::swap(&mut node.instrument, &mut old_node.instrument);
                // The running synth takes the voice route of the new one.
                if let (Some(running), Some(fresh)) = (
                    node.instrument.voice_route(),
                    old_node.instrument.voice_route(),
                ) {
                    running.take_from(fresh);
                }
                // A running patch takes the program of the new one.
                if let (Some(running), Some(fresh)) = (
                    patch_synth(node.instrument.as_mut()),
                    patch_synth(old_node.instrument.as_mut()),
                ) {
                    running.take_from(fresh);
                }
                node.instrument.set_params(&node.params);
                moved = true;
            } else if let (Some(node), Some(old_node)) =
                (&mut track.instrument, &mut previous.instrument)
                && let (Some(sampler), Some(old_sampler)) = (sampler_of(node), sampler_of(old_node))
            {
                // Other samples: the notes that sound fade out without a click.
                moved = sampler.take_state_from(old_sampler);
            }
            let mut kept_notes = true;
            for (old_id, old_player) in &previous.midi_players {
                kept_notes &= match track.midi_players.iter_mut().find(|(id, _)| id == old_id) {
                    Some((_, player)) if player.same_place(old_player) => {
                        player.take_edited_state_from(old_player);
                        true
                    }
                    Some((_, player)) => player.take_state_from(old_player),
                    None => old_player.is_quiet(),
                };
            }
            let id = track.id;
            let edited = self
                .edited_slots
                .iter()
                .filter(|(track, _)| *track == id)
                .map(|(_, slot)| *slot);
            kept_notes &=
                track
                    .session
                    .take_state_from(&previous.session, self.scene_map.as_deref(), edited);
            kept_notes &= track.midi_fx.take_state_from(&previous.midi_fx);
            // The MIDI output and the tracks that get the notes need the ends too.
            track.lost_notes = previous.lost_notes;
            if !kept_notes {
                track.lost_notes |= previous.held_notes;
            }
            if kept_notes {
                // The running instrument, the MIDI output and the tracks that get the notes hold
                // the notes of the old graph.
                track.held_notes = previous.held_notes;
            } else if moved && let Some(node) = &mut track.instrument {
                // A clip that played notes is gone: end the notes, so none hangs.
                node.instrument.release_all();
            }
            track.live = previous.live;
            track.devices.take_state_from(&mut previous.devices);
            track.compensation.copy_state_from(&previous.compensation);
            // The notes of an MPE output keep their channels, so their ends go to the same channel.
            if let (Some(new), Some(old)) = (&mut track.mpe_out, previous.mpe_out) {
                *new = old;
            }
            track.direct.copy_state_from(&previous.direct);
            track.source_delay.copy_state_from(&previous.source_delay);
            track.send_delays.0.copy_state_from(&previous.send_delays.0);
            track.send_delays.1.copy_state_from(&previous.send_delays.1);
            track.crossfade_gain =
                continued(previous.crossfade_gain, track.crossfade_gain.target());
            track.strip.take_state_from(&previous.strip);
            for (send, ret) in track.sends.iter_mut().zip(&self.returns) {
                let old_index = old.returns.iter().position(|r| r.id == ret.id);
                if let Some(old_send) = old_index.and_then(|i| previous.sends.get(i)) {
                    send.level = continued(old_send.level, send.level.target());
                    send.auto = old_send.auto;
                }
            }
            track.continue_automation();
        }
        for ret in &mut self.returns {
            if let Some(previous) = old.returns.iter_mut().find(|r| r.id == ret.id) {
                ret.devices.take_state_from(&mut previous.devices);
                ret.compensation.copy_state_from(&previous.compensation);
                ret.strip.take_state_from(&previous.strip);
            }
        }
        self.master_devices.take_state_from(&mut old.master_devices);
        self.master.take_state_from(&old.master);
        // A plugin that moved to another place (into a rack, out of a rack,
        // to another chain) keeps its running instance.
        for chain in self.device_chains_mut() {
            for old_chain in old.device_chains_mut() {
                chain.take_plugins_from(old_chain);
            }
        }
        self.record_midi = old.record_midi;
        self.overdub = old.overdub;
        self.keys = old.keys;
        // Tell the devices the tempo at the next frame.
        self.tempo = 0.0;
        // Read the automation at the next frame.
        self.automation_countdown = 0;
        self.update_solo();
    }

    /// Give the device chains of the tracks, the returns and the master.
    fn device_chains_mut(&mut self) -> impl Iterator<Item = &mut DeviceChain> {
        self.tracks
            .iter_mut()
            .map(|track| &mut track.devices)
            .chain(self.returns.iter_mut().map(|ret| &mut ret.devices))
            .chain(std::iter::once(&mut self.master_devices))
    }
}
