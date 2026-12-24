//! The held keys with a note priority, and the arpeggiator.
//!
//! A mono synth plays the key that the priority chooses. The arpeggiator
//! plays the held keys one after the other, on the transport grid.

/// The number of held keys that the synth remembers.
const STACK: usize = 32;

/// Which held key plays when more than one key is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Priority {
    /// The newest key.
    Last,
    /// The lowest key.
    Low,
    /// The highest key.
    High,
}

impl Priority {
    /// All priorities, in the order of the parameter steps.
    pub const ALL: [Self; 3] = [Self::Last, Self::Low, Self::High];

    /// The names for a stepped parameter.
    pub const NAMES: [&str; 3] = ["Last", "Low", "High"];

    /// Give the priority for a parameter step. A step out of range gives last.
    pub fn from_step(step: f32) -> Self {
        Self::ALL
            .get(step.max(0.0).round() as usize)
            .copied()
            .unwrap_or(Self::Last)
    }
}

/// The held keys in the order of the key presses, with their velocities.
#[derive(Debug, Clone, Copy)]
pub struct HeldKeys {
    keys: [(u8, f32); STACK],
    len: usize,
}

impl Default for HeldKeys {
    fn default() -> Self {
        Self {
            keys: [(0, 0.0); STACK],
            len: 0,
        }
    }
}

impl HeldKeys {
    /// Add a key. A key that is already held moves to the end. When the list is full, the oldest key goes.
    pub fn press(&mut self, key: u8, velocity: f32) {
        self.release(key);
        if self.len == STACK {
            self.keys.copy_within(1.., 0);
            self.len -= 1;
        }
        self.keys[self.len] = (key, velocity);
        self.len += 1;
    }

    /// Remove a key.
    pub fn release(&mut self, key: u8) {
        if let Some(index) = self.keys[..self.len].iter().position(|(k, _)| *k == key) {
            self.keys.copy_within(index + 1..self.len, index);
            self.len -= 1;
        }
    }

    /// Remove all keys.
    pub fn clear(&mut self) {
        self.len = 0;
    }

    /// The number of held keys.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Tell if no key is held.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Give the key that plays for `priority`, with its velocity.
    pub fn chosen(&self, priority: Priority) -> Option<(u8, f32)> {
        let keys = self.keys[..self.len].iter().copied();
        match priority {
            Priority::Last => keys.last(),
            Priority::Low => keys.min_by_key(|(k, _)| *k),
            Priority::High => keys.max_by_key(|(k, _)| *k),
        }
    }

    /// Give the held keys in the order of the presses.
    pub fn in_order(&self) -> &[(u8, f32)] {
        &self.keys[..self.len]
    }
}

/// The order of the arpeggiator notes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArpMode {
    /// The arpeggiator is off: the keys play directly.
    Off,
    /// From the lowest to the highest key.
    Up,
    /// From the highest to the lowest key.
    Down,
    /// Up, then down. The ends do not repeat.
    UpDown,
    /// A random key at each step.
    Random,
    /// The keys in the order of the presses.
    Order,
}

impl ArpMode {
    /// All modes, in the order of the parameter steps.
    pub const ALL: [Self; 6] = [
        Self::Off,
        Self::Up,
        Self::Down,
        Self::UpDown,
        Self::Random,
        Self::Order,
    ];

    /// The names for a stepped parameter.
    pub const NAMES: [&str; 6] = ["Off", "Up", "Down", "Up and down", "Random", "Order"];

    /// Give the mode for a parameter step. A step out of range gives off.
    pub fn from_step(step: f32) -> Self {
        Self::ALL
            .get(step.max(0.0).round() as usize)
            .copied()
            .unwrap_or(Self::Off)
    }
}

/// The names of the arpeggiator rates for a stepped parameter.
pub const RATE_NAMES: [&str; 6] = ["1/4", "1/8", "1/8 T", "1/16", "1/16 T", "1/32"];

/// The step length in quarter notes for each step of [`RATE_NAMES`].
const RATE_BEATS: [f64; 6] = [1.0, 0.5, 1.0 / 3.0, 0.25, 1.0 / 6.0, 0.125];

/// Give the step length in quarter notes for a rate step.
pub fn rate_beats(step: f32) -> f64 {
    RATE_BEATS[(step.max(0.0).round() as usize).min(RATE_BEATS.len() - 1)]
}

/// The settings of the arpeggiator for one frame.
#[derive(Debug, Clone, Copy)]
pub struct ArpSettings {
    /// The order of the notes.
    pub mode: ArpMode,
    /// The step length in quarter notes.
    pub step_beats: f64,
    /// The number of octaves (1 to 4).
    pub octaves: usize,
    /// The swing from 0.5 (none) to 0.75: the start of each second step, as a part of two steps.
    pub swing: f64,
    /// The note length as a part of the step (0.1 to 1).
    pub gate: f64,
}

