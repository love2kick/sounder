//! Descriptions of device parameters.
//!
//! A device (an instrument now, effects in a later phase) has a fixed list of
//! parameters. Each parameter has a [`ParamInfo`]: name, range, default value
//! and display unit. The views make controls from this list, and MIDI learn
//! maps a controller value (0 to 127) into the range.

mod mutation;
mod snap;

pub use mutation::Mutation;
pub use snap::{Mark, ON_MARK, Snap};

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
    /// An amount: the value 1 is 100 %. The value can be negative or over 1.
    Percent,
    /// A unit that a plugin gives as text, for example `ms` or `%`. The value
    /// is shown as it is, with the text after it.
    Suffix(&'static str),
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
    /// The section of the device that has the parameter, for example `Filter`.
    /// Empty if the device has no sections.
    pub group: &'static str,
    /// The row of the table of steps for a drag and the wheel in the window.
    pub snap: Snap,
    /// How far "Mutate" moves the parameter.
    pub mutation: Mutation,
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
            group: "",
            snap: Snap::Auto,
            mutation: Mutation::Free,
        }
    }

    /// Give the same parameter in the section `group`.
    pub const fn in_group(self, group: &'static str) -> Self {
        Self { group, ..self }
    }

    /// Give the same parameter for a value that "Mutate" does not move.
    pub const fn kept(self) -> Self {
        Self {
            mutation: Mutation::Kept,
            ..self
        }
    }

    /// Give the same parameter for a value that "Mutate" moves by small steps.
    pub const fn gentle(self) -> Self {
        Self {
            mutation: Mutation::Gentle,
            ..self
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
            group: "",
            snap: Snap::Auto,
            mutation: Mutation::Free,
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
            Unit::Hertz => format!("{value:.*} Hz", hertz_decimals(value)),
            Unit::Seconds if value < 1.0 => format!("{} ms", milliseconds(value * 1000.0)),
            Unit::Seconds => format!("{value:.2} s"),
            Unit::Decibels => format!("{value:.1} dB"),
            Unit::Cents => format!("{value:.0} ct"),
            Unit::Octaves => format!("{value:.1} oct"),
            Unit::Note => note_name(value.round() as u8),
            Unit::Semitones => format!("{:+.0} st", value.round()),
            Unit::Integer => format!("{:.0}", value.round()),
            // The sum makes `0` from `-0`.
            Unit::Percent => format!("{:.0} %", (value * 100.0).round_ties_even() + 0.0),
            Unit::Suffix(suffix) => format!("{} {suffix}", plain_number(value)),
        }
    }

    /// Read a value that people typed, in the unit of the display.
    ///
    /// A step name selects its step. A number can have a unit after it:
    /// `1.5k` and `1.5 kHz` are 1500 Hz, `250 ms` is 0.25 s. A note has its
    /// number or its name (`C#3`). An amount has a percent (`50 %`), a stored
    /// value (`0.5`) or a percent without its sign (`50`), see [`percent_scale`].
    /// Gives `None` if the text has no number. The value is clamped to the range.
    pub fn parse(&self, text: &str) -> Option<f32> {
        self.read(text).map(|value| self.clamp(value))
    }

    /// Read a value like [`ParamInfo::parse`], but do not clamp it: the caller can tell people
    /// that it is outside the range.
    pub fn read(&self, text: &str) -> Option<f32> {
        let text = text.trim();
        if let Some(step) = self.steps.iter().position(|s| s.eq_ignore_ascii_case(text)) {
            return Some(step as f32);
        }
        if self.unit == Unit::Note
            && let Some(note) = note_number(text)
        {
            return Some(f32::from(note));
        }
        let end = text
            .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+')))
            .unwrap_or(text.len());
        let number: f32 = text[..end].parse().ok()?;
        let rest = text[end..].trim().to_ascii_lowercase();
        let value = match self.unit {
            Unit::Hertz if rest.starts_with('k') => number * 1000.0,
            Unit::Seconds if rest.starts_with("ms") => number / 1000.0,
            Unit::Percent => {
                let sign = rest.starts_with('%');
                number / percent_scale(number.into(), sign, self.largest().into()) as f32
            }
            // A plain value such as a gain of 0.5 is also "50 %". A larger range is not a part.
            Unit::None if rest.starts_with('%') && self.largest() <= PART_MAX => number / 100.0,
            _ => number,
        };
        Some(value)
    }

    /// Give the largest distance of a value from 0.
    fn largest(&self) -> f32 {
        self.min.abs().max(self.max.abs())
    }
}

