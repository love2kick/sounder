//! MIDI effects: devices that change the MIDI events of a track before its instrument.
//!
//! Each effect gets the events of one frame and gives new events. Controller
//! values go through without a change. An effect that changes the pitch of a
//! note keeps the new pitch for each input note, so the note end goes to the
//! same pitch also after a parameter change. A bypass change first ends all
//! notes that the effect started ([`MidiChain::set_bypass`]).
//!
//! All code here runs in the audio thread and does not allocate.

use sounder_core::midi::{MidiEvent, NOTE_NAMES, Scale};
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_dsp::rack::{MACROS, SELECTOR};
use sounder_dsp::{ParamInfo, Unit};
use sounder_model::{
    DeviceId, DeviceKind, DeviceModel, MacroMap, MacroTarget, RackModel, Random, Zone,
};

use crate::clip::TransportFrame;
use crate::midi::NoteBuffer;

/// The number of MIDI keys.
const KEYS: usize = 128;

/// The largest number of held notes that the arpeggiator plays.
const ARP_NOTES: usize = 32;

/// The largest number of notes that the note length effect holds at the same time.
const LENGTH_NOTES: usize = 64;

/// The note values of the rate and length steps, in quarter notes.
const RATE_QUARTERS: [f64; 6] = [0.125, 0.25, 1.0 / 6.0, 0.5, 1.0 / 3.0, 1.0];

/// The names of the arpeggiator rates, in the order of [`RATE_QUARTERS`].
const RATE_NAMES: [&str; 6] = ["1/32", "1/16", "1/16 T", "1/8", "1/8 T", "1/4"];

/// The note values of the note length steps, in quarter notes.
const LENGTH_QUARTERS: [f64; 6] = [0.125, 0.25, 0.5, 1.0, 2.0, 4.0];

/// The names of the scales, in the order of [`Scale::ALL`].
const SCALE_NAMES: [&str; 13] = [
    "Major",
    "Minor",
    "Dorian",
    "Phrygian",
    "Lydian",
    "Mixolydian",
    "Locrian",
    "Harmonic minor",
    "Melodic minor",
    "Major pentatonic",
    "Minor pentatonic",
    "Blues",
    "Chromatic",
];

/// The parameters of the arpeggiator.
pub const ARP_PARAMS: [ParamInfo; 6] = [
    ParamInfo::stepped(
        "Style",
        &["Up", "Down", "Up and down", "Random", "As played", "Repeat"],
        0,
    ),
    ParamInfo::stepped("Rate", &RATE_NAMES, 1),
    ParamInfo::linear("Octaves", 1.0, 4.0, 1.0, Unit::Integer),
    ParamInfo::linear("Gate", 0.05, 1.0, 0.5, Unit::Percent),
    ParamInfo::linear("Swing", 0.0, 0.75, 0.0, Unit::Percent),
    ParamInfo::stepped("Retrigger", &["Off", "Note", "Beat"], 0),
];

/// Arpeggiator parameter index: the swing, the delay of each second step as a part of one step.
const ARP_SWING: usize = 4;

/// Arpeggiator parameter index: when the pattern starts again from its first note.
const ARP_RETRIGGER: usize = 5;

/// Retrigger value: each new held note starts the pattern again.
const RETRIGGER_NOTE: usize = 1;

/// Retrigger value: the pattern starts again at each beat (quarter note).
const RETRIGGER_BEAT: usize = 2;

/// The parameters of the chord effect: three intervals in semitones. 0 adds no note.
pub const CHORD_PARAMS: [ParamInfo; 3] = [
    ParamInfo::linear("Shift 1", -24.0, 24.0, 4.0, Unit::Semitones),
    ParamInfo::linear("Shift 2", -24.0, 24.0, 7.0, Unit::Semitones),
    ParamInfo::linear("Shift 3", -24.0, 24.0, 0.0, Unit::Semitones),
];

/// The parameters of the scale effect.
pub const SCALE_PARAMS: [ParamInfo; 2] = [
    ParamInfo::stepped("Root", &NOTE_NAMES, 0),
    ParamInfo::stepped("Scale", &SCALE_NAMES, 0),
];

/// The parameters of the note length effect.
pub const LENGTH_PARAMS: [ParamInfo; 2] = [
    ParamInfo::stepped("Length", &["1/32", "1/16", "1/8", "1/4", "1/2", "1 bar"], 2),
    ParamInfo::linear("Gate", 0.05, 2.0, 1.0, Unit::Percent),
];

/// The parameters of the velocity effect.
pub const VELOCITY_PARAMS: [ParamInfo; 3] = [
    ParamInfo::linear("Out low", 1.0, 127.0, 1.0, Unit::Integer),
    ParamInfo::linear("Out high", 1.0, 127.0, 127.0, Unit::Integer),
    ParamInfo::linear("Random", 0.0, 64.0, 0.0, Unit::Integer),
];

/// The parameters of the random pitch effect.
pub const RANDOM_PARAMS: [ParamInfo; 3] = [
    ParamInfo::linear("Chance", 0.0, 1.0, 0.5, Unit::Percent),
    ParamInfo::linear("Range", 1.0, 24.0, 12.0, Unit::Semitones),
    ParamInfo::stepped("Direction", &["Up", "Down", "Both"], 2),
];