/// What the arpeggiator does in a frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ArpEvent {
    /// Start this key with this velocity.
    Play(u8, f32),
    /// End the note.
    Release,
}

/// The arpeggiator clock and position.
///
/// With a playing transport the steps follow the song position. With a
/// stopped transport the arpeggiator has its own clock at the transport
/// tempo, from the first key press.
#[derive(Debug, Clone, Copy, Default)]
pub struct Arpeggiator {
    /// The own clock in quarter notes, for a stopped transport.
    clock: f64,
    /// The step that played last, or `None` before the first step.
    step: Option<i64>,
    /// The position where the note of the step ends, in steps.
    gate_end: f64,
    /// The number of notes that played since the first key press.
    count: usize,
    sounding: bool,
    seed: u32,
}

impl Arpeggiator {
    /// Start again from the first note. Use it when the first key is pressed.
    pub fn restart(&mut self) {
        self.clock = 0.0;
        self.step = None;
        self.count = 0;
    }

    /// Tell if the arpeggiator has nothing to do: no key is held and no note
    /// sounds. Then [`Arpeggiator::next_event`] only restarts it.
    pub fn is_idle(&self, keys: &HeldKeys) -> bool {
        keys.is_empty() && !self.sounding
    }

    /// Move one frame and give the event of this frame, if there is one.
    ///
    /// `beats` is the song position in quarter notes if the transport plays.
    /// `beats_per_frame` is the clock speed for a stopped transport.
    pub fn next_event(
        &mut self,
        keys: &HeldKeys,
        settings: &ArpSettings,
        beats: Option<f64>,
        beats_per_frame: f64,
    ) -> Option<ArpEvent> {
        if keys.is_empty() {
            self.restart();
            return self.sounding.then(|| {
                self.sounding = false;
                ArpEvent::Release
            });
        }
        let position = beats.unwrap_or(self.clock) / settings.step_beats;
        self.clock += beats_per_frame;
        let (step, start, length) = step_at(position, settings.swing);
        if self.step != Some(step) {
            // The first step plays at once, also between two grid steps.
            let first = self.step.is_none();
            self.step = Some(step);
            self.gate_end = if first { position } else { start } + length * settings.gate;
            let (key, velocity) = self.note(keys, settings);
            self.count += 1;
            self.sounding = true;
            return Some(ArpEvent::Play(key, velocity));
        }
        if self.sounding && settings.gate < 1.0 && position >= self.gate_end {
            self.sounding = false;
            return Some(ArpEvent::Release);
        }
        None
    }

    /// Give the key of the next note.
    fn note(&mut self, keys: &HeldKeys, settings: &ArpSettings) -> (u8, f32) {
        let held = keys.in_order();
        let mut sorted = [(0_u8, 0.0_f32); STACK];
        sorted[..held.len()].copy_from_slice(held);
        let sorted = &mut sorted[..held.len()];
        if settings.mode != ArpMode::Order {
            sorted.sort_by_key(|(k, _)| *k);
        }
        let octaves = settings.octaves.clamp(1, 4);
        let length = sorted.len() * octaves;
        let index = match settings.mode {
            ArpMode::Off | ArpMode::Up | ArpMode::Order => self.count % length,
            ArpMode::Down => length - 1 - self.count % length,
            ArpMode::UpDown if length > 1 => {
                let cycle = 2 * length - 2;
                let i = self.count % cycle;
                if i < length { i } else { cycle - i }
            }
            ArpMode::UpDown => 0,
            ArpMode::Random => {
                self.seed = self
                    .seed
                    .wrapping_mul(1_664_525)
                    .wrapping_add(1_013_904_223);
                (self.seed >> 8) as usize % length
            }
        };
        let (key, velocity) = sorted[index % sorted.len()];
        let octave = (index / sorted.len()) as u8;
        (key.saturating_add(12 * octave).min(127), velocity)
    }
}

