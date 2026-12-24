//! The computer keyboard as a MIDI keyboard.
//!
//! - Row `A S D F G H J K L`: the white keys from C. Row `W E T Y U O P`: the black keys.
//! - With "Keys in scale", the row `A` to `L` plays the notes of the project scale from
//!   its root, and the row `Q` to `P` the same notes one octave higher.
//! - `Z` and `X`: one octave down and up.
//! - `C` and `V`: velocity down and up.
//!
//! The notes go to the keys track and the armed tracks (see `controller::keys`).

use std::collections::{BTreeSet, HashMap};

use eframe::egui::{Event, Key};
use sounder_model::ProjectScale;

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

/// The keys of the scale from its root.
const SCALE_ROW: [Key; 9] = [
    Key::A,
    Key::S,
    Key::D,
    Key::F,
    Key::G,
    Key::H,
    Key::J,
    Key::K,
    Key::L,
];

/// The keys of the scale one octave higher.
const UPPER_SCALE_ROW: [Key; 10] = [
    Key::Q,
    Key::W,
    Key::E,
    Key::R,
    Key::T,
    Key::Y,
    Key::U,
    Key::I,
    Key::O,
    Key::P,
];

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
    /// The scale that the keys play, or `None` for the keys of a piano.
    pub scale: Option<ProjectScale>,
    octave: i32,
    velocity_step: usize,
    /// The keys that are down and their notes.
    held: HashMap<Key, u8>,
}

impl Default for ComputerKeyboard {
    fn default() -> Self {
        Self {
            enabled: true,
            scale: None,
            octave: DEFAULT_OCTAVE,
            velocity_step: DEFAULT_VELOCITY_STEP,
            held: HashMap::new(),
        }
    }
}

