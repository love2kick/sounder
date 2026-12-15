//! Voice allocation: which voice plays which note, for poly, mono and legato play with unison.
//!
//! The allocator does not make sound. It gives [`VoiceAction`]s, and the
//! synth starts and releases its voices. The synth tells the allocator when a
//! voice is silent again ([`VoiceAllocator::voice_ended`]).

/// How the synth plays notes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceMode {
    /// Each note gets its own voices.
    Poly,
    /// One note at a time. Each new note starts the envelopes again.
    Mono,
    /// One note at a time. A note that comes while another note is held only
    /// changes the pitch: the envelopes continue.
    Legato,
}

impl VoiceMode {
    /// All modes, in the order of the parameter steps.
    pub const ALL: [Self; 3] = [Self::Poly, Self::Mono, Self::Legato];

    /// The names of the modes for a stepped parameter.
    pub const NAMES: [&str; 3] = ["Poly", "Mono", "Legato"];

    /// Give the mode for a parameter step. A step out of range gives poly.
    pub fn from_step(step: f32) -> Self {
        Self::ALL
            .get(step.max(0.0).round() as usize)
            .copied()
            .unwrap_or(Self::Poly)
    }
}

/// An instruction for the synth.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VoiceAction {
    /// Play `key` on `voice`.
    Start {
        /// The voice index.
        voice: usize,
        /// The MIDI note.
        key: u8,
        /// The velocity from 0 to 1.
        velocity: f32,
        /// `true`: start the envelopes again. `false`: keep them and glide to the new pitch.
        retrigger: bool,
        /// The index of the voice in its unison group, from 0.
        unison: usize,
    },
    /// Start the release of `voice`.
    Release {
        /// The voice index.
        voice: usize,
    },
}

/// The number of held keys that mono play remembers.
const STACK: usize = 32;

#[derive(Debug, Clone, Copy, Default)]
struct Slot {
    key: Option<u8>,
    held: bool,
    active: bool,
    age: u64,
}

/// The voice allocator of a synth with `N` voices.
#[derive(Debug, Clone)]
pub struct VoiceAllocator<const N: usize> {
    mode: VoiceMode,
    unison: usize,
    /// The number of voices that poly play uses, from the first voice (1 to `N`).
    limit: usize,
    slots: [Slot; N],
    /// The held keys in mono and legato play, the newest last.
    stack: [u8; STACK],
    stack_len: usize,
    /// The velocity of the note that plays in mono and legato play.
    mono_velocity: f32,
    clock: u64,
}

impl<const N: usize> VoiceAllocator<N> {
    /// Make an allocator. `unison` is the number of voices for each note (1 to `N`).
    pub fn new(mode: VoiceMode, unison: usize) -> Self {
        Self {
            mode,
            unison: unison.clamp(1, N),
            limit: N,
            slots: [Slot::default(); N],
            stack: [0; STACK],
            stack_len: 0,
            mono_velocity: 1.0,
            clock: 0,
        }
    }

    /// The play mode.
    pub fn mode(&self) -> VoiceMode {
        self.mode
    }

    /// The number of voices for each note.
    pub fn unison(&self) -> usize {
        self.unison
    }

    /// Change the mode and the unison count. If they change, all voices release.
    pub fn configure(&mut self, mode: VoiceMode, unison: usize, out: &mut impl FnMut(VoiceAction)) {
        let unison = unison.clamp(1, self.limit);
        if mode != self.mode || unison != self.unison {
            self.release_all(out);
            self.stack_len = 0;
            self.mode = mode;
            self.unison = unison;
        }
    }

    /// Use only the first `limit` voices (1 to `N`) for new notes.
    ///
    /// The unison count goes down to the limit if it is larger. Voices above
    /// the limit that hold a note release.
    pub fn set_voice_limit(&mut self, limit: usize, out: &mut impl FnMut(VoiceAction)) {
        let limit = limit.clamp(1, N);
        if limit == self.limit {
            return;
        }
        self.limit = limit;
        for (voice, slot) in self.slots.iter_mut().enumerate().skip(limit) {
            if slot.held {
                slot.held = false;
                out(VoiceAction::Release { voice });
            }
        }
        if self.unison > limit {
            self.configure(self.mode, limit, out);
        }
    }

    /// The number of voices that the allocator uses.
    pub fn voice_limit(&self) -> usize {
        self.limit
    }

    /// Tell if `voice` plays or releases a note.
    pub fn is_active(&self, voice: usize) -> bool {
        self.slots.get(voice).is_some_and(|s| s.active)
    }

