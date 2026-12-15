//! The controller values that change a whole synth: pitch bend, mod wheel, pressure, sustain.

/// The MIDI controller number of the mod wheel.
pub const CC_MOD_WHEEL: u8 = 1;
/// The MIDI controller number of the sustain pedal.
pub const CC_SUSTAIN: u8 = 64;
/// The MIDI controller number "all notes off".
pub const CC_ALL_NOTES_OFF: u8 = 123;

/// The current controller values of a synth.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Expression {
    /// The pitch bend from -1 (down) to 1 (up). The synth sets the range in semitones.
    pub bend: f32,
    /// The mod wheel from 0 to 1.
    pub modulation: f32,
    /// The channel pressure (aftertouch) from 0 to 1.
    pub pressure: f32,
    /// Tells if the sustain pedal is down.
    pub sustain: bool,
}

/// What a MIDI message means for the synth.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MidiAction {
    /// Start a note with a velocity from 0 to 1.
    NoteOn(u8, f32),
    /// End a note.
    NoteOff(u8),
    /// A controller value in [`Expression`] changed.
    Expression,
    /// End all notes.
    AllNotesOff,
    /// The message does not change the synth.
    None,
}

impl Expression {
    /// Read a MIDI 1.0 message on any channel. Give its meaning.
    pub fn apply_midi(&mut self, data: [u8; 3]) -> MidiAction {
        let [status, first, second] = data;
        let unit = |value: u8| f32::from(value.min(127)) / 127.0;
        match status & 0xf0 {
            0x90 if second > 0 => MidiAction::NoteOn(first & 0x7f, unit(second)),
            0x80 | 0x90 => MidiAction::NoteOff(first & 0x7f),
            0xe0 => {
                let value = i32::from(second & 0x7f) << 7 | i32::from(first & 0x7f);
                self.bend = ((value - 8192) as f32 / 8192.0).clamp(-1.0, 1.0);
                MidiAction::Expression
            }
            0xd0 => {
                self.pressure = unit(first);
                MidiAction::Expression
            }
            0xb0 => match first {
                CC_MOD_WHEEL => {
                    self.modulation = unit(second);
                    MidiAction::Expression
                }
                CC_SUSTAIN => {
                    self.sustain = second >= 64;
                    MidiAction::Expression
                }
                CC_ALL_NOTES_OFF => MidiAction::AllNotesOff,
                _ => MidiAction::None,
            },
            _ => MidiAction::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pitch_bend_center_and_ends() {
        let mut e = Expression::default();
        assert_eq!(e.apply_midi([0xe0, 0, 64]), MidiAction::Expression);
        assert_eq!(e.bend, 0.0);
        e.apply_midi([0xe3, 127, 127]);
        assert!((e.bend - 1.0).abs() < 1e-3);
        e.apply_midi([0xe0, 0, 0]);
        assert_eq!(e.bend, -1.0);
    }

    #[test]
    fn notes_controllers_and_pedal() {
        let mut e = Expression::default();
        assert_eq!(e.apply_midi([0x90, 60, 127]), MidiAction::NoteOn(60, 1.0));
        assert_eq!(e.apply_midi([0x90, 60, 0]), MidiAction::NoteOff(60));
        assert_eq!(e.apply_midi([0x80, 61, 40]), MidiAction::NoteOff(61));
        e.apply_midi([0xb0, CC_MOD_WHEEL, 127]);
        e.apply_midi([0xb0, CC_SUSTAIN, 100]);
        e.apply_midi([0xd0, 127, 0]);
        assert_eq!(
            e,
            Expression {
                bend: 0.0,
                modulation: 1.0,
                pressure: 1.0,
                sustain: true
            }
        );
        assert_eq!(
            e.apply_midi([0xb0, CC_ALL_NOTES_OFF, 0]),
            MidiAction::AllNotesOff
        );
        assert_eq!(e.apply_midi([0xf8, 0, 0]), MidiAction::None);
    }
}
