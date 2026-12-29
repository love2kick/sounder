//! The sound engine of MDRC: notes and parameters in, registers of up to eight chips out.
//!
//! The registers change at a control block of [`CONTROL`] frames and at each note. The control
//! blocks have their own count, so the block size of the host does not change the sound. A step of
//! a frame table comes at its exact frame, between the control blocks too.

mod chip_kit;
mod held_keys;
mod live_look;
mod note;
mod player;
mod settings;
mod table_run;

use std::any::Any;

use sounder_dsp::{SmoothedValue, TransportInfo};
use sounder_modkit::Kit;
use sounder_synths::{
    Expression, SynthEngine, VoiceAction, VoiceAllocator, VoiceMode, db_to_gain, set_smoothed,
};

use self::chip_kit::{ChipKit, Inputs};
use self::held_keys::HeldKeys;
use self::live_look::LiveLook;
use self::note::{Note, Start};
use self::player::{Common, Player};
use self::settings::{Mode, Settings};
use self::table_run::TableRun;
use crate::frame_tables::FrameTables;
use crate::params::{PARAM_COUNT, PARAMS, index};
use crate::{Chip, ChipBank, Clock, VOICES, Version, VoiceRegisters};

/// The most chips.
const CHIPS: usize = 8;

/// The frames of a control block.
const CONTROL: u32 = 64;

/// The time of the ramps of the cutoff, the pulse widths and the level in seconds.
const RAMP_SECONDS: f32 = 0.02;

/// The phase between two chips of the unison as a part of a period: the golden ratio. Two chips
/// with the same phase would only be louder.
const UNISON_PHASE: f64 = 0.618;

/// The sound engine of MDRC.
pub struct MdrcEngine {
    sample_rate: f32,
    values: [f32; PARAM_COUNT],
    settings: Settings,
    /// A parameter changed after the last control block.
    changed: bool,
    bank: ChipBank,
    version: Version,
    clock: Clock,
    mode: Mode,
    allocator: VoiceAllocator<CHIPS>,
    players: [Player; CHIPS],
    /// The frame tables of the sound, and their place on each chip.
    tables: Box<FrameTables>,
    runs: [TableRun; CHIPS],
    kit: ChipKit,
    /// The keys for the pitch table.
    held: HeldKeys,
    /// The chip of the newest note: a volume change clicks only there.
    newest: usize,
    cutoff: SmoothedValue,
    widths: [SmoothedValue; VOICES],
    level: SmoothedValue,
    expression: Expression,
    /// The transport at the present frame.
    transport: TransportInfo,
    /// The frames until the next control block.
    control_left: u32,
    look: LiveLook,
}

/// The voice actions of one call of the allocator.
#[derive(Default)]
struct Actions {
    list: [Option<VoiceAction>; 2 * CHIPS],
    count: usize,
}

impl Actions {
    fn push(&mut self, action: VoiceAction) {
        if let Some(slot) = self.list.get_mut(self.count) {
            *slot = Some(action);
            self.count += 1;
        }
    }
}

impl MdrcEngine {
    /// Make the engine for a sample rate in Hz with the default values.
    pub fn new(sample_rate: f32) -> Self {
        let values = PARAMS.map(|p| p.default as f32);
        let ramp = SmoothedValue::ramp_samples_for(RAMP_SECONDS, sample_rate);
        let control_ramp = ramp.div_ceil(CONTROL);
        let mut engine = Self {
            sample_rate,
            values,
            settings: Settings::new(&values),
            changed: true,
            bank: ChipBank::new(CHIPS, Version::Mos6581, f64::from(sample_rate)),
            version: Version::Mos6581,
            clock: Clock::Pal,
            mode: Mode::Poly,
            allocator: VoiceAllocator::new(VoiceMode::Poly, 1),
            players: [Player::new(); CHIPS],
            tables: Box::default(),
            runs: [TableRun::default(); CHIPS],
            kit: ChipKit::new(),
            held: HeldKeys::default(),
            newest: 0,
            cutoff: SmoothedValue::new(values[index::CUTOFF], control_ramp),
            widths: index::OSC
                .map(|osc| SmoothedValue::new(values[osc + index::PULSE_WIDTH], control_ramp)),
            level: SmoothedValue::new(db_to_gain(values[index::LEVEL]), ramp),
            expression: Expression::default(),
            transport: TransportInfo::default(),
            control_left: 0,
            look: LiveLook::new(),
        };
        engine.configure();
        engine
    }

