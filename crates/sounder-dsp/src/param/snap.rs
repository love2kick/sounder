//! The steps, the marks and the digits of a parameter.
//!
//! A drag and the wheel in the window move a value in useful steps, and a mark
//! such as 0 dB holds the value for a short way. Each parameter takes a row of
//! the table [`Snap`]: from its unit and its range, or an explicit one
//! ([`ParamInfo::snapping`]). The window asks here, and `sounder_ui::snap` does
//! the movement.
//!
//! Only the hand in the window uses the steps. A typed value, a file, a preset,
//! automation, MIDI, the console and the MCP server give exact values.

use super::{PART_MAX, ParamInfo, Unit};

/// The row of the table of steps that a parameter has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Snap {
    /// The row that fits the unit and the range.
    #[default]
    Auto,
    /// No steps, and only the default value is a mark: the unit is not known.
    Free,
    /// An amount: 1 %. A range with both directions has its mark at 0.
    Percent,
    /// A volume or a gain: 0.5 dB, with a mark at 0 dB.
    Gain,
    /// A threshold or a range in dB: 0.5 dB, with a mark each 6 dB.
    Threshold,
    /// A ceiling or a loudness target: 0.1 dB.
    Ceiling,
    /// A frequency that people hear as a tone: 1 Hz, and three digits over 1 kHz.
    Frequency,
    /// A slow rate: 0.01 Hz, 0.1 Hz from 1 Hz, 1 Hz from 10 Hz.
    Rate,
    /// A time: 0.1 ms, 1 ms from 10 ms, 0.01 s from 1 s.
    Time,
    /// Whole semitones.
    Semitones,
    /// Whole cents.
    Cents,
    /// Tenths of an octave.
    Octaves,
    /// A ratio such as 1:4: 0.1, and 0.5 from 4.
    Ratio,
    /// The quality of a filter: 0.05.
    Q,
    /// A factor such as a stretch: 0.05, with a mark at 1.
    Factor,
    /// An angle: 1 degree.
    Degrees,
    /// Whole numbers without marks.
    Whole,
}

/// A useful value that holds the pointer for a short way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mark {
    /// The value in the unit of the parameter.
    pub value: f32,
    /// Tells if the mark holds for a longer way: the default value or the middle.
    pub strong: bool,
}

/// The part of a step that a value can miss a line of the grid by rounding.
const NEAR: f64 = 1e-3;

/// The rounding error of a stored value for each step of its size.
const ROUNDING: f64 = 2.5e-7;

/// Give the steps for each unit at the size `at` of a value in the unit of its
/// row (percent, dB, Hz, seconds). `fine` is Shift.
fn steps_per_unit(row: Snap, at: f64, fine: bool) -> f64 {
    let ten = if fine { 10.0 } else { 1.0 };
    match row {
        Snap::Gain | Snap::Threshold => [2.0, 10.0][usize::from(fine)],
        Snap::Ceiling | Snap::Octaves => 10.0 * ten,
        Snap::Q | Snap::Factor => [20.0, 100.0][usize::from(fine)],
        Snap::Frequency => ten * by_size(at, &[(1e4, 0.01), (1e3, 0.1)], 1.0),
        Snap::Rate => {
            let high = [(1e4, 0.01), (1e3, 0.1), (10.0, 1.0), (1.0, 10.0)];
            ten * by_size(at, &high, 100.0)
        }
        Snap::Time => ten * by_size(at, &[(1.0, 100.0), (0.01, 1e3)], 1e4),
        Snap::Ratio => ten * by_size(at, &[(4.0, 2.0)], 10.0),
        Snap::Percent | Snap::Cents | Snap::Degrees => ten,
        Snap::Auto | Snap::Free | Snap::Semitones | Snap::Whole => 1.0,
    }
}

/// Give the number of the first entry whose limit `at` reaches, else `least`.
fn by_size(at: f64, table: &[(f64, f64)], least: f64) -> f64 {
    // A stored limit such as 0.01 s is a little off.
    let at = at.abs() * (1.0 + ROUNDING);
    let found = table.iter().find(|(limit, _)| at >= *limit);
    found.map_or(least, |(_, steps)| *steps)
}

/// The largest distance on the control (0 to 1) between a mark and a value that is on it.
pub const ON_MARK: f32 = 1e-4;

/// The least distance on the control (0 to 1) between the strong mark and a weak one.
const APART: f32 = 0.02;

impl ParamInfo {
    /// Give the same parameter with the row `snap` of the table of steps.
    pub const fn snapping(self, snap: Snap) -> Self {
        Self { snap, ..self }
    }

