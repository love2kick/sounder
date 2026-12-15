//! Descriptions of device parameters.
//!
//! A device (an instrument now, effects in a later phase) has a fixed list of
//! parameters. Each parameter has a [`ParamInfo`]: name, range, default value
//! and display unit. The views make controls from this list, and MIDI learn
//! maps a controller value (0 to 127) into the range.

/// The display unit of a parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    /// A plain number.
    None,
    /// Hertz.
    Hertz,
    /// Seconds.
    Seconds,
    /// Decibels.
    Decibels,
    /// Cents (1/100 of a semitone).
    Cents,
    /// Octaves.
    Octaves,
    /// A MIDI note number, shown as a note name.
    Note,
    /// Semitones, shown with a sign.
    Semitones,
    /// A whole number, for example a MIDI velocity.
    Integer,
    /// A part from 0 to 1, shown in percent.
    Percent,
}

/// The description of one parameter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParamInfo {
    /// The name for people.
    pub name: &'static str,
    /// The lowest value.
    pub min: f32,
    /// The highest value.
    pub max: f32,
    /// The start value.
    pub default: f32,
    /// The display unit.
    pub unit: Unit,
    /// Tells if a control moves on a log scale (frequencies and times).
    pub log: bool,
    /// The names of the steps for a parameter with discrete values, or empty.
    /// Value `n` is step `n`.
    pub steps: &'static [&'static str],
}

impl ParamInfo {
    /// Make a continuous parameter on a linear scale.
    pub const fn linear(name: &'static str, min: f32, max: f32, default: f32, unit: Unit) -> Self {
        Self {
            name,
            min,
            max,
            default,
            unit,
            log: false,
            steps: &[],
        }
    }

    /// Make a continuous parameter on a log scale. `min` must be more than 0.
    pub const fn log(name: &'static str, min: f32, max: f32, default: f32, unit: Unit) -> Self {
        Self {
            log: true,
            ..Self::linear(name, min, max, default, unit)
        }
    }

    /// Make a parameter with named steps. The default is step `default`.
    pub const fn stepped(name: &'static str, steps: &'static [&'static str], default: u8) -> Self {
        Self {
            name,
            min: 0.0,
            max: (steps.len() - 1) as f32,
            default: default as f32,
            unit: Unit::None,
            log: false,
            steps,
        }
    }

    /// Give `value` in the range of the parameter. A stepped value goes to the nearest step.
    pub fn clamp(&self, value: f32) -> f32 {
        let value = if value.is_nan() { self.default } else { value };
        let value = value.clamp(self.min, self.max);
        if self.steps.is_empty() {
            value
        } else {
            value.round()
        }
    }

    /// Give the value for a position from 0 to 1 on the control.
    pub fn from_normalized(&self, position: f32) -> f32 {
        let position = position.clamp(0.0, 1.0);
        let value = if self.log {
            self.min * (self.max / self.min).powf(position)
        } else {
            self.min + (self.max - self.min) * position
        };
        self.clamp(value)
    }

    /// Give the position from 0 to 1 on the control for a value.
    pub fn to_normalized(&self, value: f32) -> f32 {
        let value = self.clamp(value);
        if self.max <= self.min {
            return 0.0;
        }
        if self.log {
            (value / self.min).ln() / (self.max / self.min).ln()
        } else {
            (value - self.min) / (self.max - self.min)
        }
    }

    /// Give the value as text with its unit, for example `1200 Hz` or `Saw`.
    pub fn format(&self, value: f32) -> String {
        if let Some(step) = self.steps.get(self.clamp(value) as usize) {
            return (*step).to_owned();
        }
        match self.unit {
            Unit::None => format!("{value:.2}"),
            Unit::Hertz if value >= 1000.0 => format!("{:.2} kHz", value / 1000.0),
            Unit::Hertz => format!("{value:.0} Hz"),
            Unit::Seconds if value < 1.0 => format!("{:.0} ms", value * 1000.0),
            Unit::Seconds => format!("{value:.2} s"),
            Unit::Decibels => format!("{value:.1} dB"),
            Unit::Cents => format!("{value:.0} ct"),
            Unit::Octaves => format!("{value:.1} oct"),
            Unit::Note => note_name(value.round() as u8),
            Unit::Semitones => format!("{:+.0} st", value.round()),
            Unit::Integer => format!("{:.0}", value.round()),
            Unit::Percent => format!("{:.0} %", value * 100.0),
        }
    }
}

/// Give the name of a MIDI note, for example `C4` for 60 and `A#3` for 58.
pub fn note_name(note: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let octave = i32::from(note / 12) - 1;
    format!("{}{octave}", NAMES[usize::from(note % 12)])
}

/// Give the frequency in Hz of a MIDI note (A4 = 69 = 440 Hz).
pub fn note_frequency(note: f32) -> f32 {
    440.0 * 2.0_f32.powf((note - 69.0) / 12.0)
}

/// Give the default values of a parameter list.
pub fn defaults(params: &[ParamInfo]) -> Vec<f32> {
    params.iter().map(|p| p.default).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CUTOFF: ParamInfo = ParamInfo::log("Cutoff", 20.0, 20_000.0, 1_000.0, Unit::Hertz);
    const MIX: ParamInfo = ParamInfo::linear("Mix", 0.0, 1.0, 0.5, Unit::None);
    const WAVE: ParamInfo = ParamInfo::stepped("Wave", &["Saw", "Square", "Sine"], 0);

    #[test]
    fn normalized_round_trip() {
        for param in [CUTOFF, MIX] {
            for position in [0.0, 0.25, 0.5, 1.0] {
                let value = param.from_normalized(position);
                assert!((param.to_normalized(value) - position).abs() < 1e-4);
            }
        }
        // The middle of a log control from 20 Hz to 20 kHz is about 632 Hz.
        assert!((CUTOFF.from_normalized(0.5) - 632.5).abs() < 1.0);
    }

    #[test]
    fn stepped_values_round_to_steps() {
        assert_eq!(WAVE.max, 2.0);
        assert_eq!(WAVE.clamp(1.4), 1.0);
        assert_eq!(WAVE.from_normalized(1.0), 2.0);
        assert_eq!(WAVE.format(1.0), "Square");
    }

    #[test]
    fn clamp_keeps_range_and_replaces_nan() {
        assert_eq!(MIX.clamp(3.0), 1.0);
        assert_eq!(MIX.clamp(f32::NAN), 0.5);
    }

    #[test]
    fn formats_units() {
        assert_eq!(CUTOFF.format(1_500.0), "1.50 kHz");
        assert_eq!(CUTOFF.format(440.0), "440 Hz");
        let attack = ParamInfo::log("Attack", 0.001, 5.0, 0.01, Unit::Seconds);
        assert_eq!(attack.format(0.25), "250 ms");
        let root = ParamInfo::linear("Root", 0.0, 127.0, 60.0, Unit::Note);
        assert_eq!(root.format(60.0), "C4");
    }

    #[test]
    fn note_names_and_frequencies() {
        assert_eq!(note_name(60), "C4");
        assert_eq!(note_name(58), "A#3");
        assert_eq!(note_name(0), "C-1");
        assert!((note_frequency(69.0) - 440.0).abs() < 1e-3);
        assert!((note_frequency(81.0) - 880.0).abs() < 1e-2);
    }
}