/// Give the step number at `position` (in steps), the start of that step and its length (in steps).
///
/// Swing moves the start of each odd step later: the even step gets the length
/// `2 * swing`, the odd step `2 - 2 * swing`.
fn step_at(position: f64, swing: f64) -> (i64, f64, f64) {
    let pair = (position / 2.0).floor();
    let within = position - 2.0 * pair;
    let split = 2.0 * swing.clamp(0.5, 0.75);
    if within < split {
        (2 * pair as i64, 2.0 * pair, split)
    } else {
        (2 * pair as i64 + 1, 2.0 * pair + split, 2.0 - split)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(list: &[u8]) -> HeldKeys {
        let mut keys = HeldKeys::default();
        for key in list {
            keys.press(*key, 1.0);
        }
        keys
    }

    #[test]
    fn priorities_choose_the_right_key() {
        let held = keys(&[60, 48, 67]);
        assert_eq!(held.chosen(Priority::Last).map(|k| k.0), Some(67));
        assert_eq!(held.chosen(Priority::Low).map(|k| k.0), Some(48));
        assert_eq!(held.chosen(Priority::High).map(|k| k.0), Some(67));
        let mut held = held;
        held.release(67);
        assert_eq!(held.chosen(Priority::Last).map(|k| k.0), Some(48));
        held.press(60, 0.5);
        assert_eq!(held.in_order(), &[(48, 1.0), (60, 0.5)]);
    }

    #[test]
    fn an_arpeggiator_is_idle_without_a_key_and_a_note() {
        let mut arp = Arpeggiator::default();
        let settings = ArpSettings {
            mode: ArpMode::Up,
            step_beats: 0.25,
            octaves: 1,
            swing: 0.0,
            gate: 0.5,
        };
        assert!(arp.is_idle(&keys(&[])));
        assert!(!arp.is_idle(&keys(&[60])));
        assert!(
            arp.next_event(&keys(&[60]), &settings, None, STEP)
                .is_some()
        );
        // The key is up, but the note needs its release.
        assert!(!arp.is_idle(&keys(&[])));
        assert!(arp.next_event(&keys(&[]), &settings, None, STEP).is_some());
        assert!(arp.is_idle(&keys(&[])));
    }

    /// One step is 64 frames: exact in binary floating point.
    const STEP: f64 = 1.0 / 64.0;

    /// Give the keys that the arpeggiator plays in `steps` steps of 64 frames.
    fn played(mode: ArpMode, octaves: usize, steps: usize) -> Vec<u8> {
        let held = keys(&[64, 60, 67]);
        let settings = ArpSettings {
            mode,
            step_beats: 1.0,
            octaves,
            swing: 0.5,
            gate: 0.5,
        };
        let mut arp = Arpeggiator::default();
        let mut out = Vec::new();
        for _ in 0..steps * 64 {
            if let Some(ArpEvent::Play(key, _)) = arp.next_event(&held, &settings, None, STEP) {
                out.push(key);
            }
        }
        out
    }

    #[test]
    fn modes_play_in_their_order() {
        assert_eq!(played(ArpMode::Up, 1, 4), [60, 64, 67, 60]);
        assert_eq!(played(ArpMode::Down, 1, 4), [67, 64, 60, 67]);
        assert_eq!(played(ArpMode::UpDown, 1, 6), [60, 64, 67, 64, 60, 64]);
        assert_eq!(played(ArpMode::Order, 1, 3), [64, 60, 67]);
        assert_eq!(played(ArpMode::Up, 2, 6), [60, 64, 67, 72, 76, 79]);
        let random = played(ArpMode::Random, 1, 20);
        assert!(random.iter().all(|k| [60, 64, 67].contains(k)));
    }

    #[test]
    fn swing_moves_the_odd_steps() {
        assert_eq!(step_at(0.4, 0.5), (0, 0.0, 1.0));
        assert_eq!(step_at(1.2, 0.5), (1, 1.0, 1.0));
        assert_eq!(step_at(1.2, 0.75), (0, 0.0, 1.5));
        assert_eq!(step_at(3.6, 0.75), (3, 3.5, 0.5));
    }

    #[test]
    fn gate_releases_and_empty_keys_stop() {
        let held = keys(&[60]);
        let settings = ArpSettings {
            mode: ArpMode::Up,
            step_beats: 1.0,
            octaves: 1,
            swing: 0.5,
            gate: 0.25,
        };
        let mut arp = Arpeggiator::default();
        let events: Vec<(usize, ArpEvent)> = (0..128)
            .filter_map(|frame| {
                arp.next_event(&held, &settings, None, STEP)
                    .map(|e| (frame, e))
            })
            .collect();
        assert_eq!(
            events,
            [
                (0, ArpEvent::Play(60, 1.0)),
                (16, ArpEvent::Release),
                (64, ArpEvent::Play(60, 1.0)),
                (80, ArpEvent::Release),
            ]
        );
        let none = HeldKeys::default();
        arp.next_event(&held, &settings, None, STEP);
        assert_eq!(
            arp.next_event(&none, &settings, None, STEP),
            Some(ArpEvent::Release)
        );
        assert_eq!(arp.next_event(&none, &settings, None, STEP), None);
    }
}