/// Give the parameter list of a MIDI effect kind, or `None` for an audio effect.
pub fn midi_effect_params(kind: DeviceKind) -> Option<&'static [ParamInfo]> {
    Some(match kind {
        DeviceKind::Arpeggiator => &ARP_PARAMS,
        DeviceKind::Chord => &CHORD_PARAMS,
        DeviceKind::Scale => &SCALE_PARAMS,
        DeviceKind::NoteLength => &LENGTH_PARAMS,
        DeviceKind::Velocity => &VELOCITY_PARAMS,
        DeviceKind::Random => &RANDOM_PARAMS,
        _ => return None,
    })
}

/// Give parameter `index` of `params`, or the default of `info` if the list is short.
fn param(params: &[f32], info: &[ParamInfo], index: usize) -> f32 {
    info[index].clamp(params.get(index).copied().unwrap_or(info[index].default))
}

/// Give a note number in the MIDI range, or `None`.
fn shifted(pitch: u8, semitones: i32) -> Option<u8> {
    u8::try_from(i32::from(pitch) + semitones)
        .ok()
        .filter(|p| *p < 128)
}

/// The pitch that each input note got: the input note number is the index.
#[derive(Debug, Clone, Copy)]
struct PitchMemory {
    pitch: [Option<u8>; KEYS],
}

impl Default for PitchMemory {
    fn default() -> Self {
        Self {
            pitch: [None; KEYS],
        }
    }
}

impl PitchMemory {
    /// Start a note with the new pitch `to` for the input note `from`.
    fn note_on(&mut self, from: u8, to: u8, velocity: u8, out: &mut NoteBuffer) {
        self.pitch[usize::from(from)] = Some(to);
        out.note_on(to, velocity);
    }

    /// End the note of the input note `from`. An unknown note ends without a change.
    fn note_off(&mut self, from: u8, out: &mut NoteBuffer) {
        let to = self.pitch[usize::from(from)].take().unwrap_or(from);
        out.note_off(to);
    }

    /// End all notes.
    fn flush(&mut self, out: &mut NoteBuffer) {
        for pitch in self.pitch.iter_mut().filter_map(Option::take) {
            out.note_off(pitch);
        }
    }
}

/// The style index of the note repeat: all held notes play again at each step.
const REPEAT_STYLE: usize = 5;

/// The arpeggiator: plays the held notes one after the other on a grid. The
/// style "Repeat" plays all held notes at each step (note repeat for drum pads).
#[derive(Debug, Clone, Copy)]
struct Arpeggiator {
    /// The held notes in the order of the key presses: pitch and velocity.
    held: [(u8, u8); ARP_NOTES],
    held_len: usize,
    /// The held notes sorted by pitch.
    sorted: [(u8, u8); ARP_NOTES],
    step: usize,
    /// The notes that play and the frames until their end.
    sounding: [u8; ARP_NOTES],
    sounding_len: usize,
    left: f64,
    /// The grid step of the last note while the transport plays.
    grid_index: Option<i64>,
    /// The beat of the last pattern start while the transport plays (retrigger "Beat").
    beat_index: Option<i64>,
    /// Tells if the next step while the transport is stopped is a second (swung) step.
    odd: bool,
    /// The frames until the next note while the transport is stopped.
    countdown: f64,
    random: Random,
}

impl Default for Arpeggiator {
    fn default() -> Self {
        Self {
            held: [(0, 0); ARP_NOTES],
            held_len: 0,
            sorted: [(0, 0); ARP_NOTES],
            step: 0,
            sounding: [0; ARP_NOTES],
            sounding_len: 0,
            left: 0.0,
            grid_index: None,
            beat_index: None,
            odd: false,
            countdown: 0.0,
            random: Random::new(0x5eed),
        }
    }
}

impl Arpeggiator {
    fn process(
        &mut self,
        input: &NoteBuffer,
        out: &mut NoteBuffer,
        params: &[f32],
        frame: &TransportFrame,
    ) {
        let mut first = false;
        let retrigger = param(params, &ARP_PARAMS, ARP_RETRIGGER) as usize;
        for event in input.events() {
            match *event {
                MidiEvent::NoteOn { pitch, velocity } => {
                    first |= self.held_len == 0;
                    if retrigger == RETRIGGER_NOTE {
                        self.step = 0;
                    }
                    self.hold(pitch, velocity);
                }
                MidiEvent::NoteOff { pitch, .. } => self.release(pitch),
                MidiEvent::Control { .. } => out.push(*event),
            }
        }
        if self.held_len == 0 {
            self.flush(out);
            return;
        }
        let rate = param(params, &ARP_PARAMS, 1) as usize;
        let step_ticks = RATE_QUARTERS[rate] * f64::from(TICKS_PER_QUARTER);
        let step_frames = step_ticks * frame.samples_per_tick;
        let swing = f64::from(param(params, &ARP_PARAMS, ARP_SWING));
        let due = if frame.playing {
            let steps = frame.position / step_ticks;
            let mut index = steps.floor() as i64;
            // A second step waits for the swing delay. Until then the first step stays current.
            if index.rem_euclid(2) == 1 && steps - steps.floor() < swing {
                index -= 1;
            }
            let changed = self.grid_index != Some(index);
            self.grid_index = Some(index);
            if retrigger == RETRIGGER_BEAT {
                let beat = (frame.position / f64::from(TICKS_PER_QUARTER)).floor() as i64;
                if changed && self.beat_index != Some(beat) {
                    self.step = 0;
                }
                if changed {
                    self.beat_index = Some(beat);
                }
            }
            changed
        } else {
            self.grid_index = None;
            self.countdown -= 1.0;
            self.countdown <= 0.0
        };
        if self.sounding_len > 0 {
            self.left -= 1.0;
            if self.left <= 0.0 {
                self.end_sounding(out);
            }
        }
        if !(first || due) {
            return;
        }
        self.end_sounding(out);
        // Stopped transport: a first step is longer and a second step shorter by the swing.
        self.countdown = if self.odd {
            step_frames * (1.0 - swing)
        } else {
            step_frames * (1.0 + swing)
        };
        self.odd = !self.odd;
        if param(params, &ARP_PARAMS, 0) as usize == REPEAT_STYLE {
            for &(pitch, velocity) in &self.held[..self.held_len] {
                out.note_on(pitch, velocity);
                self.sounding[self.sounding_len] = pitch;
                self.sounding_len += 1;
            }
        } else {
            let (pitch, velocity) = self.next_note(params);
            out.note_on(pitch, velocity);
            self.sounding[0] = pitch;
            self.sounding_len = 1;
        }
        let gate = f64::from(param(params, &ARP_PARAMS, 3));
        self.left = (step_frames * gate).max(1.0);
    }

