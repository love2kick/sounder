//! MDRC: a synth with the sound of a home computer chip of the 1980s.
//!
//! "The chip" is the sound chip MOS 6581 or its later version 8580. A "chip cycle" is one clock
//! of the chip, about 1 µs. This crate has the digital part of the chip and the way to the sample
//! rate of the project:
//!
//! - Three voices with whole numbers at each chip cycle: phase, waves, ring modulation, hard
//!   sync, noise and envelope ([`Chip`]).
//! - The digital-to-analog converters of both versions, and our own model of the combined waves.
//! - One rate converter for the sum of all chips ([`RateConverter`]).
//!
//! The filter and the output stage, the notes, the parameters and the plugin are not here yet.
//! The program does not use this crate yet.
//!
//! The numbers come from public descriptions: the data sheet of the 6581, US patent 4,677,890, an
//! interview with its designer, a register page, a service manual and forum posts with circuit
//! studies. The comment at each number names its origin. "Own value" is a number of our model.

mod bank;
mod chip;
mod clock;
mod combined;
mod dac;
mod envelope;
mod noise;
mod oscillator;
mod output;
mod rate_converter;
mod tables;
mod waves;

pub use bank::ChipBank;
pub use chip::{Chip, VOICES, VoiceRegisters};
pub use clock::{CYCLES_PER_SAMPLE, Clock};
pub use rate_converter::RateConverter;
pub use tables::Version;
pub use waves::Waves;
