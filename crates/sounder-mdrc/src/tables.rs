//! The tables of the two chip versions.

use std::sync::OnceLock;

use crate::combined::{CombinedWaves, Network};
use crate::dac::{self, Ladder};

/// The version of the chip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Version {
    /// The first version: uneven converters, thin combined waves, a filter that distorts.
    #[default]
    Mos6581,
    /// The later version: straight converters, loud combined waves, a clean filter.
    Mos8580,
}

impl Version {
    /// Both versions.
    pub const ALL: [Self; 2] = [Self::Mos6581, Self::Mos8580];
}

/// The tables of one version, the same for all chips.
pub(crate) struct Tables {
    /// The output of the wave converter for its 12 lines, -1 to 1.
    pub(crate) wave: Box<[f32; 4096]>,
    /// The output of the envelope converter for its 8 lines, 0 to 1.
    pub(crate) level: Box<[f32; 256]>,
    /// The output of the cutoff converter for its 11 lines, 0 to 1.
    pub(crate) cutoff: Box<[f32; 2048]>,
    /// The lines of the waves that play together.
    pub(crate) combined: CombinedWaves,
}

impl Tables {
    /// Give the tables of `version`.
    ///
    /// The first call for a version calculates them and allocates memory: do it before the audio
    /// thread needs them.
    pub(crate) fn of(version: Version) -> &'static Self {
        static TABLES: [OnceLock<Tables>; 2] = [const { OnceLock::new() }; 2];
        TABLES[version as usize].get_or_init(|| Self::new(version))
    }

    fn new(version: Version) -> Self {
        let (ladder, network) = match version {
            Version::Mos6581 => (Ladder::MOS_6581, Network::MOS_6581),
            Version::Mos8580 => (Ladder::EVEN, Network::MOS_8580),
        };
        let wave: Box<[f32; 4096]> = dac::table(&ladder.weights::<12>());
        Self {
            wave: Box::new(wave.map(|value| 2.0 * value - 1.0)),
            level: dac::table(&ladder.weights::<8>()),
            cutoff: dac::table(&ladder.weights::<11>()),
            combined: CombinedWaves::new(&network),
        }
    }
}