    /// End the notes that play.
    fn end_sounding(&mut self, out: &mut NoteBuffer) {
        for &pitch in &self.sounding[..self.sounding_len] {
            out.note_off(pitch);
        }
        self.sounding_len = 0;
    }

    /// Give the note of the next step and count the step.
    fn next_note(&mut self, params: &[f32]) -> (u8, u8) {
        let style = param(params, &ARP_PARAMS, 0) as usize;
        let octaves = param(params, &ARP_PARAMS, 2).round() as usize;
        let count = self.held_len;
        let total = count * octaves;
        let index = match style {
            1 => total - 1 - self.step % total,
            2 if total > 1 => {
                let period = 2 * total - 2;
                let at = self.step % period;
                if at < total { at } else { period - at }
            }
            3 => (self.random.next_f64() * total as f64) as usize % total,
            _ => self.step % total,
        };
        self.step += 1;
        let notes = if style == 4 { &self.held } else { &self.sorted };
        let (pitch, velocity) = notes[index % count];
        let octave = (index / count) as i32 * 12;
        (shifted(pitch, octave).unwrap_or(pitch), velocity)
    }

    fn hold(&mut self, pitch: u8, velocity: u8) {
        self.release(pitch);
        if self.held_len == ARP_NOTES {
            return;
        }
        self.held[self.held_len] = (pitch, velocity);
        self.held_len += 1;
        self.sort();
    }

    fn release(&mut self, pitch: u8) {
        if let Some(index) = self.held[..self.held_len]
            .iter()
            .position(|(p, _)| *p == pitch)
        {
            self.held.copy_within(index + 1..self.held_len, index);
            self.held_len -= 1;
            self.sort();
        }
    }

    fn sort(&mut self) {
        self.sorted = self.held;
        self.sorted[..self.held_len].sort_unstable_by_key(|(pitch, _)| *pitch);
    }

    fn flush(&mut self, out: &mut NoteBuffer) {
        self.end_sounding(out);
        self.step = 0;
        self.grid_index = None;
        self.beat_index = None;
        self.odd = false;
        self.countdown = 0.0;
    }
}

/// The chord effect: adds up to three notes at fixed intervals.
#[derive(Debug, Clone, Copy)]
struct Chord {
    /// The added notes of each input note.
    added: [[Option<u8>; 3]; KEYS],
}

impl Default for Chord {
    fn default() -> Self {
        Self {
            added: [[None; 3]; KEYS],
        }
    }
}

impl Chord {
    fn process(&mut self, input: &NoteBuffer, out: &mut NoteBuffer, params: &[f32]) {
        for (event, offsets) in input.with_offsets() {
            out.set_offsets(offsets);
            match event {
                MidiEvent::NoteOn { pitch, velocity } => {
                    self.end(pitch, out);
                    out.note_on(pitch, velocity);
                    let mut added = [None; 3];
                    for (index, slot) in added.iter_mut().enumerate() {
                        let shift = param(params, &CHORD_PARAMS, index).round() as i32;
                        if shift != 0
                            && let Some(note) = shifted(pitch, shift)
                        {
                            out.note_on(note, velocity);
                            *slot = Some(note);
                        }
                    }
                    self.added[usize::from(pitch)] = added;
                }
                MidiEvent::NoteOff { pitch, .. } => {
                    out.note_off(pitch);
                    self.end(pitch, out);
                }
                MidiEvent::Control { .. } => out.push(event),
            }
        }
    }

    /// End the added notes of the input note `pitch`.
    fn end(&mut self, pitch: u8, out: &mut NoteBuffer) {
        for note in self.added[usize::from(pitch)]
            .iter_mut()
            .filter_map(Option::take)
        {
            out.note_off(note);
        }
    }

    fn flush(&mut self, out: &mut NoteBuffer) {
        for pitch in 0..KEYS as u8 {
            self.end(pitch, out);
        }
    }
}

/// The note length effect: each note ends after a fixed time. The input note ends are ignored.
#[derive(Debug, Clone, Copy)]
struct NoteLength {
    /// The notes that play: pitch and frames until the end.
    notes: [(u8, f64); LENGTH_NOTES],
    len: usize,
}

impl Default for NoteLength {
    fn default() -> Self {
        Self {
            notes: [(0, 0.0); LENGTH_NOTES],
            len: 0,
        }
    }
}