    /// Start a note.
    pub fn note_on(&mut self, key: u8, velocity: f32, out: &mut impl FnMut(VoiceAction)) {
        self.clock += 1;
        match self.mode {
            VoiceMode::Poly => self.poly_on(key, velocity, out),
            VoiceMode::Mono | VoiceMode::Legato => {
                let playing = self.stack_len > 0;
                self.remove_from_stack(key);
                if self.stack_len == STACK {
                    self.stack.copy_within(1.., 0);
                    self.stack_len -= 1;
                }
                self.stack[self.stack_len] = key;
                self.stack_len += 1;
                self.mono_velocity = velocity;
                let retrigger = !playing || self.mode == VoiceMode::Mono;
                self.start_group(key, retrigger, out);
            }
        }
    }

    /// End a note.
    pub fn note_off(&mut self, key: u8, out: &mut impl FnMut(VoiceAction)) {
        match self.mode {
            VoiceMode::Poly => {
                for (voice, slot) in self.slots.iter_mut().enumerate() {
                    if slot.held && slot.key == Some(key) {
                        slot.held = false;
                        out(VoiceAction::Release { voice });
                    }
                }
            }
            VoiceMode::Mono | VoiceMode::Legato => {
                let was_playing = self.stack_len > 0 && self.stack[self.stack_len - 1] == key;
                self.remove_from_stack(key);
                if !was_playing {
                    return;
                }
                if self.stack_len > 0 {
                    // Go back to the newest key that is still held.
                    let previous = self.stack[self.stack_len - 1];
                    self.start_group(previous, self.mode == VoiceMode::Mono, out);
                } else {
                    self.release_group(out);
                }
            }
        }
    }

    /// Release all voices that hold a note.
    pub fn release_all(&mut self, out: &mut impl FnMut(VoiceAction)) {
        self.stack_len = 0;
        for (voice, slot) in self.slots.iter_mut().enumerate() {
            if slot.held {
                slot.held = false;
                out(VoiceAction::Release { voice });
            }
        }
    }

    /// Tell the allocator that `voice` is silent: it can play a new note.
    pub fn voice_ended(&mut self, voice: usize) {
        if let Some(slot) = self.slots.get_mut(voice) {
            *slot = Slot::default();
        }
    }

    /// Forget all notes, for example after a reset of the synth.
    pub fn clear(&mut self) {
        self.slots = [Slot::default(); N];
        self.stack_len = 0;
    }

    fn poly_on(&mut self, key: u8, velocity: f32, out: &mut impl FnMut(VoiceAction)) {
        // The same key again: use its voices.
        let mut count = 0;
        for voice in 0..N {
            if self.slots[voice].key == Some(key) && count < self.unison {
                self.start(voice, key, velocity, true, count, out);
                count += 1;
            }
        }
        while count < self.unison {
            let voice = self.choose();
            self.start(voice, key, velocity, true, count, out);
            count += 1;
        }
    }

    fn start_group(&mut self, key: u8, retrigger: bool, out: &mut impl FnMut(VoiceAction)) {
        for voice in 0..self.unison {
            let retrigger = retrigger || !self.slots[voice].held;
            self.start(voice, key, self.mono_velocity, retrigger, voice, out);
        }
    }

    fn release_group(&mut self, out: &mut impl FnMut(VoiceAction)) {
        for voice in 0..self.unison {
            if self.slots[voice].held {
                self.slots[voice].held = false;
                out(VoiceAction::Release { voice });
            }
        }
    }

    fn start(
        &mut self,
        voice: usize,
        key: u8,
        velocity: f32,
        retrigger: bool,
        unison: usize,
        out: &mut impl FnMut(VoiceAction),
    ) {
        self.slots[voice] = Slot {
            key: Some(key),
            held: true,
            active: true,
            age: self.clock,
        };
        out(VoiceAction::Start {
            voice,
            key,
            velocity,
            retrigger,
            unison,
        });
    }

    /// Give the voice for a new note: a silent voice, else the oldest released
    /// voice, else the oldest voice.
    fn choose(&self) -> usize {
        let oldest = |held: bool| {
            (0..self.limit)
                .filter(|&v| self.slots[v].held == held)
                .min_by_key(|&v| self.slots[v].age)
        };
        (0..self.limit)
            .find(|&v| !self.slots[v].active)
            .or_else(|| oldest(false))
            .or_else(|| oldest(true))
            .unwrap_or(0)
    }

