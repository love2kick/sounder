//! The controllers of single notes: pressure, slide, bend and release velocity.

use sounder_core::midi::{ControlKind, MPE_BEND_RANGE};

/// The controller values of each note and the pressure of the channel.
pub(super) struct NoteValues {
    aftertouch: f32,
    pressure: [f32; 128],
    slide: [f32; 128],
    /// The MPE pitch bend of each note in semitones.
    bend: [f32; 128],
    /// The release velocity of each note, from 0 to 1.
    release_velocity: [f32; 128],
}

impl NoteValues {
    pub(super) fn new() -> Self {
        Self {
            aftertouch: 0.0,
            pressure: [0.0; 128],
            slide: [0.0; 128],
            bend: [0.0; 128],
            release_velocity: [0.5; 128],
        }
    }

    /// Give the pressure of the channel, from 0 to 1.
    #[inline]
    pub(super) fn aftertouch(&self) -> f32 {
        self.aftertouch
    }

    /// Give the pressure of `note`, from 0 to 1.
    #[inline]
    pub(super) fn pressure(&self, note: usize) -> f32 {
        self.pressure[note]
    }

    /// Give the slide of `note`, from 0 to 1.
    #[inline]
    pub(super) fn slide(&self, note: usize) -> f32 {
        self.slide[note]
    }

    /// Give the pitch bend of `note` in semitones.
    #[inline]
    pub(super) fn bend(&self, note: usize) -> f32 {
        self.bend[note]
    }

    /// Give the release velocity of `note`, from 0 to 1.
    #[inline]
    pub(super) fn release_velocity(&self, note: usize) -> f32 {
        self.release_velocity[note]
    }

    /// Keep the MIDI velocity of the end of a note.
    pub(super) fn set_release_velocity(&mut self, note: u8, velocity: u8) {
        self.release_velocity[usize::from(note & 127)] = f32::from(velocity.min(127)) / 127.0;
    }

    /// Keep the value of a controller, if it is one of a note or the channel pressure.
    pub(super) fn set(&mut self, kind: ControlKind, value: u16) {
        let place = |note: u8| usize::from(note & 127);
        let value = kind.normalized(value);
        match kind {
            ControlKind::ChannelPressure => self.aftertouch = value,
            ControlKind::PolyPressure(note) => self.pressure[place(note)] = value,
            ControlKind::NoteSlide(note) => self.slide[place(note)] = value,
            ControlKind::NoteBend(note) => {
                self.bend[place(note)] = (value * 2.0 - 1.0) * MPE_BEND_RANGE;
            }
            _ => {}
        }
    }
}