impl NoteLength {
    fn process(
        &mut self,
        input: &NoteBuffer,
        out: &mut NoteBuffer,
        params: &[f32],
        frame: &TransportFrame,
    ) {
        let mut index = 0;
        while index < self.len {
            self.notes[index].1 -= 1.0;
            if self.notes[index].1 <= 0.0 {
                out.note_off(self.notes[index].0);
                self.remove(index);
            } else {
                index += 1;
            }
        }
        let step = param(params, &LENGTH_PARAMS, 0) as usize;
        let gate = f64::from(param(params, &LENGTH_PARAMS, 1));
        let frames =
            LENGTH_QUARTERS[step] * f64::from(TICKS_PER_QUARTER) * frame.samples_per_tick * gate;
        for (event, offsets) in input.with_offsets() {
            out.set_offsets(offsets);
            match event {
                MidiEvent::NoteOn { pitch, velocity } => {
                    if let Some(index) = self.notes[..self.len].iter().position(|n| n.0 == pitch) {
                        out.note_off(pitch);
                        self.remove(index);
                    }
                    if self.len < LENGTH_NOTES {
                        out.note_on(pitch, velocity);
                        self.notes[self.len] = (pitch, frames.max(1.0));
                        self.len += 1;
                    }
                }
                MidiEvent::NoteOff { .. } => {}
                MidiEvent::Control { .. } => out.push(event),
            }
        }
    }

    fn remove(&mut self, index: usize) {
        self.len -= 1;
        self.notes[index] = self.notes[self.len];
    }

    fn flush(&mut self, out: &mut NoteBuffer) {
        for (pitch, _) in &self.notes[..self.len] {
            out.note_off(*pitch);
        }
        self.len = 0;
    }
}

/// One MIDI effect with its state.
#[derive(Debug, Clone, Copy)]
#[expect(
    clippy::large_enum_variant,
    reason = "a chain has few effects, and a copy moves the state on a graph swap without allocation"
)]
enum MidiEffect {
    Arpeggiator(Arpeggiator),
    Chord(Chord),
    Scale(PitchMemory),
    NoteLength(NoteLength),
    Velocity(Random),
    Random(PitchMemory, Random),
}

impl MidiEffect {
    /// Make the effect of a kind, or `None` for an audio effect.
    fn new(kind: DeviceKind, id: DeviceId) -> Option<Self> {
        // Each device gets its own random numbers.
        let random = Random::new(0x9e37_79b9_7f4a_7c15 ^ u64::from(id.0));
        Some(match kind {
            DeviceKind::Arpeggiator => Self::Arpeggiator(Arpeggiator {
                random,
                ..Arpeggiator::default()
            }),
            DeviceKind::Chord => Self::Chord(Chord::default()),
            DeviceKind::Scale => Self::Scale(PitchMemory::default()),
            DeviceKind::NoteLength => Self::NoteLength(NoteLength::default()),
            DeviceKind::Velocity => Self::Velocity(random),
            DeviceKind::Random => Self::Random(PitchMemory::default(), random),
            _ => return None,
        })
    }

    /// Tell if the effect acts also in frames without input events.
    fn is_timed(&self) -> bool {
        matches!(self, Self::Arpeggiator(_) | Self::NoteLength(_))
    }

    fn process(
        &mut self,
        input: &NoteBuffer,
        out: &mut NoteBuffer,
        params: &[f32],
        frame: &TransportFrame,
    ) {
        match self {
            Self::Arpeggiator(arp) => arp.process(input, out, params, frame),
            Self::Chord(chord) => chord.process(input, out, params),
            Self::NoteLength(length) => length.process(input, out, params, frame),
            Self::Scale(memory) => {
                let root = param(params, &SCALE_PARAMS, 0) as u8;
                let scale = Scale::ALL[param(params, &SCALE_PARAMS, 1) as usize];
                for (event, offsets) in input.with_offsets() {
                    out.set_offsets(offsets);
                    match event {
                        MidiEvent::NoteOn { pitch, velocity } => {
                            memory.note_on(pitch, scale.snap(root, pitch), velocity, out);
                        }
                        MidiEvent::NoteOff { pitch, .. } => memory.note_off(pitch, out),
                        MidiEvent::Control { .. } => out.push(event),
                    }
                }
            }
            Self::Velocity(random) => {
                let low = param(params, &VELOCITY_PARAMS, 0);
                let high = param(params, &VELOCITY_PARAMS, 1);
                let spread = param(params, &VELOCITY_PARAMS, 2);
                for (event, offsets) in input.with_offsets() {
                    out.set_offsets(offsets);
                    match event {
                        MidiEvent::NoteOn { pitch, velocity } => {
                            let part = f32::from(velocity.saturating_sub(1)) / 126.0;
                            let noise = (random.next_f64() as f32 * 2.0 - 1.0) * spread;
                            let value = (low + (high - low) * part + noise).round();
                            out.note_on(pitch, value.clamp(1.0, 127.0) as u8);
                        }
                        other => out.push(other),
                    }
                }
            }
            Self::Random(memory, random) => {
                let chance = f64::from(param(params, &RANDOM_PARAMS, 0));
                let range = param(params, &RANDOM_PARAMS, 1).round() as i32;
                let direction = param(params, &RANDOM_PARAMS, 2) as usize;
                for (event, offsets) in input.with_offsets() {
                    out.set_offsets(offsets);
                    match event {
                        MidiEvent::NoteOn { pitch, velocity } => {
                            let mut to = pitch;
                            if random.next_f64() < chance {
                                let amount = 1 + (random.next_f64() * f64::from(range)) as i32;
                                let down = match direction {
                                    0 => false,
                                    1 => true,
                                    _ => random.next_f64() < 0.5,
                                };
                                let shift = if down { -amount } else { amount };
                                to = shifted(pitch, shift).unwrap_or(pitch);
                            }
                            memory.note_on(pitch, to, velocity, out);
                        }
                        MidiEvent::NoteOff { pitch, .. } => memory.note_off(pitch, out),
                        MidiEvent::Control { .. } => out.push(event),
                    }
                }
            }
        }
    }