/// Give the semitone of a key of a piano from the C of the octave.
fn piano_semitone(key: Key) -> Option<i32> {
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

    /// Give the note number of a key that plays a note. It can be over the MIDI range.
    fn pitch(&self, key: Key) -> Option<i32> {
        let Some(scale) = self.scale else {
            return Some((self.octave + 1) * 12 + piano_semitone(key)?);
        };
        let place = |row: &[Key]| row.iter().position(|k| *k == key);
        let (degree, octave) = match place(&SCALE_ROW) {
            Some(degree) => (degree, self.octave),
            None => (place(&UPPER_SCALE_ROW)?, self.octave + 1),
        };
        Some(scale.degree_pitch(octave, degree as i32))
    }

    /// Tell if a press of `key` plays a note.
    pub fn plays(&self, key: Key) -> bool {
        self.enabled && self.pitch(key).is_some()
    }

    /// The note number of the `A` key: C, or the root of the scale.
    pub fn lowest_note(&self) -> u8 {
        self.pitch(Key::A).unwrap_or_default().clamp(0, 127) as u8
    }

    /// The number of octaves from the C of the octave that hold the notes of all keys.
    pub fn octaves(&self) -> i32 {
        let top = self.pitch(Key::P).unwrap_or_default() - (self.octave + 1) * 12;
        top / 12 + 1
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
    /// Key repeats are ignored. A held key ends its own note on release, also
    /// after a change of the octave or of the scale. Two keys can have the same
    /// note: the second one starts it again, and the last release ends it.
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
                if let Some(pitch) = self.held.remove(key)
                    && !self.is_held(pitch)
                {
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
                    let Some(pitch) = self.pitch(*key) else {
                        continue;
                    };
                    if let Ok(pitch) = u8::try_from(pitch)
                        && pitch < 128
                        && !self.held.contains_key(key)
                    {
                        if self.is_held(pitch) {
                            notes.push(KeyNote::Off(pitch));
                        }
                        self.held.insert(*key, pitch);
                        notes.push(KeyNote::On(pitch, self.velocity()));
                    }
                }
            }
        }
        notes
    }

    /// Tell if a held key plays `pitch`.
    fn is_held(&self, pitch: u8) -> bool {
        self.held.values().any(|held| *held == pitch)
    }

    /// End all held notes, for example when the window loses the focus.
    pub fn release_all(&mut self) -> Vec<KeyNote> {
        let pitches: BTreeSet<u8> = self.held.drain().map(|(_, pitch)| pitch).collect();
        pitches.into_iter().map(KeyNote::Off).collect()
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::Modifiers;
    use sounder_core::midi::Scale;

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

    /// Press and release `keys` one after the other and give the pitches.
    fn play(keyboard: &mut ComputerKeyboard, keys: &[Key]) -> Vec<u8> {
        let events: Vec<Event> = keys
            .iter()
            .flat_map(|k| [key(*k, true), key(*k, false)])
            .collect();
        let notes = keyboard.handle(&events).into_iter();
        notes
            .filter_map(|note| match note {
                KeyNote::On(pitch, _) => Some(pitch),
                KeyNote::Off(_) => None,
            })
            .collect()
    }

    fn in_scale(root: u8, scale: Scale) -> ComputerKeyboard {
        ComputerKeyboard {
            scale: Some(ProjectScale { root, scale }),
            ..ComputerKeyboard::default()
        }
    }

    /// B-4: A to L play A minor from A, and Q to P the same one octave higher.
    #[test]
    fn the_keys_play_the_notes_of_the_scale() {
        let mut keyboard = in_scale(9, Scale::Minor);
        let row = play(&mut keyboard, &SCALE_ROW);
        let names: Vec<&str> = row
            .iter()
            .map(|p| sounder_core::midi::NOTE_NAMES[usize::from(p % 12)])
            .collect();
        assert_eq!(names, ["A", "B", "C", "D", "E", "F", "G", "A", "B"]);
        assert_eq!(row[0], 57);
        assert_eq!(keyboard.lowest_note(), 57);
        let upper = play(&mut keyboard, &UPPER_SCALE_ROW);
        let higher: Vec<u8> = row.iter().map(|p| p + 12).collect();
        assert_eq!((&upper[..9], upper[9]), (&higher[..], 84));

        // A scale of five notes has the same rule.
        let mut keyboard = in_scale(0, Scale::MajorPentatonic);
        let row = play(&mut keyboard, &SCALE_ROW);
        assert_eq!(row, [48, 50, 52, 55, 57, 60, 62, 64, 67]);
        assert_eq!(play(&mut keyboard, &[Key::Q, Key::X, Key::A]), [60, 60]);
    }

    /// The strip of the device panel has room for all keys in each scale.
    #[test]
    fn the_octaves_hold_all_keys() {
        assert_eq!(ComputerKeyboard::default().octaves(), 2);
        for scale in Scale::ALL {
            for root in 0..12 {
                let mut keyboard = in_scale(root, scale);
                let end = 48 + keyboard.octaves() * 12;
                let keys = [SCALE_ROW.as_slice(), &UPPER_SCALE_ROW].concat();
                let top = play(&mut keyboard, &keys).into_iter().max().unwrap();
                assert!(
                    (end - 12..end).contains(&i32::from(top)),
                    "{scale:?} {root}"
                );
            }
        }
    }

    /// Only the notes of the MIDI range play.
    #[test]
    fn the_highest_octave_plays_no_wrong_note() {
        let mut keyboard = in_scale(11, Scale::Major);
        play(&mut keyboard, &[Key::X; 10]);
        assert_eq!(
            play(&mut keyboard, &[Key::A, Key::L, Key::Q, Key::P]),
            [119]
        );
        assert!(keyboard.held_notes().is_empty());
    }

    /// B-4: a key that is down ends its own note after each change.
    #[test]
    fn a_held_key_ends_its_own_note_after_a_change() {
        let minor = ProjectScale {
            root: 9,
            scale: Scale::Minor,
        };
        for (before, after) in [(None, Some(minor)), (Some(minor), None)] {
            let mut keyboard = ComputerKeyboard {
                scale: before,
                ..ComputerKeyboard::default()
            };
            let on = keyboard.handle(&[key(Key::S, true)]);
            let [KeyNote::On(pitch, _)] = on[..] else {
                panic!("{on:?}");
            };
            keyboard.scale = after;
            keyboard.handle(&[key(Key::X, true)]);
            let off = keyboard.handle(&[key(Key::S, false)]);
            assert_eq!(off, [KeyNote::Off(pitch)]);
        }
    }

    /// K and Q have the same note in a scale of seven notes.
    #[test]
    fn two_keys_with_one_note_end_it_one_time() {
        let mut keyboard = in_scale(0, Scale::Major);
        let notes = keyboard.handle(&[key(Key::K, true), key(Key::Q, true)]);
        let on = KeyNote::On(60, 100);
        assert_eq!(notes, [on, KeyNote::Off(60), on]);
        assert_eq!(keyboard.handle(&[key(Key::K, false)]), []);
        assert_eq!(keyboard.handle(&[key(Key::Q, false)]), [KeyNote::Off(60)]);
        keyboard.handle(&[key(Key::K, true), key(Key::Q, true)]);
        assert_eq!(keyboard.release_all(), [KeyNote::Off(60)]);
    }

    /// R is a note only in a scale: the Session records with it else.
    #[test]
    fn the_keyboard_tells_which_keys_are_notes() {
        let mut keyboard = ComputerKeyboard::default();
        assert!(keyboard.plays(Key::W) && !keyboard.plays(Key::R));
        keyboard.scale = in_scale(0, Scale::Major).scale;
        assert!(keyboard.plays(Key::W) && keyboard.plays(Key::R));
        keyboard.enabled = false;
        assert!(!keyboard.plays(Key::R));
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
