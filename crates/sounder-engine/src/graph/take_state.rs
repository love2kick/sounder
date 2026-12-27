//! The new graph takes the state of the old graph, so a change has no click.

use sounder_model::InstrumentKind;

use super::instrument::{rack_of, sampler_of};
use super::{RenderGraph, ReturnNode, TrackNode};
use crate::chain_patch::patch_synth;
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
            let id = track.id;
            let edited = self.edited_slots.iter();
            let edited = edited
                .filter(|(track, _)| *track == id)
                .map(|(_, slot)| *slot);
            track.take_state_from(previous, self.scene_map.as_deref(), edited);
            track.take_sends_from(previous, &self.returns, &old.returns);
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
        for chain in self.chains_mut() {
            for old_chain in old.chains_mut() {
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
}

impl TrackNode {
    /// Take the state of the same track in the old graph. `scene_map` is the scene map of the
    /// new graph, `edited` are its slots with an edited clip.
    fn take_state_from(
        &mut self,
        previous: &mut TrackNode,
        scene_map: Option<&[Option<usize>]>,
        edited: impl Iterator<Item = usize> + Clone,
    ) {
        for (id, player) in &mut self.players {
            if let Some((_, old_player)) = previous.players.iter().find(|(old, _)| old == id) {
                player.take_state_from(old_player);
            }
        }
        let moved = self.take_instrument_from(previous);
        let kept_notes = self.take_notes_from(previous, scene_map, edited);
        // The MIDI output and the tracks that get the notes need the ends too.
        self.lost_notes = previous.lost_notes;
        if !kept_notes {
            self.lost_notes |= previous.held_notes;
        }
        if kept_notes {
            // The running instrument, the MIDI output and the tracks that get the notes hold
            // the notes of the old graph.
            self.held_notes = previous.held_notes;
        } else if moved && let Some(node) = &mut self.instrument {
            // A clip that played notes is gone: end the notes, so none hangs.
            node.instrument.release_all();
        }
        self.midi_in.live = previous.midi_in.live;
        self.devices.take_state_from(&mut previous.devices);
        self.delays
            .compensation
            .copy_state_from(&previous.delays.compensation);
        // The notes of an MPE output keep their channels, so their ends go to the same channel.
        if let (Some(new), Some(old)) = (&mut self.midi_out.mpe, previous.midi_out.mpe) {
            *new = old;
        }
        self.delays.direct.copy_state_from(&previous.delays.direct);
        self.delays.source.copy_state_from(&previous.delays.source);
        self.delays
            .sends
            .0
            .copy_state_from(&previous.delays.sends.0);
        self.delays
            .sends
            .1
            .copy_state_from(&previous.delays.sends.1);
        self.crossfade_gain = continued(previous.crossfade_gain, self.crossfade_gain.target());
        self.strip.take_state_from(&previous.strip);
    }

    /// Take the running instrument of the old track if it is the same one, or its voices. Tell
    /// if the instrument of this track has notes of the old one.
    fn take_instrument_from(&mut self, previous: &mut TrackNode) -> bool {
        let mut moved = false;
        // A rack compares the sample of each chain sampler or pad itself.
        if let (Some(node), Some(old_node)) = (&mut self.instrument, &mut previous.instrument)
            && node.kind == old_node.kind
            && let (Some(rack), Some(old_rack)) = (rack_of(node), rack_of(old_node))
        {
            rack.take_state_from(old_rack);
            moved = true;
        } else if let (Some(node), Some(old_node)) =
            (&mut self.instrument, &mut previous.instrument)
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
            (&mut self.instrument, &mut previous.instrument)
            && let (Some(sampler), Some(old_sampler)) = (sampler_of(node), sampler_of(old_node))
        {
            // Other samples: the notes that sound fade out without a click.
            moved = sampler.take_state_from(old_sampler);
        }
        moved
    }

    /// Take the notes that the MIDI clips, the session and the MIDI effects play. Tell if all
    /// notes of the old track go on.
    fn take_notes_from(
        &mut self,
        previous: &TrackNode,
        scene_map: Option<&[Option<usize>]>,
        edited: impl Iterator<Item = usize> + Clone,
    ) -> bool {
        let mut kept_notes = true;
        for (old_id, old_player) in &previous.midi_players {
            kept_notes &= match self.midi_players.iter_mut().find(|(id, _)| id == old_id) {
                Some((_, player)) if player.same_place(old_player) => {
                    player.take_edited_state_from(old_player);
                    true
                }
                Some((_, player)) => player.take_state_from(old_player),
                None => old_player.is_quiet(),
            };
        }
        kept_notes &= self
            .session
            .take_state_from(&previous.session, scene_map, edited);
        kept_notes &= self.midi_fx.take_state_from(&previous.midi_fx);
        kept_notes
    }

    /// Continue the send levels. `returns` are the return tracks of the new graph, `old_returns`
    /// those of the old graph.
    fn take_sends_from(
        &mut self,
        previous: &TrackNode,
        returns: &[ReturnNode],
        old_returns: &[ReturnNode],
    ) {
        for (send, ret) in self.sends.iter_mut().zip(returns) {
            let old_index = old_returns.iter().position(|r| r.id == ret.id);
            if let Some(old_send) = old_index.and_then(|i| previous.sends.get(i)) {
                send.level = continued(old_send.level, send.level.target());
                send.auto = old_send.auto;
            }
        }
    }
}