    /// End all notes that the effect started.
    fn flush(&mut self, out: &mut NoteBuffer) {
        match self {
            Self::Arpeggiator(arp) => {
                arp.flush(out);
                arp.held_len = 0;
            }
            Self::Chord(chord) => chord.flush(out),
            Self::NoteLength(length) => length.flush(out),
            Self::Scale(memory) | Self::Random(memory, _) => memory.flush(out),
            Self::Velocity(_) => {}
        }
    }
}

/// One MIDI effect device of a chain.
struct MidiNode {
    id: DeviceId,
    kind: DeviceKind,
    params: Vec<f32>,
    bypass: bool,
    /// Tells if the effect must end its notes before the next frame (after a bypass change).
    flush: bool,
    processor: MidiProcessor,
}

/// The processing state of a MIDI device: an effect or a MIDI rack.
#[expect(
    clippy::large_enum_variant,
    reason = "the effect state stays inline, as in `MidiEffect`: a graph swap copies it without allocation"
)]
enum MidiProcessor {
    Effect(MidiEffect),
    Rack(Box<MidiRack>),
}

impl MidiProcessor {
    fn is_timed(&self) -> bool {
        match self {
            Self::Effect(effect) => effect.is_timed(),
            // A chain of the rack can have an arpeggiator.
            Self::Rack(_) => true,
        }
    }

    fn process(
        &mut self,
        input: &NoteBuffer,
        out: &mut NoteBuffer,
        params: &[f32],
        frame: &TransportFrame,
    ) {
        match self {
            Self::Effect(effect) => effect.process(input, out, params, frame),
            Self::Rack(rack) => rack.process(input, out, frame),
        }
    }

    fn flush(&mut self, out: &mut NoteBuffer) {
        match self {
            Self::Effect(effect) => effect.flush(out),
            Self::Rack(rack) => rack.flush(out),
        }
    }
}

/// One chain of a MIDI rack.
struct MidiRackChain {
    chain: MidiChain,
    keys: Zone,
    velocities: Zone,
    selector: Zone,
    mute: bool,
    solo: bool,
    /// The pitches that went into the chain and did not end yet, one bit for each pitch.
    held: u128,
    /// The events of one frame for the chain, kept between frames.
    events: NoteBuffer,
}

/// A MIDI rack: parallel chains of MIDI effects.
///
/// A note goes to the chains with the pitch in the key zone, the velocity in
/// the velocity zone and the chain selector in the selector zone. A note end
/// goes to the chains that got the note. The outputs of the chains add up.
pub(crate) struct MidiRack {
    chains: Vec<MidiRackChain>,
    params: [f32; MACROS + 2],
    maps: Vec<MacroMap>,
}

impl MidiRack {
    /// Make the rack of a model. Call this in the UI thread: it allocates.
    fn new(model: &RackModel, params: &[f32]) -> Self {
        let mut values = [0.0; MACROS + 2];
        for (index, value) in values.iter_mut().enumerate() {
            *value = params.get(index).copied().unwrap_or_default();
        }
        Self {
            chains: model
                .chains
                .iter()
                .map(|c| MidiRackChain {
                    chain: MidiChain::new(&c.devices),
                    keys: c.keys,
                    velocities: c.velocities,
                    selector: c.selector,
                    mute: c.mute,
                    solo: c.solo,
                    held: 0,
                    events: NoteBuffer::default(),
                })
                .collect(),
            params: values,
            maps: model.maps.clone(),
        }
    }

    fn process(&mut self, input: &NoteBuffer, out: &mut NoteBuffer, frame: &TransportFrame) {
        let selector = self.params[SELECTOR].round().clamp(0.0, 127.0) as u8;
        let any_solo = self.chains.iter().any(|c| c.solo);
        for chain in &mut self.chains {
            let on = !chain.mute && (!any_solo || chain.solo) && chain.selector.contains(selector);
            let events = &mut chain.events;
            events.clear();
            for (event, offsets) in input.with_offsets() {
                events.set_offsets(offsets);
                match event {
                    MidiEvent::NoteOn { pitch, velocity } => {
                        if on && chain.keys.contains(pitch) && chain.velocities.contains(velocity) {
                            chain.held |= 1 << (pitch & 0x7f);
                            events.push(event);
                        }
                    }
                    MidiEvent::NoteOff { pitch, .. } => {
                        let bit = 1u128 << (pitch & 0x7f);
                        if chain.held & bit != 0 {
                            chain.held &= !bit;
                            events.push(event);
                        }
                    }
                    MidiEvent::Control { .. } => events.push(event),
                }
            }
            chain.chain.process(&mut chain.events, frame);
            for (event, offsets) in chain.events.with_offsets() {
                out.set_offsets(offsets);
                out.push(event);
            }
        }
    }

