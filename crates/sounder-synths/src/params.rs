//! The parameters of a synth plugin and the saved state.
//!
//! The values are `f64` in atomics: the main thread (host calls, state load)
//! and the audio thread read and write them without a lock.
//!
//! The state is UTF-8 text, so a preset file stays readable:
//!
//! ```text
//! sounder-synth 1
//! 1 2000
//! 2 0.25
//! ```
//!
//! Each line after the header has a parameter ID and a value. A load ignores
//! unknown IDs and keeps the current value of a missing ID, so a new plugin
//! version reads the state of an old version.
//!
//! A synth with an extra state (for example recorded motion) adds lines
//! `x <index> <value>` for each value that is not 0 ([`encode_extra`]). The
//! parameter load skips these lines: their first word is not a number.

use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};

use sounder_dsp::param::{Mutation, hertz_decimals, percent_scale};

/// The first line of the state.
pub const STATE_HEADER: &str = "sounder-synth 1";

/// The unit of an amount.
const PERCENT: &str = "%";

/// The description of one parameter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParamSpec {
    /// The CLAP parameter ID. It must never change: projects and presets save it.
    pub id: u32,
    /// The name for people.
    pub name: &'static str,
    /// The smallest value.
    pub min: f64,
    /// The largest value.
    pub max: f64,
    /// The start value.
    pub default: f64,
    /// The unit for the display, for example `Hz` or `dB`. Empty for no unit.
    /// With `%` the value is an amount: 1 shows as `100 %`.
    pub unit: &'static str,
    /// The names of the steps of a stepped parameter (`min` = 0, step 1 for each name).
    pub steps: &'static [&'static str],
    /// How far "Mutate" moves the parameter.
    pub mutation: Mutation,
}

impl ParamSpec {
    /// Make a continuous parameter.
    pub const fn new(
        id: u32,
        name: &'static str,
        min: f64,
        max: f64,
        default: f64,
        unit: &'static str,
    ) -> Self {
        Self {
            id,
            name,
            min,
            max,
            default,
            unit,
            steps: &[],
            mutation: Mutation::Free,
        }
    }

    /// Make a stepped parameter with one step for each name. `default` is a step index.
    pub const fn stepped(
        id: u32,
        name: &'static str,
        steps: &'static [&'static str],
        default: u32,
    ) -> Self {
        Self {
            id,
            name,
            min: 0.0,
            max: (steps.len() - 1) as f64,
            default: default as f64,
            unit: "",
            steps,
            mutation: Mutation::Free,
        }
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

    /// Tell if the parameter has steps.
    pub fn is_stepped(&self) -> bool {
        !self.steps.is_empty()
    }

    /// Give the value in the range of the parameter. A stepped value goes to the next step.
    pub fn clamp(&self, value: f64) -> f64 {
        let value = value.clamp(self.min, self.max);
        if self.is_stepped() {
            value.round()
        } else {
            value
        }
    }

    /// Write the value for people: the step name, or the number with the unit.
    pub fn format(&self, value: f64, out: &mut impl std::fmt::Write) -> std::fmt::Result {
        if self.is_stepped() {
            let index = self.clamp(value) as usize;
            return out.write_str(self.steps.get(index).copied().unwrap_or("?"));
        }
        if self.unit == PERCENT {
            // The sum makes `0` from `-0`.
            return write!(out, "{:.0} %", (value * 100.0).round_ties_even() + 0.0);
        }
        let digits = match value.abs() {
            _ if self.unit == "Hz" => hertz_decimals(value as f32),
            v if v >= 100.0 => 0,
            v if v >= 10.0 => 1,
            _ => 2,
        };
        write!(out, "{value:.digits$}")?;
        if !self.unit.is_empty() {
            write!(out, " {}", self.unit)?;
        }
        Ok(())
    }

    /// Read a value that people typed: a step name or a number (a unit after it is allowed).
    /// An amount has a percent (`50 %`, `50`) or a stored value (`0.5`), see [`percent_scale`].
    pub fn parse(&self, text: &str) -> Option<f64> {
        let text = text.trim();
        if let Some(index) = self.steps.iter().position(|s| s.eq_ignore_ascii_case(text)) {
            return Some(index as f64);
        }
        let word = text.split_whitespace().next()?;
        if self.unit != PERCENT {
            return word.parse().ok().map(|v| self.clamp(v));
        }
        let number: f64 = word.trim_end_matches('%').parse().ok()?;
        let largest = self.min.abs().max(self.max.abs());
        Some(self.clamp(number / percent_scale(number, text.ends_with('%'), largest)))
    }
}

/// The parameter values of one plugin instance.
#[derive(Debug)]
pub struct Params {
    specs: &'static [ParamSpec],
    values: Vec<AtomicU64>,
}