    /// Give the number of chips that make sound.
    pub fn sounding_chips(&self) -> usize {
        let chips = self.bank.chips().iter();
        chips.filter(|chip| !chip.is_silent()).count()
    }

    /// Tell if all chips rest: the synth is silent until the next note.
    pub fn is_resting(&self) -> bool {
        self.bank.chips().iter().all(Chip::is_resting)
    }

    /// Call the allocator and do its actions. `pressed` tells if a new key is the cause.
    fn allocate(
        &mut self,
        pressed: bool,
        call: impl FnOnce(&mut VoiceAllocator<CHIPS>, &mut dyn FnMut(VoiceAction)),
    ) {
        let mut actions = Actions::default();
        call(&mut self.allocator, &mut |action| actions.push(action));
        for action in actions.list.into_iter().flatten() {
            self.act(action, pressed);
        }
    }

    /// Use the voice mode and the number of chips of the parameters.
    fn configure(&mut self) {
        let mode = Settings::mode(self.values[index::VOICE_MODE]);
        if mode != self.mode {
            // The notes end on the oscillators of the old mode.
            self.allocate(false, |allocator, out| {
                allocator.release_all(&mut |a| out(a))
            });
            self.held = HeldKeys::default();
            self.mode = mode;
        }
        let chips = self.values[index::VOICES].round() as usize + 1;
        let (keys, unison, limit) = match mode {
            Mode::Poly => (VoiceMode::Poly, 1, chips),
            Mode::ThreeNotes => (VoiceMode::Poly, 1, VOICES),
            Mode::Mono => (VoiceMode::Legato, 1, CHIPS),
            Mode::Unison => (VoiceMode::Legato, chips, CHIPS),
        };
        self.allocate(false, |allocator, out| {
            allocator.set_voice_limit(limit, &mut |a| out(a));
            allocator.configure(keys, unison, &mut |a| out(a));
        });
    }

    /// Give the chip and the oscillators of a voice of the allocator, or `None` for a voice that
    /// the mode does not use.
    fn place_of(&self, voice: usize) -> Option<(usize, std::ops::Range<usize>)> {
        match self.mode {
            Mode::ThreeNotes if voice < VOICES => Some((0, voice..voice + 1)),
            Mode::ThreeNotes => None,
            Mode::Poly | Mode::Mono | Mode::Unison => Some((voice, 0..VOICES)),
        }
    }

    /// Do one action of the allocator. `pressed` tells if a new key is the cause.
    fn act(&mut self, action: VoiceAction, pressed: bool) {
        match action {
            VoiceAction::Start {
                voice,
                key,
                velocity,
                retrigger,
                unison,
            } => {
                let Some((chip, oscillators)) = self.place_of(voice) else {
                    return;
                };
                let (spread, share) = self.unison_place(unison);
                let glides = !self.is_silent_at(chip, oscillators.clone());
                let start = Start {
                    key,
                    velocity,
                    source: 0,
                    spread,
                    share,
                    retrigger,
                    glides,
                    starts_tables: pressed && self.starts_tables(chip, retrigger),
                };
                self.note_start(chip, oscillators, start);
            }
            VoiceAction::Release { voice } => {
                if let Some((chip, oscillators)) = self.place_of(voice) {
                    let was_idle = self.players[chip].is_idle();
                    for note in &mut self.players[chip].notes[oscillators] {
                        note.release();
                    }
                    if !was_idle && self.players[chip].is_idle() {
                        self.end(chip);
                    }
                    self.write(chip);
                }
            }
        }
    }

