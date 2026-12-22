//! The computer keyboard as a MIDI keyboard (as in Ableton Live).
//!
//! - Row `A S D F G H J K L`: the white keys from C. Row `W E T Y U O P`: the black keys.
//! - `Z` and `X`: one octave down and up.
//! - `C` and `V`: velocity down and up.
//!
//! The notes go to the keys track and the armed tracks (see `controller::keys`).

use std::collections::HashMap;

use eframe::egui::{Event, Key};

/// The lowest octave number (C-1 is MIDI note 0).
const MIN_OCTAVE: i32 = -1;

/// The highest octave number. Its top key is still a valid MIDI note.
const MAX_OCTAVE: i32 = 8;

/// The start octave: the `A` key plays C3 (MIDI note 48).
const DEFAULT_OCTAVE: i32 = 3;

/// The velocity steps of the `C` and `V` keys.
const VELOCITIES: [u8; 8] = [20, 40, 60, 80, 100, 110, 120, 127];

/// The start velocity step (100).
const DEFAULT_VELOCITY_STEP: usize = 4;

/// A note change from the computer keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyNote {
    /// A note starts (pitch, velocity).
    On(u8, u8),
    /// A note ends.
    Off(u8),
}

/// The state of the computer keyboard.
#[derive(Debug)]
pub struct ComputerKeyboard {
    /// Tells if the keys play notes.
    pub enabled: bool,
    octave: i32,
    velocity_step: usize,
    /// The keys that are down and their notes.
    held: HashMap<Key, u8>,
}

impl Default for ComputerKeyboard {
    fn default() -> Self {
        Self {
            enabled: true,
            octave: DEFAULT_OCTAVE,
            velocity_step: DEFAULT_VELOCITY_STEP,
            held: HashMap::new(),
        }
    }
}

/// Give the semitone of a piano key from the C of the octave.
fn semitone(key: Key) -> Option<i32> {
    Some(match key {
        Key::A => 0,
        Key::W => 1,
        Key::S => 2,
        Key::E => 3,
        Key::D => 4,
        Key::F => 5,
        Key::T => 6,
        Key::G => 7,
        Key::Y => 8,
        Key::H => 9,
        Key::U => 10,
        Key::J => 11,
        Key::K => 12,
        Key::O => 13,
        Key::L => 14,
        Key::P => 15,
        _ => return None,
    })
}

impl ComputerKeyboard {
    /// The current octave of the `A` key, for example 3 for C3.
    pub fn octave(&self) -> i32 {
        self.octave
    }

    /// The pitches of the held keys, in no order.
    pub fn held_notes(&self) -> Vec<u8> {
        self.held.values().copied().collect()
    }

    /// The current velocity.
    pub fn velocity(&self) -> u8 {
        VELOCITIES[self.velocity_step]
    }

    /// Give the note changes of the keyboard events of one frame.
    ///
    /// Key repeats are ignored. A held key ends its note on release, also
    /// after an octave change.
    pub fn handle(&mut self, events: &[Event]) -> Vec<KeyNote> {
        let mut notes = Vec::new();
        for event in events {
            let Event::Key {
                key,
                pressed,
                repeat,
                modifiers,
                ..
            } = event
            else {
                continue;
            };
            if *repeat || modifiers.ctrl || modifiers.alt || modifiers.command {
                continue;
            }
            if !*pressed {
                if let Some(pitch) = self.held.remove(key) {
                    notes.push(KeyNote::Off(pitch));
                }
                continue;
            }
            match key {
                Key::Z => self.octave = (self.octave - 1).max(MIN_OCTAVE),
                Key::X => self.octave = (self.octave + 1).min(MAX_OCTAVE),
                Key::C => self.velocity_step = self.velocity_step.saturating_sub(1),
                Key::V => self.velocity_step = (self.velocity_step + 1).min(VELOCITIES.len() - 1),
                _ => {
                    let Some(offset) = semitone(*key) else {
                        continue;
                    };
                    let pitch = (self.octave + 1) * 12 + offset;
                    if let Ok(pitch) = u8::try_from(pitch)
                        && pitch < 128
                        && !self.held.contains_key(key)
                    {
                        self.held.insert(*key, pitch);
                        notes.push(KeyNote::On(pitch, self.velocity()));
                    }
                }
            }
        }
        notes
    }

    /// End all held notes, for example when the window loses the focus.
    pub fn release_all(&mut self) -> Vec<KeyNote> {
        self.held
            .drain()
            .map(|(_, pitch)| KeyNote::Off(pitch))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::Modifiers;

    use super::*;

    fn key(key: Key, pressed: bool) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn keys_play_notes_from_c3() {
        let mut keyboard = ComputerKeyboard::default();
        let notes = keyboard.handle(&[key(Key::A, true), key(Key::W, true), key(Key::K, true)]);
        assert_eq!(
            notes,
            [
                KeyNote::On(48, 100),
                KeyNote::On(49, 100),
                KeyNote::On(60, 100)
            ]
        );
        assert_eq!(keyboard.handle(&[key(Key::A, false)]), [KeyNote::Off(48)]);
    }

    #[test]
    fn octave_change_keeps_note_off_of_held_key() {
        let mut keyboard = ComputerKeyboard::default();
        keyboard.handle(&[key(Key::A, true)]);
        keyboard.handle(&[key(Key::X, true)]);
        assert_eq!(keyboard.octave(), 4);
        assert_eq!(keyboard.handle(&[key(Key::A, false)]), [KeyNote::Off(48)]);
        assert_eq!(
            keyboard.handle(&[key(Key::A, true)]),
            [KeyNote::On(60, 100)]
        );
    }

    #[test]
    fn repeats_and_shortcuts_do_not_play() {
        let mut keyboard = ComputerKeyboard::default();
        let repeat = Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: true,
            modifiers: Modifiers::NONE,
        };
        let ctrl = Event::Key {
            key: Key::S,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::CTRL,
        };
        assert!(keyboard.handle(&[repeat, ctrl]).is_empty());
    }

    #[test]
    fn velocity_and_octave_have_limits() {
        let mut keyboard = ComputerKeyboard::default();
        for _ in 0..20 {
            keyboard.handle(&[key(Key::V, true), key(Key::Z, true)]);
        }
        assert_eq!(keyboard.velocity(), 127);
        assert_eq!(keyboard.octave(), -1);
        assert_eq!(keyboard.handle(&[key(Key::A, true)]), [KeyNote::On(0, 127)]);
    }

    #[test]
    fn release_all_ends_held_notes() {
        let mut keyboard = ComputerKeyboard::default();
        keyboard.handle(&[key(Key::A, true), key(Key::D, true)]);
        let mut notes = keyboard.release_all();
        notes.sort_by_key(|n| match n {
            KeyNote::On(p, _) | KeyNote::Off(p) => *p,
        });
        assert_eq!(notes, [KeyNote::Off(48), KeyNote::Off(52)]);
        assert!(keyboard.release_all().is_empty());
    }
}