/// The largest value of a range that can be a part of 1, for example a width of 200 %.
pub const PART_MAX: f32 = 2.0;

/// Give the number that divides a typed `number` of an amount: 100 for a
/// percent, 1 for a stored value.
///
/// With the percent `sign` the number is a percent. Without it, a number up to
/// 1, or up to the `largest` value of the range, is the stored value: `0.8` is
/// 80 % and `1` is 100 %. A larger number is a percent: `50` is 50 %.
pub fn percent_scale(number: f64, sign: bool, largest: f64) -> f64 {
    if sign || number.abs() > largest.max(1.0) {
        100.0
    } else {
        1.0
    }
}

/// Give the number of decimals of a frequency under 1000 Hz: slow rates show
/// their real value, and frequencies from 10 Hz have no decimals.
pub fn hertz_decimals(hz: f32) -> usize {
    match hz.abs() {
        // 9.996 rounds to 10.
        v if v >= 9.995 => 0,
        v if v >= 0.0995 => 2,
        _ => 3,
    }
}

/// Give a time in milliseconds: under 10 ms with a tenth if it has one, `0.4` or `5`.
fn milliseconds(ms: f32) -> String {
    let tenths = (ms * 10.0).round();
    match ms.abs() {
        // A time of over 0 never shows as 0.
        v if v > 0.0 && v < 0.05 => format!("{ms:.3}"),
        _ if tenths.abs() < 100.0 && tenths % 10.0 != 0.0 => format!("{ms:.1}"),
        _ => format!("{ms:.0}"),
    }
}