    /// Tell if a new key starts the frame tables of a chip.
    fn starts_tables(&self, chip: usize, retrigger: bool) -> bool {
        let with_each_note = self.values[index::TABLE_START] < 0.5;
        // The notes of "Three notes" share the chip.
        let is_first = self.mode != Mode::ThreeNotes || self.players[chip].is_idle();
        with_each_note || (retrigger && is_first)
    }

    /// Start the modulators and the frame tables of a chip for a note that plays now.
    fn begin(&mut self, chip: usize, start: &Start) {
        if start.retrigger {
            let inputs = self.kit_inputs(chip, 0.0);
            self.kit.start(chip, start, &inputs);
        } else {
            self.kit.change_key(chip, start.key);
        }
        if start.starts_tables {
            let (period, knobs) = (self.frame_period(), self.common());
            self.runs[chip].start(&self.tables, period, &knobs);
        }
    }

    /// Tell the modulators and the frame tables of a chip that its last note ended.
    fn end(&mut self, chip: usize) {
        self.kit.release(chip);
        let period = self.frame_period();
        self.runs[chip].release(&self.tables, period);
    }

    /// Give what the Mod kit reads for a chip in a control block of `seconds`.
    fn kit_inputs(&self, chip: usize, seconds: f32) -> Inputs {
        let chip = self.bank.chips().get(chip);
        Inputs {
            envelopes: chip.map_or([0.0; VOICES], Chip::envelope_levels),
            expression: self.expression,
            transport: self.transport,
            seconds,
        }
    }

    /// Give the length of a frame of the frame clock in frames of the audio.
    fn frame_period(&self) -> f64 {
        self.settings.frame.seconds(self.transport.tempo) * f64::from(self.sample_rate)
    }

    /// Give the place (-1 to 1) and the level of a chip in the unison.
    ///
    /// The places go from the middle to both sides, so the first chip has the best tuning.
    fn unison_place(&self, chip: usize) -> (f32, f32) {
        let chips = self.allocator.unison();
        if self.mode != Mode::Unison || chips < 2 {
            return (0.0, 1.0);
        }
        // The steps from the middle: 0, 1, 1, 2, 2 … or 0.5, 0.5, 1.5, 1.5 …
        let steps = if chips % 2 == 1 {
            chip.div_ceil(2) as f32
        } else {
            (chip / 2) as f32 + 0.5
        };
        let side = if chip % 2 == 1 { -1.0 } else { 1.0 };
        let outer = (chips - 1) as f32 / 2.0;
        (side * steps / outer, (chips as f32).sqrt().recip())
    }

    /// Tell if the envelopes of these oscillators are closed.
    fn is_silent_at(&self, chip: usize, mut oscillators: std::ops::Range<usize>) -> bool {
        let chip = self.bank.chips().get(chip);
        chip.is_none_or(|chip| oscillators.all(|osc| chip.is_voice_silent(osc)))
    }

    /// Give a note to these oscillators: now, or after the hard restart.
    fn note_start(&mut self, chip: usize, oscillators: std::ops::Range<usize>, start: Start) {
        self.refresh();
        let delay = self.restart_delay();
        if start.retrigger && delay > 0 {
            for osc in oscillators {
                let start = self.with_source(osc, start);
                self.players[chip].notes[osc].wait_for(start, delay);
            }
            self.write(chip);
            return;
        }
        let mut waits = false;
        if !start.retrigger {
            for note in &mut self.players[chip].notes[oscillators.clone()] {
                waits |= note.change_waiting(start.key);
            }
        }
        if !waits {
            self.begin(chip, &start);
            for osc in oscillators {
                let start = self.with_source(osc, start);
                self.play(chip, osc, start, true);
            }
            self.write(chip);
        }
    }

    /// Give `start` with the settings that oscillator `osc` uses in this mode.
    fn with_source(&self, osc: usize, start: Start) -> Start {
        let source = if self.mode == Mode::ThreeNotes {
            0
        } else {
            osc
        };
        Start { source, ..start }
    }