impl Params {
    /// Make the table with the default values.
    pub fn new(specs: &'static [ParamSpec]) -> Self {
        Self {
            specs,
            values: specs
                .iter()
                .map(|s| AtomicU64::new(s.default.to_bits()))
                .collect(),
        }
    }

    /// The parameter descriptions.
    pub fn specs(&self) -> &'static [ParamSpec] {
        self.specs
    }

    /// Give the index of the parameter with this ID.
    pub fn index(&self, id: u32) -> Option<usize> {
        self.specs.iter().position(|s| s.id == id)
    }

    /// Give the value at `index`. An index out of range gives 0.
    pub fn get(&self, index: usize) -> f64 {
        self.values
            .get(index)
            .map_or(0.0, |v| f64::from_bits(v.load(Ordering::Relaxed)))
    }

    /// Give the value of the parameter with this ID.
    pub fn get_by_id(&self, id: u32) -> Option<f64> {
        self.index(id).map(|index| self.get(index))
    }

    /// Set the value at `index`, limited to the range of the parameter.
    pub fn set(&self, index: usize, value: f64) {
        if let (Some(spec), Some(slot)) = (self.specs.get(index), self.values.get(index)) {
            slot.store(spec.clamp(value).to_bits(), Ordering::Relaxed);
        }
    }

    /// Set the value of the parameter with this ID. An unknown ID does nothing.
    pub fn set_by_id(&self, id: u32, value: f64) {
        if let Some(index) = self.index(id) {
            self.set(index, value);
        }
    }

    /// Give the state text of the current values.
    pub fn save(&self) -> String {
        let values: Vec<f64> = (0..self.specs.len()).map(|i| self.get(i)).collect();
        encode_state(self.specs, &values)
    }

    /// Load a state text.
    ///
    /// # Errors
    ///
    /// Gives an error if the text does not start with [`STATE_HEADER`].
    pub fn load(&self, text: &str) -> Result<(), StateError> {
        let mut lines = text.lines();
        if lines.next().map(str::trim) != Some(STATE_HEADER) {
            return Err(StateError);
        }
        for line in lines {
            let mut parts = line.split_whitespace();
            let (Some(id), Some(value)) = (parts.next(), parts.next()) else {
                continue;
            };
            if let (Ok(id), Ok(value)) = (id.parse(), value.parse()) {
                self.set_by_id(id, value);
            }
        }
        Ok(())
    }
}

/// The state text is not a synth state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StateError;

impl std::fmt::Display for StateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the data is not a Sounder synth state")
    }
}

impl std::error::Error for StateError {}

/// Give the state text for `values` (one for each spec, in the order of the specs).
pub fn encode_state(specs: &[ParamSpec], values: &[f64]) -> String {
    let mut text = String::from(STATE_HEADER);
    text.push('\n');
    for (spec, value) in specs.iter().zip(values) {
        // Writing to a `String` does not fail.
        let _ = writeln!(text, "{} {}", spec.id, value);
    }
    text
}

/// Give the state text `text` with the parameter values `values` (ID and
/// value). The other lines do not change. Gives `None` if the text is not a
/// synth state.
///
/// A host uses it to save the values that the user set, not the values that
/// automation moved.
pub fn with_values(text: &str, values: &[(u32, f64)]) -> Option<String> {
    if text.lines().next().map(str::trim) != Some(STATE_HEADER) {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let id = line.split_whitespace().next().and_then(|w| w.parse().ok());
        match values.iter().find(|(known, _)| Some(*known) == id) {
            Some((id, value)) => {
                // Writing to a `String` does not fail.
                let _ = writeln!(out, "{id} {value}");
            }
            None => out.push_str(line),
        }
    }
    Some(out)
}

/// Give the state lines of an extra state: one line `x <index> <value>` for each value that is not 0.
pub fn encode_extra(values: &[f32]) -> String {
    let mut text = String::new();
    for (index, value) in values.iter().enumerate() {
        if *value != 0.0 {
            // Writing to a `String` does not fail.
            let _ = writeln!(text, "x {index} {value}");
        }
    }
    text
}

/// Read the extra state lines of a state text into `values`. The values without a line become 0.
pub fn decode_extra(text: &str, values: &mut [f32]) {
    values.fill(0.0);
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        if parts.next() != Some("x") {
            continue;
        }
        let (Some(index), Some(value)) = (parts.next(), parts.next()) else {
            continue;
        };
        if let (Ok(index), Ok(value)) = (index.parse::<usize>(), value.parse::<f32>())
            && let Some(slot) = values.get_mut(index)
            && value.is_finite()
        {
            *slot = value;
        }
    }
}