    fn flush(&mut self, out: &mut NoteBuffer) {
        for chain in &mut self.chains {
            for node in &mut chain.chain.nodes {
                node.processor.flush(out);
            }
            for pitch in 0..128u8 {
                if chain.held & (1 << pitch) != 0 {
                    out.note_off(pitch);
                }
            }
            chain.held = 0;
        }
    }

    /// Set a rack parameter: a macro sets its mapped parameters.
    fn set_param(&mut self, index: usize, value: f32) {
        if let Some(stored) = self.params.get_mut(index) {
            *stored = value;
        }
        if index < MACROS {
            for map in &self.maps {
                if map.index == index
                    && let MacroTarget::Device(id, param) = map.target
                {
                    let value = map.value(value);
                    for chain in &mut self.chains {
                        if chain.chain.set_param(id, param, value) {
                            break;
                        }
                    }
                }
            }
        }
    }
}

/// The MIDI effects of a track, in signal order.
#[derive(Default)]
pub(crate) struct MidiChain {
    nodes: Vec<MidiNode>,
    /// The output of one effect, kept between frames: a new buffer each frame
    /// would fill its whole event array.
    scratch: NoteBuffer,
}

impl MidiChain {
    /// Make the chain of the MIDI effects in `models`. Other devices are not in it.
    /// Call this in the UI thread: it allocates.
    pub(crate) fn new(models: &[DeviceModel]) -> Self {
        let nodes = models
            .iter()
            .filter_map(|model| {
                let processor = match (&model.rack, model.kind) {
                    (Some(rack), DeviceKind::MidiRack) => {
                        MidiProcessor::Rack(Box::new(MidiRack::new(rack, &model.params)))
                    }
                    _ => MidiProcessor::Effect(MidiEffect::new(model.kind, model.id)?),
                };
                Some(MidiNode {
                    id: model.id,
                    kind: model.kind,
                    params: model.params.clone(),
                    bypass: model.bypass,
                    flush: false,
                    processor,
                })
            })
            .collect();
        Self {
            nodes,
            scratch: NoteBuffer::default(),
        }
    }

    /// Tell if the chain has no effects.
    pub(crate) fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Process the events of one frame in place.
    pub(crate) fn process(&mut self, events: &mut NoteBuffer, frame: &TransportFrame) {
        let Self { nodes, scratch } = self;
        for node in nodes {
            let out = &mut *scratch;
            out.clear();
            if node.flush {
                node.flush = false;
                node.processor.flush(out);
            }
            if node.bypass {
                for (event, offsets) in events.with_offsets() {
                    out.set_offsets(offsets);
                    out.push(event);
                }
            } else if !events.is_empty() || node.processor.is_timed() {
                node.processor.process(events, out, &node.params, frame);
            } else if out.is_empty() {
                continue;
            }
            std::mem::swap(events, out);
        }
    }

    /// Change a parameter. Give `false` if the chain does not have the device.
    ///
    /// Also finds the devices in the MIDI racks of the chain.
    pub(crate) fn set_param(&mut self, device: DeviceId, index: usize, value: f32) -> bool {
        for node in &mut self.nodes {
            if node.id == device {
                if let Some(stored) = node.params.get_mut(index) {
                    *stored = value;
                }
                if let MidiProcessor::Rack(rack) = &mut node.processor {
                    rack.set_param(index, value);
                }
                return true;
            }
            if let MidiProcessor::Rack(rack) = &mut node.processor
                && rack
                    .chains
                    .iter_mut()
                    .any(|c| c.chain.set_param(device, index, value))
            {
                return true;
            }
        }
        false
    }

    /// Turn the bypass of a device on or off. Give `false` if the chain does not have the device.
    pub(crate) fn set_bypass(&mut self, device: DeviceId, bypass: bool) -> bool {
        for node in &mut self.nodes {
            if node.id == device {
                if node.bypass != bypass {
                    node.bypass = bypass;
                    node.flush = true;
                }
                return true;
            }
            if let MidiProcessor::Rack(rack) = &mut node.processor
                && rack
                    .chains
                    .iter_mut()
                    .any(|c| c.chain.set_bypass(device, bypass))
            {
                return true;
            }
        }
        false
    }

    /// Tell if the chain has the device, also in a MIDI rack.
    pub(crate) fn has_device(&self, device: DeviceId) -> bool {
        self.nodes.iter().any(|n| {
            n.id == device
                || matches!(&n.processor, MidiProcessor::Rack(rack)
                    if rack.chains.iter().any(|c| c.chain.has_device(device)))
        })
    }

    /// Continue the state of the effects of `old` with the same ID and kind.
    /// Give `false` if `old` has an effect that this chain does not have:
    /// then notes that it started can hang, and the caller ends all notes.
    pub(crate) fn take_state_from(&mut self, old: &MidiChain) -> bool {
        let mut kept = true;
        for previous in &old.nodes {
            match self
                .nodes
                .iter_mut()
                .find(|n| n.id == previous.id && n.kind == previous.kind)
            {
                Some(node) => {
                    match (&mut node.processor, &previous.processor) {
                        (MidiProcessor::Effect(effect), MidiProcessor::Effect(old)) => {
                            *effect = *old;
                        }
                        (MidiProcessor::Rack(rack), MidiProcessor::Rack(old)) => {
                            for (chain, old_chain) in rack.chains.iter_mut().zip(&old.chains) {
                                kept &= chain.chain.take_state_from(&old_chain.chain);
                                chain.held = old_chain.held;
                            }
                            kept &= rack.chains.len() >= old.chains.len();
                        }
                        _ => kept = false,
                    }
                    node.flush = previous.flush || node.bypass != previous.bypass;
                }
                None => kept = false,
            }
        }
        kept
    }
}