    /// Give the row of the table of steps, never [`Snap::Auto`].
    pub fn snap_row(&self) -> Snap {
        if !self.steps.is_empty() {
            return Snap::Whole;
        }
        if self.snap != Snap::Auto {
            return self.snap;
        }
        match self.unit {
            Unit::Percent | Unit::Suffix("%") => Snap::Percent,
            // A plain part, for example a step of a sequencer.
            Unit::None if self.largest() <= PART_MAX => Snap::Percent,
            Unit::Decibels if self.min < 0.0 && self.max > 0.0 => Snap::Gain,
            Unit::Decibels => Snap::Threshold,
            Unit::Hertz if self.min < 10.0 => Snap::Rate,
            Unit::Hertz => Snap::Frequency,
            Unit::Seconds | Unit::Suffix("ms") => Snap::Time,
            Unit::Cents | Unit::Suffix("ct") => Snap::Cents,
            Unit::Octaves | Unit::Suffix("oct") => Snap::Octaves,
            Unit::Semitones | Unit::Suffix("st") => Snap::Semitones,
            Unit::Note | Unit::Integer => Snap::Whole,
            Unit::Suffix("LUFS") => Snap::Ceiling,
            Unit::Suffix("°") => Snap::Degrees,
            Unit::Suffix("x") => Snap::Factor,
            Unit::None | Unit::Suffix(_) => Snap::Free,
        }
    }

    /// Give the number of stored units in one unit of the row: 0.01 for a percent.
    fn row_unit(&self, row: Snap) -> f64 {
        match (row, self.unit) {
            // A swing from 50 to 75 is stored as percent.
            (Snap::Percent, Unit::Suffix(_)) => 1.0,
            (Snap::Percent, _) => 100.0,
            (Snap::Time, Unit::Suffix("ms")) => 0.001,
            _ => 1.0,
        }
    }

    /// Give the value after a movement of the hand from `value` to the place `wanted`.
    ///
    /// The value goes to the last line of the grid that the movement reaches, so it
    /// never moves against the hand: from 33.37 % the first step up is 34 % and the
    /// first step down 33 %. Before that line the value stays the same. Both ends of
    /// the range can be reached. `fine` takes the steps of Shift.
    pub fn step_toward(&self, value: f32, wanted: f32, fine: bool) -> f32 {
        let wanted = self.clamp(wanted);
        let row = self.snap_row();
        if row == Snap::Free || wanted == value || wanted == self.min || wanted == self.max {
            return wanted;
        }
        let unit = self.row_unit(row);
        let at = f64::from(wanted) * unit;
        let steps = steps_per_unit(row, at, fine);
        let count = at * steps;
        let near = NEAR + count.abs() * ROUNDING;
        let up = wanted > value;
        let line = if up {
            (count + near).floor()
        } else {
            (count - near).ceil()
        };
        let way = line - f64::from(value) * unit * steps;
        let reached = if up { way > near } else { way < -near };
        if reached {
            // The sum makes 0 from -0.
            self.clamp((line / steps / unit) as f32 + 0.0)
        } else {
            value
        }
    }

    /// Give the value one step or more after `value`, for a turn of the wheel to
    /// `wanted`: at least one step in that direction. With `stops` it ends at a mark on its way.
    pub fn turn_toward(&self, value: f32, wanted: f32, fine: bool, stops: bool) -> f32 {
        let wanted = self.clamp(wanted);
        let row = self.snap_row();
        if row == Snap::Free || wanted == value {
            return wanted;
        }
        let unit = self.row_unit(row);
        let step = (1.0 / steps_per_unit(row, f64::from(value) * unit, fine) / unit) as f32;
        let least = if wanted > value {
            wanted.max(value + step)
        } else {
            wanted.min(value - step)
        };
        // A mark that the value has now does not hold it.
        let from = self.to_normalized(value);
        let to = self.to_normalized(least);
        let on_way = |mark: &Mark| {
            let at = self.to_normalized(mark.value);
            (at - from).abs() > ON_MARK && (at > from) == (to > from) && (at > to) != (to > from)
        };
        let marks = if stops { self.marks() } else { Vec::new() };
        let mut stops = marks.iter().filter(|mark| on_way(mark));
        let stop = if to > from {
            stops.next()
        } else {
            stops.next_back()
        };
        stop.map_or_else(|| self.step_toward(value, least, fine), |mark| mark.value)
    }

    /// Give the marks inside the range from the lowest to the highest one. The ends of
    /// the range are no marks: a drag stops there.
    pub fn marks(&self) -> Vec<Mark> {
        let row = self.snap_row();
        if row == Snap::Whole {
            return Vec::new();
        }
        let both = self.min < 0.0 && self.max > 0.0;
        let strong = match row {
            Snap::Percent | Snap::Gain | Snap::Semitones if both => 0.0,
            Snap::Cents | Snap::Octaves | Snap::Degrees if both => 0.0,
            Snap::Factor if self.min < 1.0 && self.max > 1.0 => 1.0,
            _ => self.default,
        };
        let (unit, middle) = (self.row_unit(row), self.to_normalized(strong));
        let weak = self.weak_marks(row, both);
        let mut marks: Vec<Mark> = (weak.into_iter())
            .map(|value| ((value / unit) as f32, false))
            .filter(|(value, _)| (self.to_normalized(*value) - middle).abs() > APART)
            .chain([(strong, true)])
            .filter(|(value, _)| *value > self.min && *value < self.max)
            .map(|(value, strong)| Mark { value, strong })
            .collect();
        marks.sort_by(|a, b| a.value.total_cmp(&b.value));
        marks
    }