/// Give the values of a preset: the defaults, with the values in `changes` (ID, value) on top.
pub fn preset_values(specs: &[ParamSpec], changes: &[(u32, f64)]) -> Vec<f64> {
    specs
        .iter()
        .map(|spec| {
            changes
                .iter()
                .find(|(id, _)| *id == spec.id)
                .map_or(spec.default, |(_, value)| spec.clamp(*value))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    static SPECS: [ParamSpec; 3] = [
        ParamSpec::new(1, "Cutoff", 20.0, 20_000.0, 1_000.0, "Hz"),
        ParamSpec::stepped(2, "Wave", &["Saw", "Square"], 0),
        ParamSpec::new(7, "Level", -48.0, 6.0, -12.0, "dB"),
    ];

    #[test]
    fn values_are_clamped_and_stepped() {
        let params = Params::new(&SPECS);
        params.set(0, 99_999.0);
        params.set(1, 0.7);
        assert_eq!(params.get(0), 20_000.0);
        assert_eq!(params.get(1), 1.0);
        assert_eq!(params.get(9), 0.0);
        assert_eq!(params.get_by_id(7), Some(-12.0));
    }

    #[test]
    fn state_round_trip_and_unknown_ids() {
        let params = Params::new(&SPECS);
        params.set(0, 440.5);
        params.set(2, 3.0);
        let text = params.save();
        assert!(text.starts_with(STATE_HEADER));
        let other = Params::new(&SPECS);
        assert_eq!(other.load(&format!("{text}99 5\nbroken\n")), Ok(()));
        assert_eq!(other.get(0), 440.5);
        assert_eq!(other.get(2), 3.0);
        assert_eq!(other.load("something else"), Err(StateError));
    }

    #[test]
    fn missing_id_keeps_value() {
        let params = Params::new(&SPECS);
        params.set(0, 300.0);
        params
            .load(&format!("{STATE_HEADER}\n7 1\n"))
            .expect("a valid state");
        assert_eq!(params.get(0), 300.0);
        assert_eq!(params.get(2), 1.0);
    }

    #[test]
    fn format_and_parse() {
        let mut text = String::new();
        SPECS[0].format(1234.4, &mut text).expect("format");
        assert_eq!(text, "1234 Hz");
        text.clear();
        SPECS[1].format(1.0, &mut text).expect("format");
        assert_eq!(text, "Square");
        assert_eq!(SPECS[1].parse("square"), Some(1.0));
        assert_eq!(SPECS[2].parse(" -6.5 dB"), Some(-6.5));
        assert_eq!(SPECS[2].parse("loud"), None);
    }

    /// RP-1 and RP-2: another host shows and reads the same texts as Sounder.
    #[test]
    fn rates_and_amounts_have_the_texts_of_the_devices() {
        let text = |spec: &ParamSpec, value| {
            let mut text = String::new();
            spec.format(value, &mut text).expect("format");
            text
        };
        let rate = ParamSpec::new(1, "Rate", 0.01, 30.0, 1.0, "Hz");
        assert_eq!(text(&rate, 0.014), "0.014 Hz");
        assert_eq!(text(&rate, 0.3), "0.30 Hz");
        assert_eq!(text(&rate, 12.0), "12 Hz");
        let mix = ParamSpec::new(2, "Mix", 0.0, 1.0, 0.5, "%");
        assert_eq!(text(&mix, 0.7), "70 %");
        for (typed, value) in [
            ("50 %", 0.5),
            ("50%", 0.5),
            ("50", 0.5),
            ("0.5", 0.5),
            ("1", 1.0),
        ] {
            assert_eq!(mix.parse(typed), Some(value), "{typed}");
        }
        assert_eq!(mix.parse("%"), None);
    }

    #[test]
    fn extra_state_round_trip_next_to_parameters() {
        let params = Params::new(&SPECS);
        let text = format!("{}{}", params.save(), encode_extra(&[0.0, 0.5, 0.0, -2.0]));
        let mut values = [9.0; 4];
        decode_extra(&text, &mut values);
        assert_eq!(values, [0.0, 0.5, 0.0, -2.0]);
        // The parameter load skips the extra lines.
        assert_eq!(Params::new(&SPECS).load(&text), Ok(()));
        decode_extra("x 9 1\nx 1 nan\n", &mut values);
        assert_eq!(values, [0.0; 4]);
    }

    #[test]
    fn with_values_changes_only_the_named_parameters() {
        let params = Params::new(&SPECS);
        params.set(0, 45.0);
        let text = format!("{}{}kit 1 2\n", params.save(), encode_extra(&[0.5]));
        let base = with_values(&text, &[(1, 28.0), (99, 3.0)]).expect("a synth state");
        assert_eq!(base, text.replace("1 45\n", "1 28\n"));
        assert_eq!(with_values("other", &[(1, 28.0)]), None);
    }

    #[test]
    fn preset_values_fill_defaults() {
        assert_eq!(
            preset_values(&SPECS, &[(2, 1.0), (1, 50_000.0)]),
            vec![20_000.0, 1.0, -12.0]
        );
    }
}
