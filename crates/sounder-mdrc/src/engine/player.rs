//! The notes of one chip and the registers that they give.

use sounder_synths::{Expression, note_frequency};

use super::note::{Note, Start};
use super::settings::{Settings, TRACK_KEY};
use crate::{Clock, OutputRegisters, VOICES, VoiceRegisters};

/// The highest register of the cutoff.
const HIGHEST_CUTOFF: f32 = 2_047.0;

/// The highest register of the pulse width.
const HIGHEST_WIDTH: f32 = 4_095.0;

/// The values that the registers of a chip come from: the knobs, and what the frame tables and the
/// Mod kit made of them.
#[derive(Clone, Copy, Debug)]
pub(super) struct Common {
    pub(super) settings: Settings,
    pub(super) clock: Clock,
    /// The cutoff and the pulse widths with their short ramps, 0 to 1.
    pub(super) cutoff: f32,
    pub(super) widths: [f32; VOICES],
    /// The pitch bend in semitones.
    pub(super) bend: f32,
    /// The vibrato depth in semitones.
    pub(super) vibrato: f32,
    /// The gain of the Mod kit on the level.
    pub(super) level: f32,
}

impl Common {
    /// Set the settings and the values that come from them and from the controllers.
    pub(super) fn set_settings(&mut self, settings: Settings, expression: &Expression) {
        self.settings = settings;
        self.bend = expression.bend * settings.bend_range;
        self.vibrato = settings.vibrato_depth + expression.modulation * settings.wheel_vibrato;
    }
}

/// The notes of the three oscillators of a chip.
#[derive(Clone, Copy, Debug)]
pub(super) struct Player {
    pub(super) notes: [Note; VOICES],
    /// The oscillator of the newest note: the filter and the level follow it.
    pub(super) lead: usize,
}

impl Player {
    /// Make a player without notes.
    pub(super) fn new() -> Self {
        Self {
            notes: [0, 1, 2].map(Note::new),
            lead: 0,
        }
    }

    /// Tell if no note plays or waits.
    pub(super) fn is_idle(&self) -> bool {
        self.notes.iter().all(Note::is_idle)
    }

    /// Give the last start of the newest note.
    pub(super) fn lead_start(&self) -> Start {
        self.notes[self.lead].start()
    }

    /// Give the registers of oscillator `osc`.
    pub(super) fn voice(&self, osc: usize, common: &Common) -> VoiceRegisters {
        let note = &self.notes[osc];
        let source = note.start().source;
        let settings = &common.settings.oscillators[source];
        let registers = VoiceRegisters {
            frequency: self.frequency(osc, common),
            pulse_width: (common.widths[source] * HIGHEST_WIDTH).round() as u16,
            waves: settings.waves,
            ring: settings.ring,
            sync: settings.sync,
            test: settings.test,
            ..VoiceRegisters::default()
        };
        if note.is_waiting() {
            // The hard restart: the envelope closes with the fastest rate.
            return registers;
        }
        VoiceRegisters {
            gate: note.gate() && settings.sounds,
            attack: settings.attack,
            decay: settings.decay,
            sustain: settings.sustain,
            release: settings.release,
            ..registers
        }
    }

    /// Give the frequency register of oscillator `osc`.
    ///
    /// A note above the highest register plays one or more octaves lower. The bend and the vibrato
    /// do not change the octave: they stop at the highest register.
    fn frequency(&self, osc: usize, common: &Common) -> u16 {
        let note = &self.notes[osc];
        let start = note.start();
        let settings = &common.settings.oscillators[start.source];
        let key = settings.fixed_key.unwrap_or_else(|| note.pitch());
        let steady = key + settings.semitones + start.spread * common.settings.detune;
        let highest = common.clock.frequency(u16::MAX);
        let mut hz = f64::from(note_frequency(steady));
        while hz > highest {
            hz *= 0.5;
        }
        let moved = common.bend + common.vibrato * note.vibrato();
        common.clock.register(hz * f64::from((moved / 12.0).exp2()))
    }

    /// Give the registers of the filter and the output. `clicks` lets a volume change click, and
    /// `noise` turns the noise floor on.
    pub(super) fn output(&self, common: &Common, clicks: bool, noise: bool) -> OutputRegisters {
        let settings = &common.settings;
        let [low, band, high] = settings.outputs;
        OutputRegisters {
            cutoff: self.cutoff(common),
            resonance: settings.resonance,
            routes: self
                .notes
                .map(|note| settings.oscillators[note.start().source].filtered),
            low,
            band,
            high,
            volume: settings.volume,
            volume_clicks: settings.volume_clicks && clicks,
            computer_output: settings.computer_output,
            character: settings.character,
            noise_floor: if noise { settings.noise_floor } else { 0.0 },
        }
    }

    /// Give the cutoff register: the knob, times the octaves of the key, plus the velocity.
    fn cutoff(&self, common: &Common) -> u16 {
        let settings = &common.settings;
        let lead = &self.notes[self.lead];
        let octaves = (lead.pitch() - TRACK_KEY) / 12.0 * settings.key_track;
        let velocity = lead.start().velocity * settings.velocity_cutoff;
        let part = common.cutoff * octaves.exp2() + velocity;
        (part.clamp(0.0, 1.0) * HIGHEST_CUTOFF).round() as u16
    }

    /// Give the left and the right level of the chip.
    pub(super) fn levels(&self, common: &Common) -> [f32; 2] {
        let settings = &common.settings;
        let start = self.lead_start();
        let level = start.share * (1.0 - settings.velocity_level * (1.0 - start.velocity));
        // The same power at each place, and 1 on both sides in the middle.
        let angle = (start.spread * settings.width + 1.0) * std::f32::consts::FRAC_PI_4;
        let side = |x: f32| x * std::f32::consts::SQRT_2 * level * common.level;
        [side(angle.cos()), side(angle.sin())]
    }
}
