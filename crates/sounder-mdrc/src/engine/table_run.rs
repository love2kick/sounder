//! The frame tables while a chip plays: the place in each table and the values of its steps.

use super::held_keys::HeldKeys;
use super::player::Common;
use super::settings::OscSettings;
use crate::frame_tables::{
    FrameTables, PitchStep, RampChange, RampStep, Table, TableStep, WaveStep,
};
use crate::{VOICES, Waves};

/// The highest value of the pulse width and of the cutoff.
const HIGHEST_WIDTH: u16 = 4_095;
const HIGHEST_CUTOFF: u16 = 2_047;

/// The place in one table.
#[derive(Clone, Copy, Debug, Default)]
struct Cursor {
    /// The table plays or holds its last step. Otherwise it changes nothing.
    on: bool,
    step: u8,
    /// The moves until the next step, 0 while the step holds.
    moves: u8,
    /// The frames until the next move, with their fraction. Each move is the length of its frames
    /// later than the one before, so the rounding does not add up.
    due: f64,
    released: bool,
}

impl Cursor {
    /// Go to `step` of `table`. The next move comes after `period` frames for each frame of the
    /// frame clock.
    fn enter<T: TableStep>(&mut self, table: &Table<T>, step: u8) {
        self.step = step;
        self.moves = table
            .steps()
            .get(usize::from(step))
            .map_or(0, |s| s.moves());
    }

    /// Start `table`. Give its first step, or `None` for a table that is off.
    fn start<T: TableStep>(&mut self, table: &Table<T>, period: f64) -> Option<T> {
        *self = Self {
            on: !table.is_empty(),
            due: span(table, period),
            ..Self::default()
        };
        self.enter(table, 0);
        self.current(table)
    }

    /// Give the step that plays.
    fn current<T: TableStep>(&self, table: &Table<T>) -> Option<T> {
        let step = table.steps().get(usize::from(self.step));
        step.copied().filter(|_| self.on)
    }

    /// Give the frames until the next move, or `None` without one.
    fn next_move(&self) -> Option<u32> {
        (self.on && self.moves > 0).then(|| (self.due.round() as u32).max(1))
    }

    /// Move by `frames`, at most [`next_move`](Self::next_move). Give the step whose move comes now.
    fn pass<T: TableStep>(&mut self, frames: u32, table: &Table<T>, period: f64) -> Option<T> {
        let next = self.next_move()?;
        self.due -= f64::from(frames);
        if frames < next {
            return None;
        }
        self.due += span(table, period);
        if self.moves > 1 {
            self.moves -= 1;
        } else if let Some(step) = table.after(self.step, self.released) {
            self.enter(table, step);
        } else {
            self.moves = 0;
            return None;
        }
        self.current(table)
    }

    /// Tell the table that the note ended. Give the release step if the table has one.
    fn release<T: TableStep>(&mut self, table: &Table<T>, period: f64) -> Option<T> {
        if !self.on || std::mem::replace(&mut self.released, true) {
            return None;
        }
        let step = table.settings().release?;
        self.due = span(table, period);
        self.enter(table, step);
        self.current(table)
    }

    /// Go on in a table that changed. Give the step that plays if the values must follow it: a
    /// table that was off starts, and a step that sets a value sets the new one.
    fn follow<T: TableStep>(&mut self, table: &Table<T>, period: f64) -> Option<T> {
        if !self.on || usize::from(self.step) >= table.steps().len() {
            let released = self.released;
            let first = self.start(table, period);
            self.released = released;
            return first;
        }
        if self.moves == 0 {
            // The step can have a next step now.
            self.due = span(table, period);
        }
        let step = self.current(table)?;
        self.moves = self.moves.clamp(1, step.moves());
        Some(step)
    }
}

/// Give the frames of one move of `table`.
fn span<T: TableStep>(table: &Table<T>, period: f64) -> f64 {
    (period * f64::from(table.settings().speed)).max(1.0)
}

/// The value of a pulse or cutoff table.
#[derive(Clone, Copy, Debug, Default)]
struct Ramp(u16);

impl Ramp {
    /// Do a move of `step`. Give `true` if there is one.
    fn go<const TOP: u16>(&mut self, step: Option<RampStep<TOP>>) -> bool {
        if let Some(step) = step {
            self.0 = step.moved(self.0);
        }
        step.is_some()
    }

    /// Take the value that `step` sets. A step that adds changes nothing.
    fn set<const TOP: u16>(&mut self, step: Option<RampStep<TOP>>) {
        if let Some(step) = step.filter(|step| matches!(step.change, RampChange::Set(_))) {
            self.0 = step.moved(self.0);
        }
    }
}

/// The frame tables of one chip.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct TableRun {
    wave: Cursor,
    pitch: Cursor,
    pulse: Cursor,
    cutoff: Cursor,
    width: Ramp,
    register: Ramp,
}

impl TableRun {
    /// Start all tables with a note. `period` is the length of a frame of the frame clock in
    /// frames. The values of `knobs` are the start of a table that adds.
    pub(super) fn start(&mut self, tables: &FrameTables, period: f64, knobs: &Common) {
        self.wave.start(&tables.wave, period);
        self.pitch.start(&tables.pitch, period);
        self.take_knobs(tables, knobs);
        self.width.go(self.pulse.start(&tables.pulse, period));
        self.register.go(self.cutoff.start(&tables.cutoff, period));
    }

