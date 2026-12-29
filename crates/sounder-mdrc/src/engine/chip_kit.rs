//! The Mod kit of MDRC: one set of modulators for each chip.
//!
//! The envelopes 1 to 3 of the kit are the envelopes of the three oscillators, and all LFOs are
//! kit LFOs. The registers of the chip take the modulated values with their 4, 11 or 12 bits.

use sounder_dsp::TransportInfo;
use sounder_modkit::{Kit, Source, SourceValues};
use sounder_synths::kit::KitVoices;
use sounder_synths::{Expression, db_to_gain};

use super::CHIPS;
use super::note::Start;
use super::player::Common;
use super::settings::Settings;
use crate::VOICES;
use crate::params::{FIRST_KIT_ENVELOPE, FIRST_KIT_LFO, PARAM_COUNT, PARAMS, index};

/// The number of keys.
const KEYS: usize = 128;

/// The first state of the random numbers.
const SEED: u32 = 0x3d_5eed;

/// What the kit reads from the note of a chip.
#[derive(Clone, Copy, Debug, Default)]
struct NoteSources {
    key: u8,
    velocity: f32,
    release_velocity: f32,
    random: f32,
    /// The kit ran for this chip, so its modulation can be other than 0.
    moved: bool,
}

/// What the kit reads from outside in one control block.
#[derive(Clone, Copy)]
pub(super) struct Inputs {
    /// The levels of the envelopes of the chip, 0 to 1.
    pub(super) envelopes: [f32; VOICES],
    pub(super) expression: Expression,
    pub(super) transport: TransportInfo,
    /// The length of the control block.
    pub(super) seconds: f32,
}

/// The Mod kit of all chips.
pub(super) struct ChipKit {
    kit: KitVoices<CHIPS, PARAM_COUNT>,
    notes: [NoteSources; CHIPS],
    /// The release velocity of each key.
    release_velocity: [f32; KEYS],
    seed: u32,
}

impl ChipKit {
    /// Make the kit without routes.
    pub(super) fn new() -> Self {
        Self {
            kit: KitVoices::new(FIRST_KIT_LFO, FIRST_KIT_ENVELOPE),
            notes: [NoteSources::default(); CHIPS],
            release_velocity: [0.5; KEYS],
            seed: SEED,
        }
    }

    /// Exchange the routes and the modulators. Give `true` if a route played before or plays now.
    pub(super) fn swap(&mut self, kit: &mut Kit) -> bool {
        let was_on = self.kit.is_on();
        self.kit.swap(kit);
        was_on || self.kit.is_on()
    }

    /// Forget the notes. The routes stay.
    pub(super) fn reset(&mut self) {
        for chip in 0..CHIPS {
            self.kit.rest(chip);
        }
        self.notes = [NoteSources::default(); CHIPS];
        self.seed = SEED;
    }

    /// Keep the release velocity of a key.
    pub(super) fn set_release_velocity(&mut self, key: u8, velocity: f32) {
        self.release_velocity[usize::from(key & 127)] = velocity;
    }

    /// Start the modulators of a chip with a note. The first modulation acts at once.
    pub(super) fn start(&mut self, chip: usize, start: &Start, inputs: &Inputs) {
        self.seed = self
            .seed
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        self.notes[chip] = NoteSources {
            key: start.key,
            velocity: start.velocity,
            release_velocity: self.release_velocity[usize::from(start.key & 127)],
            random: (self.seed >> 8) as f32 / (1 << 23) as f32 - 1.0,
            moved: false,
        };
        if self.kit.is_on() {
            self.kit.start(chip);
            self.run(
                chip,
                &Inputs {
                    seconds: 0.0,
                    ..*inputs
                },
            );
            // The next control block is the first one of the note, also for "Note on".
            self.kit.start(chip);
        }
    }

    /// Change the key of a chip in a legato note.
    pub(super) fn change_key(&mut self, chip: usize, key: u8) {
        self.notes[chip].key = key;
    }

    /// End the note of a chip.
    pub(super) fn release(&mut self, chip: usize) {
        let note = &mut self.notes[chip];
        note.release_velocity = self.release_velocity[usize::from(note.key & 127)];
        self.kit.release(chip);
    }

    /// Take the modulation away from a chip that rests. Give `true` if it had one.
    pub(super) fn rest(&mut self, chip: usize) -> bool {
        let moved = std::mem::take(&mut self.notes[chip].moved);
        if moved {
            self.kit.rest(chip);
        }
        moved
    }

    /// Run the modulators of a chip for one control block.
    pub(super) fn run(&mut self, chip: usize, inputs: &Inputs) {
        if !self.kit.is_on() {
            return;
        }
        let note = &mut self.notes[chip];
        note.moved = true;
        let expression = inputs.expression;
        self.kit.run(
            chip,
            &inputs.transport,
            inputs.seconds,
            |sources: &mut SourceValues| {
                let mut set = |source: Source, value: f32| sources[source.index()] = value;
                for (number, level) in (0..).zip(inputs.envelopes) {
                    set(Source::Env(number), level);
                }
                set(Source::Velocity, note.velocity);
                set(Source::ReleaseVelocity, note.release_velocity);
                set(Source::Key, (f32::from(note.key) - 64.0) / 64.0);
                set(Source::ModWheel, expression.modulation);
                set(Source::PitchBend, expression.bend);
                set(Source::Aftertouch, expression.pressure);
                set(Source::Random, note.random);
            },
        );
    }

    /// Put the modulation of a chip on the values of `common`. `values` are the knobs.
    pub(super) fn modulate(
        &self,
        chip: usize,
        values: &[f32; PARAM_COUNT],
        expression: &Expression,
        common: &mut Common,
    ) {
        if !self.kit.is_on() {
            return;
        }
        // The ramps and the frame tables are in `common`: the modulation adds to them.
        let mut base = *values;
        base[index::CUTOFF] = common.cutoff;
        for (osc, width) in index::OSC.into_iter().zip(common.widths) {
            base[osc + index::PULSE_WIDTH] = width;
        }
        let mut moved = base;
        self.kit.values(chip, &PARAMS, &base, &mut moved);
        common.cutoff = moved[index::CUTOFF];
        common.widths = index::OSC.map(|osc| moved[osc + index::PULSE_WIDTH]);
        common.set_settings(Settings::new(&moved), expression);
        if self.kit.modulates(index::LEVEL) {
            // The knob is in the gain of the whole synth.
            common.level = db_to_gain(moved[index::LEVEL] - values[index::LEVEL]);
        }
    }
}
