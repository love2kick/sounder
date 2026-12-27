//! A clip slot in the audio thread: the audio or MIDI player and its fades.

use sounder_model::{ClipLaunch, ClipParams, ClipSource, LaunchMode};

use super::rounds::Rounds;
use crate::clip::{ClipPlayer, TransportFrame};
use crate::midi::NoteBuffer;
use crate::midi_player::MidiPlayer;

/// The play state of one slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum VoiceState {
    Idle,
    Playing,
    /// The clip fades out after a stop.
    Releasing,
}

/// The player of a slot clip.
#[expect(
    clippy::large_enum_variant,
    reason = "a track has few slots, and a box would add an allocation for each slot"
)]
pub(super) enum SlotPlayer {
    /// An audio clip with its settings from the model. A launch sets the start.
    ///
    /// `origin` is the original audio of the clip: a warped clip plays a
    /// render, and a new render is the same clip.
    Audio {
        player: ClipPlayer,
        base: ClipParams,
        origin: ClipSource,
    },
    /// A MIDI clip.
    Midi(MidiPlayer),
}

impl SlotPlayer {
    /// Tell if both players use the same clip data.
    pub(super) fn same_data(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Audio { origin: a, .. }, Self::Audio { origin: b, .. }) => a.same_data(b),
            (Self::Midi(a), Self::Midi(b)) => a.same_clip(b),
            _ => false,
        }
    }

    /// Start the clip at `tick` with a gain. A looped clip repeats until a stop.
    ///
    /// A MIDI clip ignores the gain: the lane scales the note velocities.
    pub(super) fn launch(&mut self, tick: f64, gain: f32) {
        match self {
            Self::Audio { player, base, .. } => player.set_params(ClipParams {
                start: tick,
                loop_length: if base.looped { f64::INFINITY } else { 0.0 },
                gain: base.gain * gain,
                ..*base
            }),
            Self::Midi(player) => player.launch(tick, f64::INFINITY),
        }
    }

    pub(super) fn release(&mut self) {
        match self {
            Self::Audio { player, .. } => player.release(),
            Self::Midi(player) => player.release(),
        }
    }

    /// Move the launch by `shift` ticks without a jump: the player continues
    /// in the transport generation `generation`.
    pub(super) fn shift_launch(&mut self, shift: f64, generation: u64) {
        match self {
            Self::Audio { player, .. } => player.shift_start(shift, generation),
            Self::Midi(player) => player.shift_start(shift, generation),
        }
    }

    /// Give the content length in ticks at `samples_per_tick`, and tell if the content repeats.
    pub(super) fn length(&self, samples_per_tick: f64) -> (f64, bool) {
        match self {
            Self::Audio { player, base, .. } => (
                base.content_frames() as f64 / player.content_samples_per_tick(samples_per_tick),
                base.looped,
            ),
            Self::Midi(player) => (player.clip().length(), player.clip().looped),
        }
    }

    /// Give the content position in ticks `elapsed` ticks after the launch.
    /// A looped MIDI clip repeats from its loop start.
    pub(super) fn phase(&self, elapsed: f64, samples_per_tick: f64) -> f64 {
        match self {
            Self::Midi(player) => player.clip().loop_position(elapsed).1,
            Self::Audio { .. } => {
                let (length, looped) = self.length(samples_per_tick);
                if looped && length > 0.0 {
                    elapsed % length
                } else {
                    elapsed
                }
            }
        }
    }

    /// Tell if the fade or the note ends after a release are complete.
    pub(super) fn is_silent(&self) -> bool {
        match self {
            Self::Audio { player, .. } => player.is_silent(),
            Self::Midi(player) => player.is_quiet(),
        }
    }

    /// Tell if a clip that is not looped played to its end.
    pub(super) fn has_ended(&self, transport: &TransportFrame) -> bool {
        match self {
            Self::Audio { player, .. } => player.has_ended(transport.samples_per_tick),
            Self::Midi(player) => player.has_ended(transport.position) && player.is_quiet(),
        }
    }

    /// Give the audio of the frame. A MIDI clip adds its note events to `notes`.
    pub(super) fn next_frame(
        &mut self,
        transport: &TransportFrame,
        notes: &mut NoteBuffer,
    ) -> (f32, f32) {
        match self {
            Self::Audio { player, .. } => player.next_frame(transport),
            Self::Midi(player) => {
                player.next_frame(transport, notes);
                (0.0, 0.0)
            }
        }
    }

    /// Continue the full play state of `old`, with its launch position. Give
    /// `false` if `old` plays MIDI notes that this player cannot continue.
    pub(super) fn take_play_state_from(&mut self, old: &Self) -> bool {
        match (self, old) {
            (Self::Audio { player, .. }, Self::Audio { player: old, .. }) => {
                if player.source().same_data(old.source()) {
                    player.take_play_state_from(old);
                } else {
                    // A new warp render of the same clip.
                    player.take_launch_from(old);
                }
                true
            }
            (Self::Midi(player), Self::Midi(old)) if player.same_clip(old) => {
                player.take_full_state_from(old)
            }
            (Self::Midi(player), Self::Midi(old)) => {
                // Only an edited slot matches with other data: continue the edited clip.
                player.take_edited_state_from(old);
                true
            }
            (_, Self::Midi(old)) => old.is_quiet(),
            _ => true,
        }
    }
}

/// One clip slot in the audio thread.
pub(super) struct SlotNode {
    pub(super) player: SlotPlayer,
    pub(super) mode: LaunchMode,
    pub(super) launch: ClipLaunch,
    pub(super) state: VoiceState,
    /// The gain of the last launch from the launch velocity.
    pub(super) gain: f32,
    /// Tells if the clip starts again at each pass of its line in the order
    /// mode: it is no loop that fits into the line.
    pub(super) restarts: bool,
    /// The repeats on the grid of the line.
    pub(super) rounds: Rounds,
}
