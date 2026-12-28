//! The mutes and the solos of the pads.

use super::params::{NEW_PARAMS, PADS, VOLUME, split_pad_param};

/// Give the index of the mute parameter (0 or 1) of pad `pad`.
///
/// The mutes and the solos come after [`VOLUME`]: the indices of the other
/// parameters are the same as in older projects.
pub const fn mute_param(pad: usize) -> usize {
    VOLUME + 1 + 2 * pad
}

/// Give the index of the solo parameter (0 or 1) of pad `pad`.
pub const fn solo_param(pad: usize) -> usize {
    mute_param(pad) + 1
}

/// Tell if parameter `index` is the mute or the solo of a pad.
pub const fn is_pad_mute(index: usize) -> bool {
    index > VOLUME && index < NEW_PARAMS
}

/// Give the pad of parameter `index`, or `None` for [`VOLUME`].
pub const fn pad_of_param(index: usize) -> Option<usize> {
    if is_pad_mute(index) {
        return Some((index - VOLUME - 1) / 2);
    }
    match split_pad_param(index) {
        Some((pad, _)) => Some(pad),
        None => None,
    }
}

/// The mutes and the solos of all pads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PadMutes {
    /// The pads with a mute.
    pub muted: [bool; PADS],
    /// The pads with a solo.
    pub soloed: [bool; PADS],
}

impl PadMutes {
    /// Read the mutes and the solos from parameter values in index order. A
    /// value that is missing is off.
    pub fn of(values: &[f32]) -> Self {
        let on = |index: usize| values.get(index).is_some_and(|v| *v >= 0.5);
        Self {
            muted: std::array::from_fn(|pad| on(mute_param(pad))),
            soloed: std::array::from_fn(|pad| on(solo_param(pad))),
        }
    }

    /// Tell if a pad has a mute or a solo.
    pub fn any(&self) -> bool {
        self.muted.contains(&true) || self.soloed.contains(&true)
    }

    /// Tell for each pad if its notes are silent: the pad has a mute, or
    /// another pad has a solo and this pad has none.
    pub fn silent(&self) -> [bool; PADS] {
        let solo = self.soloed.contains(&true);
        std::array::from_fn(|pad| self.muted[pad] || (solo && !self.soloed[pad]))
    }
}