    /// Give the values of the weak marks in the unit of the row.
    fn weak_marks(&self, row: Snap, both: bool) -> Vec<f64> {
        let list: &[f64] = match row {
            Snap::Percent if both => &[-50.0, 50.0],
            // An amount over 100 %, for example a width.
            Snap::Percent if self.max > 1.0 => &[50.0, 100.0, 200.0],
            Snap::Percent => &[25.0, 50.0, 75.0],
            Snap::Gain => &[-12.0, -6.0, 6.0, 12.0],
            Snap::Threshold => {
                let line = |at: f32| f64::from(at) / 6.0;
                let lines = line(self.min).ceil() as i32..=line(self.max).floor() as i32;
                return lines.map(|n| f64::from(n) * 6.0).collect();
            }
            Snap::Ceiling => &[-1.0, 0.0],
            Snap::Frequency => &[100.0, 200.0, 500.0, 1e3, 2e3, 5e3, 1e4],
            Snap::Rate => &[1.0],
            Snap::Time => &[0.01, 0.1, 1.0],
            Snap::Semitones => &[-24.0, -12.0, 12.0, 24.0],
            Snap::Cents => &[-50.0, 50.0],
            Snap::Octaves => {
                let lines = self.min.ceil() as i32..=self.max.floor() as i32;
                return lines.map(f64::from).collect();
            }
            Snap::Ratio => &[2.0, 4.0, 8.0],
            Snap::Q => &[0.7, 1.0, 2.0],
            Snap::Factor => &[0.5, 2.0],
            Snap::Degrees => &[90.0, 180.0, 270.0],
            Snap::Auto | Snap::Free | Snap::Whole => &[],
        };
        list.to_vec()
    }

    /// Give the value as a short text for a control in the window: no more digits than
    /// the step has. `fine` gives the digits of the step with Shift.
    ///
    /// [`ParamInfo::format`] gives the text for the console, the MCP server and the
    /// field in which people type.
    pub fn short_text(&self, value: f32, fine: bool) -> String {
        let row = self.snap_row();
        if matches!(row, Snap::Free | Snap::Whole | Snap::Auto) || self.unit == Unit::Semitones {
            return self.format(value);
        }
        let unit = self.row_unit(row);
        let exact = f64::from(value) * unit;
        let steps = steps_per_unit(row, exact, fine);
        // The digits first: 999.7 Hz is 1.00 kHz.
        let decimals = decimals_of(steps);
        let power = 10.0_f64.powi(decimals);
        let at = (exact * power).round() / power + 0.0;
        if at == 0.0 && exact.abs() > f64::from(f32::EPSILON) && self.min > 0.0 {
            // A slow rate or a short time never shows as 0.
            return self.format(value);
        }
        let steps = steps_per_unit(row, at, fine);
        let text = |shown: f64, scale: f64, name: &str| {
            let decimals = decimals_of(steps * scale).max(0) as usize;
            format!("{shown:.decimals$} {name}")
        };
        match self.unit {
            Unit::Percent => text(at, 1.0, "%"),
            Unit::Decibels => text(at, 1.0, "dB"),
            Unit::Hertz if at.abs() >= 1e3 => text(at / 1e3, 1e3, "kHz"),
            Unit::Hertz => text(at, 1.0, "Hz"),
            Unit::Seconds if at.abs() < 1.0 => text(at * 1e3, 1e-3, "ms"),
            Unit::Seconds => text(at, 1.0, "s"),
            Unit::Cents => text(at, 1.0, "ct"),
            Unit::Octaves => text(at, 1.0, "oct"),
            Unit::Suffix("ms") => text(at * 1e3, 1e-3, "ms"),
            Unit::Suffix(name) => text(at, 1.0, name),
            // A plain part keeps its stored value.
            Unit::None if row == Snap::Percent => format!("{value:.2}"),
            Unit::None => text(at, 1.0, "").trim_end().to_owned(),
            Unit::Note | Unit::Semitones | Unit::Integer => self.format(value),
        }
    }
}

/// Give the decimals that show each of `steps` steps of a unit: 1 for steps of 0.5.
fn decimals_of(steps: f64) -> i32 {
    (steps.log10() - 1e-9).ceil() as i32
}

#[cfg(test)]
mod tests;