    /// Give the frames between a key and its note.
    fn restart_delay(&self) -> u32 {
        let frames = f64::from(self.settings.restart_frames);
        let seconds = frames * self.settings.frame.seconds(self.transport.tempo);
        (seconds * f64::from(self.sample_rate)).round() as u32
    }

    /// Start a note on one oscillator. The registers follow at the next [`write`](Self::write).
    /// `at_once` tells that no hard restart came before.
    fn play(&mut self, chip: usize, osc: usize, start: Start, at_once: bool) {
        let rate = self.sample_rate / CONTROL as f32;
        let common = self.common_of(chip);
        let glide = common.settings.glide;
        let player = &mut self.players[chip];
        let note = &mut player.notes[osc];
        if at_once {
            note.play_at_once(start, glide, rate);
        } else {
            note.play(start, glide, rate);
        }
        player.lead = osc;
        self.newest = chip;
        let levels = player.levels(&common);
        let Some(chip_state) = self.bank.chip_mut(chip) else {
            return;
        };
        if !start.retrigger {
            return;
        }
        chip_state.restart_noise(osc);
        if chip_state.is_silent() {
            // Each note on a silent chip is the same. The chips of a unison have other places.
            let part = if self.mode == Mode::Unison {
                (chip as f64 * UNISON_PHASE).fract()
            } else {
                0.0
            };
            chip_state.set_phases((part * f64::from(1 << 24)) as u32);
            if chip_state.is_resting() {
                self.bank.set_levels(chip, levels);
            }
        }
    }

    /// Read the parameters again if one of them changed.
    fn refresh(&mut self) {
        if self.changed {
            self.settings = Settings::new(&self.values);
        }
    }

    /// Give the values of the knobs.
    fn common(&self) -> Common {
        let mut common = Common {
            settings: self.settings,
            clock: self.clock,
            cutoff: self.cutoff.current(),
            widths: self.widths.map(|width| width.current()),
            bend: 0.0,
            vibrato: 0.0,
            level: 1.0,
        };
        common.set_settings(self.settings, &self.expression);
        common
    }

    /// Give the values of a chip: the knobs with the frame tables and the Mod kit.
    fn common_of(&self, chip: usize) -> Common {
        let mut common = self.common();
        let run = &self.runs[chip];
        run.replace_ramps(&self.tables, &mut common);
        self.kit
            .modulate(chip, &self.values, &self.expression, &mut common);
        let held = (self.mode == Mode::Mono).then_some(&self.held);
        run.replace_steps(&self.tables, held, &mut common.settings.oscillators);
        common
    }

    /// Write all registers of a chip.
    fn write(&mut self, chip: usize) {
        let common = self.common_of(chip);
        self.write_with(chip, &common);
    }

    fn write_with(&mut self, chip: usize, common: &Common) {
        let clicks = chip == self.newest;
        let player = &mut self.players[chip];
        let Some(state) = self.bank.chip_mut(chip) else {
            return;
        };
        for osc in 0..VOICES {
            let registers = player.voice(osc, common);
            if player.notes[osc].take_fresh() {
                // The gate closes and opens again, also if the note before still holds.
                state.set_voice(
                    osc,
                    VoiceRegisters {
                        gate: false,
                        ..registers
                    },
                );
            }
            state.set_voice(osc, registers);
        }
        state.set_output(player.output(common, clicks, chip == 0));
        let levels = player.levels(common);
        self.bank.glide_levels(chip, levels);
    }