/// Give a number with fewer decimals for larger values: `1200`, `12.5`, `0.25`.
fn plain_number(value: f32) -> String {
    match value.abs() {
        v if v >= 100.0 => format!("{value:.0}"),
        v if v >= 10.0 => format!("{value:.1}"),
        _ => format!("{value:.2}"),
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

/// Give the MIDI note of a name such as `C4`, `A#3` or `Bb3`, or `None`.
fn note_number(name: &str) -> Option<u8> {
    let mut chars = name.trim().chars();
    let key = match chars.next()?.to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let rest = chars.as_str();
    let (shift, octave) = match rest.strip_prefix('#') {
        Some(octave) => (1, octave),
        None => rest
            .strip_prefix('b')
            .map_or((0, rest), |octave| (-1, octave)),
    };
    let octave: i32 = octave.parse().ok()?;
    let note = octave.checked_add(1)?.checked_mul(12)? + key + shift;
    u8::try_from(note).ok().filter(|note| *note <= 127)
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
    fn read_keeps_a_value_outside_the_range() {
        assert_eq!(MIX.read("150 %"), Some(1.5));
        assert_eq!(MIX.parse("150 %"), Some(1.0));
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
    fn suffix_unit_shows_plugin_text() {
        let time = ParamInfo::linear("Time", 0.0, 2000.0, 250.0, Unit::Suffix("ms"));
        assert_eq!(time.format(250.0), "250 ms");
        assert_eq!(time.format(12.5), "12.5 ms");
        assert_eq!(MIX.in_group("Out").group, "Out");
    }

    #[test]
    fn parse_reads_numbers_units_and_steps() {
        assert_eq!(CUTOFF.parse("1.5k"), Some(1500.0));
        assert_eq!(CUTOFF.parse("1.5 kHz"), Some(1500.0));
        assert_eq!(CUTOFF.parse("440 Hz"), Some(440.0));
        assert_eq!(CUTOFF.parse("5"), Some(20.0), "clamped to the range");
        let attack = ParamInfo::log("Attack", 0.001, 5.0, 0.01, Unit::Seconds);
        assert_eq!(attack.parse("250 ms"), Some(0.25));
        assert_eq!(attack.parse("2"), Some(2.0));
        let amount = ParamInfo::linear("Amount", 0.0, 1.0, 0.5, Unit::Percent);
        assert_eq!(amount.parse("40 %"), Some(0.4));
        assert_eq!(MIX.parse("50 %"), Some(0.5), "a plain part");
        let bits = ParamInfo::linear("Bits", 1.0, 16.0, 8.0, Unit::None);
        assert_eq!(bits.parse("12 %"), Some(12.0), "not a part");
        assert_eq!(WAVE.parse("square"), Some(1.0));
        assert_eq!(MIX.parse("-0.5"), Some(0.0));
        assert_eq!(MIX.parse("abc"), None);
    }

    /// RP-1: a rate shows its real value under 10 Hz, and nothing changes above.
    #[test]
    fn slow_rates_show_decimals() {
        let rate = ParamInfo::log("Rate", 0.01, 2_000.0, 1.0, Unit::Hertz);
        for (value, text) in [
            (0.01, "0.010 Hz"),
            (0.014, "0.014 Hz"),
            (0.05, "0.050 Hz"),
            (0.0996, "0.10 Hz"),
            (0.4, "0.40 Hz"),
            (1.4, "1.40 Hz"),
            (9.99, "9.99 Hz"),
            (9.996, "10 Hz"),
            (10.4, "10 Hz"),
            (440.0, "440 Hz"),
            (1_500.0, "1.50 kHz"),
        ] {
            assert_eq!(rate.format(value), text);
        }
    }

    /// RP-2: with the sign a number is a percent. Without it, a number in the
    /// range is the stored value and a larger one is a percent.
    #[test]
    fn an_amount_reads_percent_and_stored_values() {
        let part = |min, max| ParamInfo::linear("Amount", min, max, 0.5, Unit::Percent);
        let mix = part(0.0, 1.0);
        for (text, value) in [
            ("50 %", 0.5),
            ("50%", 0.5),
            ("50", 0.5),
            ("0.5", 0.5),
            ("0.8", 0.8),
            ("1", 1.0),
            ("1 %", 0.01),
            ("0.5 %", 0.005),
            ("2", 0.02),
            ("100", 1.0),
            ("150", 1.0),
            ("0", 0.0),
        ] {
            assert_eq!(mix.parse(text), Some(value), "{text}");
        }
        // A range that ends under 1: "1" is still the full amount.
        assert_eq!(part(0.0, 0.95).parse("1"), Some(0.95));
        // A range over 1: "1.5" and "2" are stored values, "150" is a percent.
        let width = part(0.0, 2.0);
        assert_eq!(width.parse("1.5"), Some(1.5));
        assert_eq!(width.parse("2"), Some(2.0));
        assert_eq!(width.parse("150"), Some(1.5));
        // A range with both directions.
        let depth = part(-1.0, 1.0);
        assert_eq!(depth.parse("-0.5"), Some(-0.5));
        assert_eq!(depth.parse("-1"), Some(-1.0));
        assert_eq!(depth.parse("-50"), Some(-0.5));
        assert_eq!(depth.format(-0.001), "0 %");
        assert_eq!(depth.format(-0.5), "-50 %");
    }

    #[test]
    fn note_names_and_frequencies() {
        for note in 0..=127 {
            assert_eq!(note_number(&note_name(note)), Some(note));
        }
        assert_eq!(note_number("Bb3"), Some(58));
        assert_eq!(note_number("c4"), Some(60));
        for text in ["", "H2", "C", "60", "G#9", "C99999999999", "C2147483647"] {
            assert_eq!(note_number(text), None, "{text}");
        }
        assert_eq!(note_name(60), "C4");
        assert_eq!(note_name(58), "A#3");
        assert_eq!(note_name(0), "C-1");
        assert!((note_frequency(69.0) - 440.0).abs() < 1e-3);
        assert!((note_frequency(81.0) - 880.0).abs() < 1e-2);
    }
}