#[cfg(test)]
mod tests {
    use sounder_core::midi::ControlKind;

    use super::*;

    /// At 48 kHz and 120 BPM, one tick is 25 frames.
    fn frame(position: f64, playing: bool) -> TransportFrame {
        TransportFrame {
            playing,
            position,
            generation: 0,
            samples_per_tick: 25.0,
            loop_start: None,
            read_ahead: 0.0,
            tempo_generation: 0,
        }
    }

    fn device(kind: DeviceKind, params: &[f32]) -> DeviceModel {
        DeviceModel {
            modulation: Vec::new(),
            sidechain: None,
            id: DeviceId(1),
            kind,
            params: params.to_vec(),
            bypass: false,
            plugin: None,
            rack: None,
            impulse: None,
            patch: None,
        }
    }

    fn on(pitch: u8, velocity: u8) -> MidiEvent {
        MidiEvent::NoteOn { pitch, velocity }
    }

    fn off(pitch: u8) -> MidiEvent {
        MidiEvent::note_off(pitch)
    }

    fn buffer(events: &[MidiEvent]) -> NoteBuffer {
        let mut buffer = NoteBuffer::default();
        for event in events {
            buffer.push(*event);
        }
        buffer
    }

    /// Run the chain for `frames` frames from tick 0 with the transport playing.
    /// The input events go in at their frames. Give each output event with its frame.
    fn run(
        chain: &mut MidiChain,
        input: &[(usize, MidiEvent)],
        frames: usize,
    ) -> Vec<(usize, MidiEvent)> {
        let mut result = Vec::new();
        for n in 0..frames {
            let events: Vec<MidiEvent> = input
                .iter()
                .filter(|(at, _)| *at == n)
                .map(|(_, e)| *e)
                .collect();
            let mut buffer = buffer(&events);
            chain.process(&mut buffer, &frame(n as f64 / 25.0, true));
            result.extend(buffer.events().iter().map(|e| (n, *e)));
        }
        result
    }

    #[test]
    fn scale_names_follow_scale_order() {
        for (scale, name) in Scale::ALL.iter().zip(SCALE_NAMES) {
            assert_eq!(scale.name(), name);
        }
        for kind in DeviceKind::MIDI_EFFECTS {
            assert!(midi_effect_params(kind).is_some());
        }
        assert!(midi_effect_params(DeviceKind::Eq).is_none());
    }

    #[test]
    fn chord_adds_notes_and_ends_them_after_a_change() {
        let mut chain = MidiChain::new(&[device(DeviceKind::Chord, &[4.0, 7.0, 0.0])]);
        let mut events = buffer(&[on(60, 90)]);
        chain.process(&mut events, &frame(0.0, true));
        assert_eq!(events.events(), [on(60, 90), on(64, 90), on(67, 90)]);
        // A new interval does not change the end of the notes that play.
        chain.set_param(DeviceId(1), 0, 3.0);
        let mut events = buffer(&[off(60)]);
        chain.process(&mut events, &frame(1.0, true));
        assert_eq!(events.events(), [off(60), off(64), off(67)]);
    }

    #[test]
    fn scale_snaps_notes_and_keeps_controls() {
        // D minor: F# goes down to F.
        let mut chain = MidiChain::new(&[device(DeviceKind::Scale, &[2.0, 1.0])]);
        let bend = MidiEvent::Control {
            kind: ControlKind::PitchBend,
            value: 100,
        };
        let mut events = buffer(&[on(66, 80), bend]);
        chain.process(&mut events, &frame(0.0, false));
        assert_eq!(events.events(), [on(65, 80), bend]);
        let mut events = buffer(&[off(66)]);
        chain.process(&mut events, &frame(0.0, false));
        assert_eq!(events.events(), [off(65)]);
    }

    #[test]
    fn arpeggiator_plays_held_notes_on_the_grid() {
        // Up, 1/16 (240 ticks = 6000 frames), one octave, gate 50 %.
        let mut chain = MidiChain::new(&[device(DeviceKind::Arpeggiator, &[0.0, 1.0, 1.0, 0.5])]);
        let input = [
            (0, on(64, 100)),
            (0, on(60, 90)),
            (20_000, off(60)),
            (20_000, off(64)),
        ];
        let events = run(&mut chain, &input, 26_000);
        assert_eq!(
            events,
            [
                (0, on(60, 90)),
                (3_000, off(60)),
                (6_000, on(64, 100)),
                (9_000, off(64)),
                (12_000, on(60, 90)),
                (15_000, off(60)),
                (18_000, on(64, 100)),
                (20_000, off(64)),
            ]
        );
    }