    /// Do the work of a control block: the ramps, the glides, the vibrato and the registers.
    fn control(&mut self) {
        self.refresh();
        let ramps = [&mut self.cutoff].into_iter().chain(&mut self.widths);
        let moving = ramps.fold(false, |moving, ramp| {
            let moves = ramp.is_moving();
            ramp.next_value();
            moving || moves
        });
        let all = std::mem::take(&mut self.changed) || moving;
        let seconds = CONTROL as f32 / self.sample_rate;
        for chip in 0..CHIPS {
            let busy = !self.is_silent_at(chip, 0..VOICES) || !self.players[chip].is_idle();
            if busy {
                let inputs = self.kit_inputs(chip, seconds);
                self.kit.run(chip, &inputs);
                let common = self.common_of(chip);
                let settings = &common.settings;
                for note in &mut self.players[chip].notes {
                    note.move_on(seconds, settings.vibrato_rate, settings.vibrato_delay);
                }
                self.write_with(chip, &common);
            } else {
                // A chip at rest has the values of the knobs.
                let ended = self.runs[chip].stop() | self.kit.rest(chip);
                if ended || all {
                    self.write(chip);
                }
            }
        }
        self.free_voices();
        self.select_shown_chip();
    }

    /// Tell the allocator which voices are silent after the end of their note.
    fn free_voices(&mut self) {
        for voice in 0..CHIPS {
            if !self.allocator.is_active(voice) {
                continue;
            }
            let ended = self.place_of(voice).is_none_or(|(chip, oscillators)| {
                self.players[chip].notes[oscillators.clone()]
                    .iter()
                    .all(Note::is_idle)
                    && self.is_silent_at(chip, oscillators)
            });
            if ended {
                self.allocator.voice_ended(voice);
            }
        }
    }

    /// Give the frames until the next timer of a note or a frame table, at most `frames`.
    fn frames_to_timer(&self, frames: u32) -> u32 {
        let notes = self.players.iter().flat_map(|player| &player.notes);
        let tables = self.runs.iter().filter_map(TableRun::next_timer);
        notes
            .filter_map(Note::next_timer)
            .chain(tables)
            .fold(frames, u32::min)
    }

    /// Move the timers by `frames`, start or end the notes that are due, and move the frame tables.
    fn run_timers(&mut self, frames: u32) {
        let period = self.frame_period();
        for chip in 0..CHIPS {
            let was_idle = self.players[chip].is_idle();
            // The tables first: a table that starts now has its next step one frame later.
            let mut due = self.runs[chip].pass(frames, &self.tables, period);
            let mut begun = false;
            for osc in 0..VOICES {
                let note = &mut self.players[chip].notes[osc];
                if note.next_timer().is_none() {
                    continue;
                }
                let start = note.run_timers(frames);
                due |= start.is_some() || note.next_timer().is_none();
                if let Some(start) = start {
                    // The three oscillators of a chip have one note, but not in "Three notes".
                    if !begun || self.mode == Mode::ThreeNotes {
                        self.begin(chip, &start);
                        begun = true;
                    }
                    self.play(chip, osc, start, false);
                }
            }
            if !was_idle && self.players[chip].is_idle() {
                self.end(chip);
            }
            if due {
                self.write(chip);
            }
        }
    }

    /// Tell if no chip has an open envelope: a parameter then jumps to its value.
    fn is_silent(&self) -> bool {
        self.bank.chips().iter().all(Chip::is_silent)
    }

    /// Set the parameters that act at once and not at the next control block.
    fn set_chips(&mut self, index: usize, value: f32) {
        let on = value >= 0.5;
        match index {
            index::CHIP => {
                self.version = if on {
                    Version::Mos8580
                } else {
                    Version::Mos6581
                };
                for chip in 0..CHIPS {
                    if let Some(chip) = self.bank.chip_mut(chip) {
                        chip.set_version(self.version);
                    }
                }
            }
            index::CLOCK => {
                self.clock = if on { Clock::Ntsc } else { Clock::Pal };
                self.bank.set_clock(self.clock);
                // The pitch registers of the other clock follow in the same moment.
                self.refresh();
                for chip in 0..CHIPS {
                    self.write(chip);
                }
            }
            index::ENVELOPE_FAULT => {
                for chip in 0..CHIPS {
                    if let Some(chip) = self.bank.chip_mut(chip) {
                        chip.set_envelope_fault(on);
                    }
                }
            }
            _ => {}
        }
    }
}

