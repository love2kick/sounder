//! The envelope of a voice: an 8-bit level, a rate counter and a divider for the bent decay.

/// The cycles between two steps for each of the 16 rates.
///
/// Calculated from the attack times of the data sheet: the time × 1 MHz / 256, rounded, + 1.
const PERIODS: [u32; 16] = [
    9, 32, 63, 95, 149, 220, 267, 313, 392, 978, 1954, 3126, 3907, 11_720, 19_532, 31_251,
];

/// The states of the 15-bit rate counter (article in the public domain and a synthesis page).
const COUNTER_STATES: u32 = 1 << 15;

/// The levels from which the decay is slower: 93, 54, 26, 14 and 6 (the same two sources).
///
/// The dividers 1, 2, 4, 16 and 30 are in the patent. The divider 8 follows from the interview
/// with the designer: the clock divides by two at each step.
const SLOWER_FROM: [(u8, u32); 5] = [(6, 30), (14, 16), (26, 8), (54, 4), (93, 2)];

/// The registers of an envelope. Each value is 0 to 15.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Rates {
    pub(crate) attack: u8,
    pub(crate) decay: u8,
    pub(crate) sustain: u8,
    pub(crate) release: u8,
}

/// The part of the envelope that runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Attack,
    /// The way down to the sustain level, and the hold there.
    Decay,
    Release,
}

/// The state of one envelope.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Envelope {
    rates: Rates,
    stage: Stage,
    level: u8,
    /// The cycles since the last match, below [`COUNTER_STATES`].
    counter: u32,
    /// The matches since the last step down.
    matches: u32,
    /// The counter keeps its value when the stage changes, as in the chip.
    fault: bool,
}

impl Envelope {
    /// Make a closed envelope.
    pub(crate) fn new() -> Self {
        Self {
            rates: Rates::default(),
            stage: Stage::Release,
            level: 0,
            counter: 0,
            matches: 0,
            fault: false,
        }
    }

    /// Set the registers.
    pub(crate) fn set_rates(&mut self, rates: Rates) {
        self.rates = rates;
    }

    /// Turn the "Envelope fault" on or off.
    ///
    /// With the fault, a counter that is above a new shorter period runs to its end first. The
    /// next step comes up to 33 ms late.
    pub(crate) fn set_fault(&mut self, fault: bool) {
        self.fault = fault;
    }

    /// Open or close the gate: start the attack or the release from the present level.
    pub(crate) fn set_gate(&mut self, open: bool) {
        self.stage = if open { Stage::Attack } else { Stage::Release };
        if !self.fault {
            self.counter = 0;
            self.matches = 0;
        }
    }

    /// Give the level of the counter, 0 to 255.
    pub(crate) fn level(&self) -> u8 {
        self.level
    }

    /// Tell if the level is 0 and stays there until the gate opens.
    pub(crate) fn is_closed(&self) -> bool {
        self.level == 0 && self.stage != Stage::Attack
    }

    /// Write the level of each cycle through the converter `table`.
    ///
    /// Give the number of cycles until the envelope closed.
    pub(crate) fn render(&mut self, levels: &mut [f32], table: &[f32; 256]) -> usize {
        let mut open = 0;
        let mut at = 0;
        while at < levels.len() {
            let wait = self.cycles_to_match();
            let run = (wait as usize).min(levels.len() - at);
            levels[at..at + run].fill(table[usize::from(self.level)]);
            at += run;
            if !self.is_closed() {
                open = at;
            }
            if run == wait as usize {
                self.counter = 0;
                self.step();
            } else {
                self.counter = (self.counter + run as u32) % COUNTER_STATES;
            }
        }
        open
    }

    /// Move a closed envelope by `cycles`: the same as [`render`](Self::render) without its output.
    pub(crate) fn rest(&mut self, cycles: u32) {
        let wait = self.cycles_to_match();
        self.counter = if cycles < wait {
            (self.counter + cycles) % COUNTER_STATES
        } else {
            (cycles - wait) % self.period()
        };
    }

    /// Give the period of the present stage.
    fn period(&self) -> u32 {
        let rate = match self.stage {
            Stage::Attack => self.rates.attack,
            Stage::Decay => self.rates.decay,
            Stage::Release => self.rates.release,
        };
        PERIODS[usize::from(rate & 15)]
    }

    /// Give the cycles until the counter reaches the period, at least 1.
    fn cycles_to_match(&self) -> u32 {
        let period = self.period();
        if self.counter < period {
            period - self.counter
        } else if self.fault && self.counter > period {
            COUNTER_STATES - self.counter + period
        } else {
            1
        }
    }

    /// Move the level after a match of the counter.
    fn step(&mut self) {
        match self.stage {
            Stage::Attack => {
                self.matches = 0;
                self.level = self.level.saturating_add(1);
                if self.level == u8::MAX {
                    self.stage = Stage::Decay;
                }
            }
            // The designer: the level follows a lower sustain level, but it does not count up.
            Stage::Decay if self.level > self.rates.sustain * 17 => self.step_down(),
            Stage::Release if self.level > 0 => self.step_down(),
            Stage::Decay | Stage::Release => {}
        }
    }

    /// Count a match, and take 1 from the level after enough matches.
    fn step_down(&mut self) {
        let slow = SLOWER_FROM.iter().find(|(from, _)| self.level <= *from);
        self.matches += 1;
        if self.matches >= slow.map_or(1, |(_, divider)| *divider) {
            self.matches = 0;
            self.level -= 1;
        }
    }
}

#[cfg(test)]
mod tests;
