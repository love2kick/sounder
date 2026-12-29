//! The held keys for the steps `k1` to `k8` of the pitch table.

/// The keys of the chord that the player holds, or held last.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct HeldKeys {
    /// The keys that are down: bit n is key n.
    down: u128,
    /// The keys for the table. They stay when the last key comes up, so the end of the note still
    /// has its key.
    chord: u128,
}

impl HeldKeys {
    /// Add a key.
    pub(super) fn press(&mut self, key: u8) {
        self.down |= 1 << (key & 127);
        self.chord = self.down;
    }

    /// Take a key away.
    pub(super) fn lift(&mut self, key: u8) {
        self.down &= !(1 << (key & 127));
        if self.down != 0 {
            self.chord = self.down;
        }
    }

    /// Give the key with this place from the lowest one. After the highest key, the count starts
    /// again. `None` before the first key.
    pub(super) fn key(&self, place: usize) -> Option<u8> {
        let count = self.chord.count_ones() as usize;
        let place = place.checked_rem(count)?;
        let mut keys = self.chord;
        for _ in 0..place {
            // Without its lowest bit.
            keys &= keys - 1;
        }
        Some(keys.trailing_zeros() as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_places_count_from_the_lowest_key_and_start_again() {
        let mut held = HeldKeys::default();
        assert_eq!(held.key(0), None);
        for key in [67, 60, 127, 0] {
            held.press(key);
        }
        let keys: Vec<_> = (0..6).filter_map(|place| held.key(place)).collect();
        assert_eq!(keys, [0, 60, 67, 127, 0, 60]);
        held.lift(0);
        held.lift(127);
        assert_eq!([held.key(0), held.key(1)], [Some(60), Some(67)]);
    }

    #[test]
    fn the_last_key_stays_for_the_end_of_the_note() {
        let mut held = HeldKeys::default();
        held.press(60);
        held.press(64);
        held.lift(60);
        held.lift(64);
        assert_eq!(held.key(1), Some(64));
        held.press(72);
        assert_eq!([held.key(0), held.key(1)], [Some(72), Some(72)]);
    }
}