impl SynthEngine for MdrcEngine {
    fn set_param(&mut self, index: usize, value: f32) {
        let Some(slot) = self.values.get_mut(index) else {
            return;
        };
        if *slot == value {
            // A new graph sets each value again: a ramp must not start again.
            return;
        }
        *slot = value;
        self.changed = true;
        let oscillator = index::OSC
            .iter()
            .position(|osc| index == osc + index::PULSE_WIDTH);
        if let Some(oscillator) = oscillator {
            let silent = self.is_silent();
            set_smoothed(&mut self.widths[oscillator], value, silent);
            return;
        }
        match index {
            index::CUTOFF => {
                let silent = self.is_silent();
                set_smoothed(&mut self.cutoff, value, silent);
            }
            index::LEVEL => {
                let silent = self.is_silent();
                set_smoothed(&mut self.level, db_to_gain(value), silent);
            }
            index::VOICE_MODE | index::VOICES => self.configure(),
            _ => self.set_chips(index, value),
        }
    }

    fn note_on(&mut self, key: u8, velocity: f32) {
        self.held.press(key);
        self.allocate(true, |allocator, out| {
            allocator.note_on(key, velocity, &mut |a| out(a))
        });
    }

    fn note_off(&mut self, key: u8) {
        self.held.lift(key);
        self.allocate(false, |allocator, out| {
            allocator.note_off(key, &mut |a| out(a))
        });
    }

    fn set_release_velocity(&mut self, key: u8, velocity: f32) {
        self.kit.set_release_velocity(key, velocity);
    }

    fn swap_kit(&mut self, kit: &mut Kit) {
        // The chips that rest get the values of the knobs again.
        self.changed |= self.kit.swap(kit);
    }

    fn swap_data(&mut self, data: &mut Box<dyn Any + Send>) {
        let Some(tables) = data.downcast_mut::<FrameTables>() else {
            return;
        };
        if tables.is_empty() && self.tables.is_empty() {
            return;
        }
        std::mem::swap(&mut *self.tables, tables);
        self.refresh();
        let (period, knobs) = (self.frame_period(), self.common());
        for (run, player) in self.runs.iter_mut().zip(&self.players) {
            if !player.is_idle() || run.is_on() {
                run.follow(&self.tables, period, &knobs);
            }
        }
        self.changed = true;
    }

    fn set_expression(&mut self, expression: &Expression) {
        self.expression = *expression;
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32], transport: &TransportInfo) {
        let frames = left.len().min(right.len());
        let mut done = 0;
        while done < frames {
            self.transport = transport.advanced(done as u32);
            if self.control_left == 0 {
                self.control();
                self.control_left = CONTROL;
            }
            let part = self.control_left.min((frames - done) as u32);
            let part = self.frames_to_timer(part);
            let end = done + part as usize;
            let (left, right) = (&mut left[done..end], &mut right[done..end]);
            (self.bank).render_with(left, right, self.look.watched());
            for (left, right) in left.iter_mut().zip(right) {
                let level = self.level.next_value();
                *left *= level;
                *right *= level;
            }
            self.control_left -= part;
            self.transport = transport.advanced(end as u32);
            self.run_timers(part);
            done = end;
        }
    }

    fn watch(&mut self, on: bool) {
        self.set_watched(on);
    }

    fn live_values(&mut self, out: &mut [f32]) {
        self.write_live_values(out);
    }

    fn reset(&mut self) {
        self.bank.reset(self.version);
        let fault = self.values[index::ENVELOPE_FAULT];
        self.set_chips(index::ENVELOPE_FAULT, fault);
        self.allocator.clear();
        self.players = [Player::new(); CHIPS];
        self.runs = [TableRun::default(); CHIPS];
        self.kit.reset();
        self.held = HeldKeys::default();
        for ramp in [&mut self.cutoff, &mut self.level]
            .into_iter()
            .chain(&mut self.widths)
        {
            ramp.set_target_in(ramp.target(), 0);
        }
        self.newest = 0;
        self.control_left = 0;
        self.changed = true;
    }
}

#[cfg(test)]
mod frame_tests;

#[cfg(test)]
mod kit_tests;

#[cfg(test)]
mod tests;
