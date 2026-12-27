//! The new lane takes the state of the old lane after a change of the graph.

use super::follow::Follow;
use super::pending::Pending;
use super::recording::{FinishedRecording, Recording};
use super::slot_player::{SlotPlayer, VoiceState};
use super::{Queued, SessionLane};

impl SessionLane {
    /// Continue the play state of `old` after a graph swap. Does not allocate.
    ///
    /// `scene_map` gives the new index of each old slot (see
    /// [`crate::RenderGraph::set_scene_map`]). Without it, the slots match by
    /// their clip data, so a new or removed scene does not stop a clip that
    /// plays. The slots in `edited` have a new version of their MIDI clip:
    /// they match the slot at the same index. Give `false` if `old` played
    /// MIDI notes that this lane cannot continue: then the caller must end
    /// the notes in the instrument.
    pub(crate) fn take_state_from(
        &mut self,
        old: &SessionLane,
        scene_map: Option<&[Option<usize>]>,
        edited: impl Iterator<Item = usize> + Clone,
    ) -> bool {
        self.source = old.source;
        self.taken = old.taken;
        self.awaits_clip = old.awaits_clip;
        self.transport_playing = old.transport_playing;
        self.since = old.since;
        self.changed_at = old.changed_at;
        self.position = old.position;
        self.read_ahead = old.read_ahead;
        self.generation = old.generation;
        self.finished_in = old.finished_in;
        self.looped_at = old.looped_at;
        self.samples_per_tick = old.samples_per_tick;
        self.random = old.random;
        self.in_order = old.in_order;
        self.dirty = true;

        let map = |index: Option<usize>| {
            index.and_then(|i| self.matching_slot(old, i, scene_map, edited.clone()))
        };
        let playing = map(old.playing);
        let follow = |f: Follow| map(Some(f.slot)).map(|slot| Follow { slot, ..f });
        let follow_at = old.follow_at.and_then(follow);
        let repeat = map(old.repeat);
        let pending = old.pending.and_then(|p| match p.action {
            Queued::Stop | Queued::EndRecord => Some(p),
            Queued::Record(i) => match scene_map {
                Some(map) => map.get(i).copied().flatten().map(|j| Pending {
                    action: Queued::Record(j),
                    ..p
                }),
                None => Some(p),
            },
            Queued::Launch(i) => map(Some(i)).map(|j| Pending {
                action: Queued::Launch(j),
                ..p
            }),
        });

        let mut kept_notes = true;
        for (index, old_slot) in old.slots.iter().enumerate() {
            let Some(old_node) = old_slot.as_ref().filter(|n| n.state != VoiceState::Idle) else {
                continue;
            };
            match self
                .matching_slot(old, index, scene_map, edited.clone())
                .and_then(|j| self.slots[j].as_mut())
            {
                Some(node) => {
                    kept_notes &= node.player.take_play_state_from(&old_node.player);
                    node.state = old_node.state;
                    node.gain = old_node.gain;
                    let elapsed = old.position - old.since;
                    node.follow_rounds(old_node, old.since, elapsed, old.samples_per_tick);
                }
                None => {
                    if let SlotPlayer::Midi(player) = &old_node.player {
                        kept_notes &= player.is_quiet();
                    }
                }
            }
        }
        self.playing = playing;
        self.repeat = repeat;
        self.follow_at = follow_at;
        self.pending = pending;
        self.recording = match scene_map {
            Some(map) => old.recording.and_then(|r| {
                let slot = map.get(r.slot).copied().flatten()?;
                Some(Recording { slot, ..r })
            }),
            None => old.recording,
        };
        self.finished = match scene_map {
            Some(map) => old.finished.and_then(|f| {
                let slot = map.get(f.slot).copied().flatten()?;
                Some(FinishedRecording { slot, ..f })
            }),
            None => old.finished,
        };
        kept_notes
    }

    /// Give the index of the slot in this lane with the same clip data as slot
    /// `index` of `old`. With a scene map, only the mapped slot can match.
    fn matching_slot(
        &self,
        old: &SessionLane,
        index: usize,
        scene_map: Option<&[Option<usize>]>,
        mut edited: impl Iterator<Item = usize>,
    ) -> Option<usize> {
        let player = &old.slots.get(index)?.as_ref()?.player;
        if edited.any(|slot| slot == index)
            && matches!(player, SlotPlayer::Midi(_))
            && matches!(
                self.slots
                    .get(index)
                    .and_then(Option::as_ref)
                    .map(|n| &n.player),
                Some(SlotPlayer::Midi(_))
            )
        {
            return Some(index);
        }
        if let Some(map) = scene_map {
            let new = map.get(index).copied().flatten()?;
            let node = self.slots.get(new)?.as_ref()?;
            return node.player.same_data(player).then_some(new);
        }
        // The same index first: two slots can use the same data.
        let same = |j: usize| {
            self.slots
                .get(j)
                .and_then(Option::as_ref)
                .is_some_and(|n| n.player.same_data(player))
        };
        if same(index) {
            return Some(index);
        }
        (0..self.slots.len()).find(|&j| same(j))
    }
}