    /// Set the values to the knobs. The pulse table takes the knob of its first oscillator.
    fn take_knobs(&mut self, tables: &FrameTables, knobs: &Common) {
        let osc = (0..VOICES).find(|osc| tables.pulse.has_oscillator(*osc));
        self.width.0 = part_of(HIGHEST_WIDTH, knobs.widths[osc.unwrap_or(0)]);
        self.register.0 = part_of(HIGHEST_CUTOFF, knobs.cutoff);
    }

    /// Stop all tables. Give `true` if one was on.
    pub(super) fn stop(&mut self) -> bool {
        let was_on = self.is_on();
        *self = Self::default();
        was_on
    }

    /// Tell if a table is on.
    pub(super) fn is_on(&self) -> bool {
        self.wave.on || self.pitch.on || self.pulse.on || self.cutoff.on
    }

    /// Give the steps of the wave, pitch, pulse and cutoff table that play or hold.
    pub(super) fn steps(&self) -> [Option<u8>; 4] {
        [self.wave, self.pitch, self.pulse, self.cutoff]
            .map(|cursor| cursor.on.then_some(cursor.step))
    }

    /// The frames until the next move of a table, or `None` without one.
    pub(super) fn next_timer(&self) -> Option<u32> {
        [self.wave, self.pitch, self.pulse, self.cutoff]
            .iter()
            .filter_map(Cursor::next_move)
            .min()
    }

    /// Move by `frames`, at most [`next_timer`](Self::next_timer). Give `true` if a table moved.
    pub(super) fn pass(&mut self, frames: u32, tables: &FrameTables, period: f64) -> bool {
        let wave = self.wave.pass(frames, &tables.wave, period).is_some();
        let pitch = self.pitch.pass(frames, &tables.pitch, period).is_some();
        let pulse = self.pulse.pass(frames, &tables.pulse, period);
        let cutoff = self.cutoff.pass(frames, &tables.cutoff, period);
        self.width.go(pulse) | self.register.go(cutoff) | wave | pitch
    }

    /// End the note: each table with a release step goes there at once.
    pub(super) fn release(&mut self, tables: &FrameTables, period: f64) {
        self.wave.release(&tables.wave, period);
        self.pitch.release(&tables.pitch, period);
        self.width.go(self.pulse.release(&tables.pulse, period));
        self.register
            .go(self.cutoff.release(&tables.cutoff, period));
    }

    /// Go on with changed tables: a note that sounds keeps its place.
    pub(super) fn follow(&mut self, tables: &FrameTables, period: f64, knobs: &Common) {
        let (pulse_was_on, cutoff_was_on) = (self.pulse.on, self.cutoff.on);
        let (width, register) = (self.width, self.register);
        self.take_knobs(tables, knobs);
        self.wave.follow(&tables.wave, period);
        self.pitch.follow(&tables.pitch, period);
        let pulse = self.pulse.follow(&tables.pulse, period);
        if pulse_was_on {
            self.width = width;
            self.width.set(pulse);
        } else {
            self.width.go(pulse);
        }
        let cutoff = self.cutoff.follow(&tables.cutoff, period);
        if cutoff_was_on {
            self.register = register;
            self.register.set(cutoff);
        } else {
            self.register.go(cutoff);
        }
    }

    /// Put the pulse width and the cutoff of the tables in place of the knobs.
    pub(super) fn replace_ramps(&self, tables: &FrameTables, common: &mut Common) {
        if self.pulse.on {
            for (osc, width) in common.widths.iter_mut().enumerate() {
                if tables.pulse.has_oscillator(osc) {
                    *width = f32::from(self.width.0) / f32::from(HIGHEST_WIDTH);
                }
            }
        }
        if self.cutoff.on {
            common.cutoff = f32::from(self.register.0) / f32::from(HIGHEST_CUTOFF);
        }
    }

    /// Put the waves and the pitches of the tables into the settings of the oscillators. `held` are
    /// the keys for the steps `k1` to `k8`.
    pub(super) fn replace_steps(
        &self,
        tables: &FrameTables,
        held: Option<&HeldKeys>,
        oscillators: &mut [OscSettings; VOICES],
    ) {
        let wave = self.wave.current(&tables.wave);
        let pitch = self.pitch.current(&tables.pitch);
        for (osc, settings) in oscillators.iter_mut().enumerate() {
            if let Some(step) = wave.filter(|_| tables.wave.has_oscillator(osc)) {
                set_wave(settings, step);
            }
            match pitch.filter(|_| tables.pitch.has_oscillator(osc)) {
                Some(PitchStep::Offset(semitones)) => settings.semitones += f32::from(semitones),
                Some(PitchStep::Key(key)) => settings.fixed_key = Some(f32::from(key)),
                Some(PitchStep::Held(place)) => {
                    let key = held.and_then(|held| held.key(usize::from(place)));
                    settings.fixed_key = key.map(f32::from).or(settings.fixed_key);
                }
                None => {}
            }
        }
    }
}

/// Give the register value of a knob from 0 to 1.
fn part_of(highest: u16, part: f32) -> u16 {
    (part * f32::from(highest)).round() as u16
}

/// Use a step of the wave table: its waves come with their own switches, and a step without waves
/// adds its switches to the knobs.
fn set_wave(settings: &mut OscSettings, step: WaveStep) {
    if let Some(waves) = step.waves {
        settings.waves = waves;
        settings.ring = false;
        settings.sync = false;
    }
    settings.ring |= step.ring;
    settings.sync |= step.sync;
    settings.test = step.test;
    // A step without a wave is a rest in the note: the envelope goes on.
    settings.sounds |= settings.waves != Waves::OFF || step.waves.is_some();
}
