//! The events that a MIDI effect gives later: the strum of a chord and the late notes of the
//! random effect. The place is fixed: nothing allocates.

use sounder_core::midi::MidiEvent;

use crate::midi::NoteTag;

/// The most events that wait at the same time.
const PLACES: usize = 128;

/// One event that waits.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Entry {
    /// The frames until the event.
    frames: u32,
    /// The input note that made the event.
    pub(super) key: u8,
    /// The voice of the chord, from 0 (the key itself).
    pub(super) voice: u8,
    /// The event.
    pub(super) event: MidiEvent,
    /// The tag of the event.
    pub(super) tag: NoteTag,
}

impl Entry {
    /// Make an entry for an event `frames` frames from now.
    pub(super) fn new(frames: u32, key: u8, voice: u8, (event, tag): (MidiEvent, NoteTag)) -> Self {
        Self {
            frames,
            key,
            voice,
            event,
            tag,
        }
    }
}

/// The events that wait, in the order in which they came.
#[derive(Debug, Clone, Copy)]
pub(super) struct Waiting {
    list: [Entry; PLACES],
    len: usize,
}

impl Default for Waiting {
    fn default() -> Self {
        Self {
            list: [Entry::default(); PLACES],
            len: 0,
        }
    }
}

impl Waiting {
    /// Tell if no event waits.
    pub(super) fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Add an event. Give `false` if there is no place: then the caller gives the event now.
    #[must_use]
    pub(super) fn push(&mut self, entry: Entry) -> bool {
        let has_place = self.len < PLACES;
        if has_place {
            self.list[self.len] = entry;
            self.len += 1;
        }
        has_place
    }

    /// Go one frame on, and give the events of this frame to `give`.
    pub(super) fn advance(&mut self, give: impl FnMut(Entry)) {
        for entry in &mut self.list[..self.len] {
            entry.frames = entry.frames.saturating_sub(1);
        }
        self.take(|entry| entry.frames == 0, give);
    }

    /// Take the events of the input note `key` out and give them to `give`.
    pub(super) fn take_key(&mut self, key: u8, give: impl FnMut(Entry)) {
        self.take(|entry| entry.key == key, give);
    }

    /// Take the events with a property out and give them to `give`. The others keep their order.
    fn take(&mut self, is_taken: impl Fn(&Entry) -> bool, mut give: impl FnMut(Entry)) {
        let mut kept = 0;
        for index in 0..self.len {
            let entry = self.list[index];
            if is_taken(&entry) {
                give(entry);
            } else {
                self.list[kept] = entry;
                kept += 1;
            }
        }
        self.len = kept;
    }

    /// Forget all events.
    pub(super) fn clear(&mut self) {
        self.len = 0;
    }
}

/// Give a time in seconds as frames. A time over 0 is at least one frame.
pub(super) fn frames(seconds: f32, rate: f64) -> u32 {
    if seconds <= 0.0 {
        0
    } else {
        (f64::from(seconds) * rate).round().max(1.0) as u32
    }
}