    #[test]
    fn repeat_style_plays_all_held_notes_at_each_step() {
        // Repeat, 1/16 (6000 frames), gate 50 %: two pads repeat together.
        let mut chain = MidiChain::new(&[device(DeviceKind::Arpeggiator, &[5.0, 1.0, 1.0, 0.5])]);
        let input = [
            (0, on(36, 100)),
            (0, on(38, 90)),
            (8_000, off(36)),
            (8_000, off(38)),
        ];
        let events = run(&mut chain, &input, 10_000);
        assert_eq!(
            events,
            [
                (0, on(36, 100)),
                (0, on(38, 90)),
                (3_000, off(36)),
                (3_000, off(38)),
                (6_000, on(36, 100)),
                (6_000, on(38, 90)),
                (8_000, off(36)),
                (8_000, off(38)),
            ]
        );
    }

    #[test]
    fn note_length_ends_notes_after_fixed_time() {
        // 1/8 = 480 ticks = 12000 frames. The input end is ignored.
        let mut chain = MidiChain::new(&[device(DeviceKind::NoteLength, &[2.0])]);
        let events = run(&mut chain, &[(0, on(60, 100)), (10, off(60))], 13_000);
        assert_eq!(events, [(0, on(60, 100)), (12_000, off(60))]);
    }

    #[test]
    fn note_length_gate_scales_the_length() {
        // 1/8 at gate 50 % = 6000 frames.
        let mut chain = MidiChain::new(&[device(DeviceKind::NoteLength, &[2.0, 0.5])]);
        let events = run(&mut chain, &[(0, on(60, 100))], 13_000);
        assert_eq!(events, [(0, on(60, 100)), (6_000, off(60))]);
    }

    #[test]
    fn arpeggiator_swing_delays_each_second_step() {
        // 1/16 = 6000 frames, swing 50 %: the second step starts 3000 frames late.
        let params = [0.0, 1.0, 1.0, 0.25, 0.5, 0.0];
        let mut chain = MidiChain::new(&[device(DeviceKind::Arpeggiator, &params)]);
        let events = run(&mut chain, &[(0, on(60, 90)), (0, on(64, 90))], 13_000);
        let starts: Vec<usize> = events
            .iter()
            .filter(|(_, e)| matches!(e, MidiEvent::NoteOn { .. }))
            .map(|(n, _)| *n)
            .collect();
        assert_eq!(starts, [0, 9_000, 12_000]);
    }

    #[test]
    fn arpeggiator_retrigger_on_note_starts_the_pattern_again() {
        // Up, 1/16, retrigger "Note": a new note at the third step plays the lowest note.
        let params = [0.0, 1.0, 1.0, 0.5, 0.0, 1.0];
        let mut chain = MidiChain::new(&[device(DeviceKind::Arpeggiator, &params)]);
        let input = [(0, on(60, 90)), (0, on(64, 90)), (12_000, on(67, 90))];
        let events = run(&mut chain, &input, 13_000);
        let pitches: Vec<u8> = events
            .iter()
            .filter_map(|(_, e)| match e {
                MidiEvent::NoteOn { pitch, .. } => Some(*pitch),
                _ => None,
            })
            .collect();
        assert_eq!(pitches, [60, 64, 60]);
    }

    #[test]
    fn arpeggiator_swing_while_stopped_alternates_step_lengths() {
        let params = [0.0, 1.0, 1.0, 0.25, 0.5, 0.0];
        let mut chain = MidiChain::new(&[device(DeviceKind::Arpeggiator, &params)]);
        let mut starts = Vec::new();
        for n in 0..19_000 {
            let mut buffer = if n == 0 {
                buffer(&[on(60, 90)])
            } else {
                NoteBuffer::default()
            };
            chain.process(&mut buffer, &frame(0.0, false));
            if buffer
                .events()
                .iter()
                .any(|e| matches!(e, MidiEvent::NoteOn { .. }))
            {
                starts.push(n);
            }
        }
        assert_eq!(starts, [0, 9_000, 12_000]);
    }

    #[test]
    fn velocity_maps_into_range() {
        let mut chain = MidiChain::new(&[device(DeviceKind::Velocity, &[64.0, 127.0, 0.0])]);
        let mut events = buffer(&[on(60, 1), on(61, 127)]);
        chain.process(&mut events, &frame(0.0, false));
        assert_eq!(events.events(), [on(60, 64), on(61, 127)]);
    }

    #[test]
    fn random_keeps_note_ends_with_their_starts() {
        let mut chain = MidiChain::new(&[device(DeviceKind::Random, &[1.0, 12.0, 0.0])]);
        for pitch in 40..80 {
            let mut events = buffer(&[on(pitch, 100)]);
            chain.process(&mut events, &frame(0.0, false));
            let MidiEvent::NoteOn { pitch: to, .. } = events.events()[0] else {
                panic!("a note start");
            };
            assert!(to > pitch && to <= pitch + 12, "up by 1 to 12");
            let mut events = buffer(&[off(pitch)]);
            chain.process(&mut events, &frame(0.0, false));
            assert_eq!(events.events(), [off(to)]);
        }
    }

    #[test]
    fn bypass_change_ends_effect_notes() {
        let mut chain = MidiChain::new(&[device(DeviceKind::Chord, &[12.0, 0.0, 0.0])]);
        let mut events = buffer(&[on(60, 100)]);
        chain.process(&mut events, &frame(0.0, false));
        chain.set_bypass(DeviceId(1), true);
        let mut events = NoteBuffer::default();
        chain.process(&mut events, &frame(0.0, false));
        assert_eq!(events.events(), [off(72)]);
        let mut events = buffer(&[off(60)]);
        chain.process(&mut events, &frame(0.0, false));
        assert_eq!(
            events.events(),
            [off(60)],
            "the bypassed effect passes the end"
        );
    }
}