    fn remove_from_stack(&mut self, key: u8) {
        if let Some(index) = self.stack[..self.stack_len].iter().position(|k| *k == key) {
            self.stack.copy_within(index + 1..self.stack_len, index);
            self.stack_len -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actions<const N: usize>(
        allocator: &mut VoiceAllocator<N>,
        f: impl FnOnce(&mut VoiceAllocator<N>, &mut dyn FnMut(VoiceAction)),
    ) -> Vec<VoiceAction> {
        let mut list = Vec::new();
        f(allocator, &mut |a| list.push(a));
        list
    }

    fn started(list: &[VoiceAction]) -> Vec<(usize, u8, bool)> {
        list.iter()
            .filter_map(|a| match a {
                VoiceAction::Start {
                    voice,
                    key,
                    retrigger,
                    ..
                } => Some((*voice, *key, *retrigger)),
                VoiceAction::Release { .. } => None,
            })
            .collect()
    }

    #[test]
    fn poly_uses_free_voices_then_steals_oldest() {
        let mut a = VoiceAllocator::<2>::new(VoiceMode::Poly, 1);
        let first = actions(&mut a, |a, out| a.note_on(60, 1.0, &mut |x| out(x)));
        let second = actions(&mut a, |a, out| a.note_on(62, 1.0, &mut |x| out(x)));
        assert_eq!(started(&first), vec![(0, 60, true)]);
        assert_eq!(started(&second), vec![(1, 62, true)]);
        // A released voice goes before a held voice.
        let off = actions(&mut a, |a, out| a.note_off(62, &mut |x| out(x)));
        assert_eq!(off, vec![VoiceAction::Release { voice: 1 }]);
        let third = actions(&mut a, |a, out| a.note_on(64, 1.0, &mut |x| out(x)));
        assert_eq!(started(&third), vec![(1, 64, true)]);
        // All voices held: the oldest (voice 0) is stolen.
        let fourth = actions(&mut a, |a, out| a.note_on(65, 1.0, &mut |x| out(x)));
        assert_eq!(started(&fourth), vec![(0, 65, true)]);
        a.voice_ended(0);
        assert!(!a.is_active(0));
    }

    #[test]
    fn unison_starts_a_group_of_voices() {
        let mut a = VoiceAllocator::<8>::new(VoiceMode::Poly, 3);
        let list = actions(&mut a, |a, out| a.note_on(60, 0.5, &mut |x| out(x)));
        assert_eq!(started(&list).len(), 3);
        let unison: Vec<usize> = list
            .iter()
            .filter_map(|a| match a {
                VoiceAction::Start { unison, .. } => Some(*unison),
                VoiceAction::Release { .. } => None,
            })
            .collect();
        assert_eq!(unison, vec![0, 1, 2]);
        let off = actions(&mut a, |a, out| a.note_off(60, &mut |x| out(x)));
        assert_eq!(off.len(), 3);
    }

    #[test]
    fn legato_keeps_envelopes_and_returns_to_held_key() {
        let mut a = VoiceAllocator::<4>::new(VoiceMode::Legato, 1);
        let first = actions(&mut a, |a, out| a.note_on(60, 1.0, &mut |x| out(x)));
        let second = actions(&mut a, |a, out| a.note_on(67, 1.0, &mut |x| out(x)));
        assert_eq!(started(&first), vec![(0, 60, true)]);
        assert_eq!(started(&second), vec![(0, 67, false)]);
        let back = actions(&mut a, |a, out| a.note_off(67, &mut |x| out(x)));
        assert_eq!(started(&back), vec![(0, 60, false)]);
        // A key that does not play: no change.
        let none = actions(&mut a, |a, out| a.note_off(72, &mut |x| out(x)));
        assert!(none.is_empty());
        let end = actions(&mut a, |a, out| a.note_off(60, &mut |x| out(x)));
        assert_eq!(end, vec![VoiceAction::Release { voice: 0 }]);
    }

    #[test]
    fn mono_retriggers_each_note() {
        let mut a = VoiceAllocator::<4>::new(VoiceMode::Mono, 2);
        actions(&mut a, |a, out| a.note_on(60, 1.0, &mut |x| out(x)));
        let second = actions(&mut a, |a, out| a.note_on(62, 1.0, &mut |x| out(x)));
        assert_eq!(started(&second), vec![(0, 62, true), (1, 62, true)]);
    }

    #[test]
    fn voice_limit_keeps_new_notes_on_the_first_voices() {
        let mut a = VoiceAllocator::<4>::new(VoiceMode::Poly, 1);
        for key in 60..63 {
            actions(&mut a, |a, out| a.note_on(key, 1.0, &mut |x| out(x)));
        }
        let list = actions(&mut a, |a, out| a.set_voice_limit(2, &mut |x| out(x)));
        assert_eq!(list, vec![VoiceAction::Release { voice: 2 }]);
        let next = actions(&mut a, |a, out| a.note_on(70, 1.0, &mut |x| out(x)));
        assert_eq!(started(&next), vec![(0, 70, true)]);
        assert_eq!(a.voice_limit(), 2);
    }

    #[test]
    fn configure_releases_voices() {
        let mut a = VoiceAllocator::<4>::new(VoiceMode::Poly, 1);
        actions(&mut a, |a, out| a.note_on(60, 1.0, &mut |x| out(x)));
        let list = actions(&mut a, |a, out| {
            a.configure(VoiceMode::Mono, 1, &mut |x| out(x));
        });
        assert_eq!(list, vec![VoiceAction::Release { voice: 0 }]);
        assert_eq!(a.mode(), VoiceMode::Mono);
        let same = actions(&mut a, |a, out| {
            a.configure(VoiceMode::Mono, 1, &mut |x| out(x));
        });
        assert!(same.is_empty());
    }
}
