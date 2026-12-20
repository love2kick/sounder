//! The probes: the module outputs that the panel displays show.
//!
//! The engine of a patch writes the output of each display module into a
//! slot of [`Probes`] after each block: the last value, and the points of
//! the wave (one point for each [`AUDIO_EVERY`] frames of an audio signal,
//! [`CONTROL_EVERY`] frames of a control signal). The window reads the
//! slots. All fields are atomic values: the audio thread does not lock or
//! allocate, and the window can read at any time (a scope can show a block
//! that is half new).
//!
//! [`probes`] gives the probes of a device by its [`ProbeKey`]. The window
//! and the render graph build (both on the UI thread) take them from there,
//! so a new engine after a change writes into the same probes.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// The number of probe slots: the most displays of one panel.
pub const MAX_PROBES: usize = 8;

/// The number of points of the wave of a slot.
pub const POINTS: usize = 256;

/// The frames for one point of an audio signal: the scope shows 21 ms at 48 kHz.
pub const AUDIO_EVERY: usize = 4;

/// The frames for one point of a control signal: the scope shows 1.4 s at 48 kHz.
pub const CONTROL_EVERY: usize = 256;

/// The device of a patch: the instrument of a track or an effect device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProbeKey {
    /// The Sounder Patch instrument of a track (the track ID).
    Track(u32),
    /// A Sounder Patch effect device (the device ID).
    Device(u32),
}

/// The values of one display.
struct Slot {
    /// The last value (bits of an `f32`). `NaN` before the first block.
    value: AtomicU32,
    /// The place of the next point in [`Self::points`].
    write: AtomicUsize,
    /// The points of the wave (bits of `f32` values), a ring.
    points: [AtomicU32; POINTS],
}

impl Default for Slot {
    fn default() -> Self {
        Self {
            value: AtomicU32::new(f32::NAN.to_bits()),
            write: AtomicUsize::new(0),
            points: std::array::from_fn(|_| AtomicU32::new(0)),
        }
    }
}

/// The values of the displays of one device.
pub struct Probes {
    slots: [Slot; MAX_PROBES],
}

impl Default for Probes {
    fn default() -> Self {
        Self {
            slots: std::array::from_fn(|_| Slot::default()),
        }
    }
}

impl std::fmt::Debug for Probes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Probes").finish_non_exhaustive()
    }
}

impl Probes {
    /// Give the last value of slot `slot`, or `None` before the first block.
    pub fn value(&self, slot: usize) -> Option<f32> {
        let bits = self.slots.get(slot)?.value.load(Ordering::Relaxed);
        Some(f32::from_bits(bits)).filter(|v| !v.is_nan())
    }

    /// Give the points of the wave of slot `slot`, the oldest first.
    pub fn points(&self, slot: usize) -> Vec<f32> {
        let Some(slot) = self.slots.get(slot) else {
            return Vec::new();
        };
        let start = slot.write.load(Ordering::Relaxed);
        (0..POINTS)
            .map(|i| f32::from_bits(slot.points[(start + i) % POINTS].load(Ordering::Relaxed)))
            .collect()
    }

    /// Write `signal` into slot `slot`: the last value, and each `every`-th
    /// sample as a point. `phase` counts the frames to the next point.
    /// Does not allocate or lock.
    pub(crate) fn write(&self, slot: usize, signal: &[f32], every: usize, phase: &mut usize) {
        let Some(slot) = self.slots.get(slot) else {
            return;
        };
        if let Some(last) = signal.last() {
            slot.value.store(last.to_bits(), Ordering::Relaxed);
        }
        let every = every.max(1);
        let mut write = slot.write.load(Ordering::Relaxed);
        for x in signal {
            if *phase == 0 {
                slot.points[write % POINTS].store(x.to_bits(), Ordering::Relaxed);
                write = (write + 1) % POINTS;
            }
            *phase = (*phase + 1) % every;
        }
        slot.write.store(write, Ordering::Relaxed);
    }
}

/// Give the probes of the device `key`. Call this on the UI thread.
pub fn probes(key: ProbeKey) -> Arc<Probes> {
    static ALL: OnceLock<Mutex<HashMap<ProbeKey, Arc<Probes>>>> = OnceLock::new();
    let mut all = ALL
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    Arc::clone(all.entry(key).or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slot_keeps_the_last_value_and_the_points() {
        let probes = Probes::default();
        assert_eq!(probes.value(0), None);
        let mut phase = 0;
        let signal: Vec<f32> = (0..10).map(|i| i as f32).collect();
        probes.write(0, &signal, 2, &mut phase);
        assert_eq!(probes.value(0), Some(9.0));
        let points = probes.points(0);
        assert_eq!(&points[POINTS - 5..], [0.0, 2.0, 4.0, 6.0, 8.0]);
        let key = ProbeKey::Device(u32::MAX);
        assert!(Arc::ptr_eq(&super::probes(key), &super::probes(key)));
    }
}
