//! The table of the parameters.

use super::fx::{DIST_MODES, FX_FILTER_TYPES, FX_NAMES};
use super::insert::INSERT_TYPES;
use super::noise::NAMES as NOISE_TYPES;
use super::params::{
    FILTER2_TYPES, LFO_MODES, OCTAVES, OFF_ON, PARAM_COUNT, SUB_WAVES, TABLE_NAMES, UNISON_STEPS,
    VOICE_MODES, WAVES,
};
use super::targets::{
    SOURCE_NAMES, SRC_AFTERTOUCH, SRC_NOTE_PRESSURE, SRC_NOTE_SLIDE, TARGET_NAMES,
};
use super::warp::{WARP_NAMES, WARP_SOURCES};
use crate::effects::echo;
use crate::filter::FILTER_TYPES;
use crate::lfo;
use crate::lfo::LfoShape;
use crate::param::{ParamInfo, Unit};

pub(super) const fn osc(name: &'static str) -> ParamInfo {
    ParamInfo::stepped(name, WAVES, 0)
}

const fn env_time(name: &'static str, default: f32, group: &'static str) -> ParamInfo {
    ParamInfo::log(name, 0.001, 10.0, default, Unit::Seconds).in_group(group)
}

const fn part(name: &'static str, default: f32, group: &'static str) -> ParamInfo {
    ParamInfo::linear(name, 0.0, 1.0, default, Unit::Percent).in_group(group)
}

pub(super) const fn source(name: &'static str, default: u8) -> ParamInfo {
    ParamInfo::stepped(name, SOURCE_NAMES, default).in_group("Matrix")
}

pub(super) const fn target(name: &'static str, default: u8) -> ParamInfo {
    ParamInfo::stepped(name, TARGET_NAMES, default).in_group("Matrix")
}

const fn warp_mode(name: &'static str, group: &'static str) -> ParamInfo {
    ParamInfo::stepped(name, &WARP_NAMES, 0).in_group(group)
}

const fn insert_type(name: &'static str, group: &'static str) -> ParamInfo {
    ParamInfo::stepped(name, &INSERT_TYPES, 0).in_group(group)
}

const fn insert_freq(name: &'static str, group: &'static str) -> ParamInfo {
    ParamInfo::log(name, 20.0, 20_000.0, 261.63, Unit::Hertz).in_group(group)
}

const fn insert_feedback(name: &'static str, group: &'static str) -> ParamInfo {
    ParamInfo::linear(name, -1.0, 1.0, 0.5, Unit::Percent).in_group(group)
}

const fn fx_slot(name: &'static str, default: u8) -> ParamInfo {
    ParamInfo::stepped(name, &FX_NAMES, default).in_group("FX chain")
}

const fn slot_on(name: &'static str) -> ParamInfo {
    ParamInfo::stepped(name, OFF_ON, 1).in_group("Matrix")
}

pub(super) const fn amount(name: &'static str, default: f32) -> ParamInfo {
    ParamInfo::linear(name, -1.0, 1.0, default, Unit::Percent).in_group("Matrix")
}

/// The target step of the cutoff of filter 1.
pub(super) const TARGET_FILTER1_CUTOFF: u8 = 23;

/// The parameters of the synth, in index order.
pub static PARAMS: [ParamInfo; PARAM_COUNT] = [
    // Oscillator 1.
    osc("Osc 1 wave").in_group("Osc 1"),
    ParamInfo::stepped("Osc 1 table", &TABLE_NAMES, 0).in_group("Osc 1"),
    part("Osc 1 shape", 0.0, "Osc 1"),
    ParamInfo::stepped("Osc 1 octave", OCTAVES, 3).in_group("Osc 1"),
    ParamInfo::linear("Osc 1 semi", -12.0, 12.0, 0.0, Unit::Semitones)
        .in_group("Osc 1")
        .kept(),
    ParamInfo::linear("Osc 1 fine", -100.0, 100.0, 0.0, Unit::Cents)
        .in_group("Osc 1")
        .kept(),
    part("Osc 1 level", 1.0, "Osc 1").gentle(),
    ParamInfo::linear("Osc 1 pan", -1.0, 1.0, 0.0, Unit::Percent)
        .in_group("Osc 1")
        .gentle(),
    // Oscillator 2.
    osc("Osc 2 wave").in_group("Osc 2"),
    ParamInfo::stepped("Osc 2 table", &TABLE_NAMES, 0).in_group("Osc 2"),
    part("Osc 2 shape", 0.0, "Osc 2"),
    ParamInfo::stepped("Osc 2 octave", OCTAVES, 3).in_group("Osc 2"),
    ParamInfo::linear("Osc 2 semi", -12.0, 12.0, 0.0, Unit::Semitones)
        .in_group("Osc 2")
        .kept(),
    ParamInfo::linear("Osc 2 fine", -100.0, 100.0, 8.0, Unit::Cents)
        .in_group("Osc 2")
        .kept(),
    part("Osc 2 level", 0.5, "Osc 2").gentle(),
    ParamInfo::linear("Osc 2 pan", -1.0, 1.0, 0.0, Unit::Percent)
        .in_group("Osc 2")
        .gentle(),
    // Oscillator 3.
    osc("Osc 3 wave").in_group("Osc 3"),
    ParamInfo::stepped("Osc 3 table", &TABLE_NAMES, 0).in_group("Osc 3"),
    part("Osc 3 shape", 0.0, "Osc 3"),
    ParamInfo::stepped("Osc 3 octave", OCTAVES, 2).in_group("Osc 3"),
    ParamInfo::linear("Osc 3 semi", -12.0, 12.0, 0.0, Unit::Semitones)
        .in_group("Osc 3")
        .kept(),
    ParamInfo::linear("Osc 3 fine", -100.0, 100.0, 0.0, Unit::Cents)
        .in_group("Osc 3")
        .kept(),
    part("Osc 3 level", 0.0, "Osc 3").gentle(),
    ParamInfo::linear("Osc 3 pan", -1.0, 1.0, 0.0, Unit::Percent)
        .in_group("Osc 3")
        .gentle(),
    // Mixer.
    ParamInfo::stepped("Hard sync", OFF_ON, 0).in_group("Mixer"),
    part("FM", 0.0, "Mixer").gentle(),
    part("Ring mod", 0.0, "Mixer"),
    part("Sub level", 0.0, "Mixer").gentle(),
    ParamInfo::stepped("Sub wave", SUB_WAVES, 0).in_group("Mixer"),
    part("Noise level", 0.0, "Mixer").gentle(),
    ParamInfo::stepped("Noise type", &NOISE_TYPES, 0).in_group("Mixer"),
    // Unison.
    ParamInfo::stepped("Unison voices", UNISON_STEPS, 0).in_group("Unison"),
    ParamInfo::linear("Unison detune", 0.0, 100.0, 20.0, Unit::Cents)
        .in_group("Unison")
        .kept(),
    part("Unison spread", 0.5, "Unison"),
    part("Unison blend", 0.5, "Unison"),
    // Filter 1.
    ParamInfo::stepped("Filter 1 type", FILTER_TYPES, 1).in_group("Filter 1"),
    ParamInfo::log("Filter 1 cutoff", 20.0, 20_000.0, 1_500.0, Unit::Hertz)
        .in_group("Filter 1")
        .gentle(),
    part("Filter 1 resonance", 0.2, "Filter 1").gentle(),
    part("Filter 1 drive", 0.0, "Filter 1").gentle(),
    part("Filter 1 key track", 0.5, "Filter 1").gentle(),
    ParamInfo::linear("Filter 1 env", -6.0, 6.0, 2.0, Unit::Octaves)
        .in_group("Filter 1")
        .gentle(),
    // Filter 2.
    ParamInfo::stepped("Filter 2 type", FILTER2_TYPES, 0).in_group("Filter 2"),
    ParamInfo::log("Filter 2 cutoff", 20.0, 20_000.0, 5_000.0, Unit::Hertz)
        .in_group("Filter 2")
        .gentle(),
    part("Filter 2 resonance", 0.2, "Filter 2").gentle(),
    part("Filter 2 drive", 0.0, "Filter 2").gentle(),
    part("Filter 2 key track", 0.5, "Filter 2").gentle(),
    ParamInfo::linear("Filter 2 env", -6.0, 6.0, 0.0, Unit::Octaves)
        .in_group("Filter 2")
        .gentle(),
    ParamInfo::stepped("Filter routing", &["Serial", "Parallel"], 0).in_group("Filter 2"),
    part("Filter balance", 0.5, "Filter 2").gentle(),
    // Amp envelope.
    env_time("Amp attack", 0.005, "Amp").gentle(),
    env_time("Amp decay", 0.4, "Amp").gentle(),
    part("Amp sustain", 0.7, "Amp").gentle(),
    env_time("Amp release", 0.3, "Amp").gentle(),
    ParamInfo::linear("Amp curve", -1.0, 1.0, 0.0, Unit::Percent)
        .in_group("Amp")
        .gentle(),
    part("Amp velocity", 0.85, "Amp").gentle(),
    part("Amp level", 1.0, "Amp").gentle(),
    // Filter envelope.
    env_time("Filter env attack", 0.005, "Filter env").gentle(),
    env_time("Filter env decay", 0.3, "Filter env").gentle(),
    part("Filter env sustain", 0.2, "Filter env").gentle(),
    env_time("Filter env release", 0.3, "Filter env").gentle(),
    ParamInfo::linear("Filter env curve", -1.0, 1.0, 0.0, Unit::Percent)
        .in_group("Filter env")
        .gentle(),
    part("Filter env velocity", 0.5, "Filter env").gentle(),
    // Mod envelope.
    env_time("Mod env attack", 0.01, "Mod env").gentle(),
    env_time("Mod env decay", 0.5, "Mod env").gentle(),
    part("Mod env sustain", 0.0, "Mod env").gentle(),
    env_time("Mod env release", 0.3, "Mod env").gentle(),
    ParamInfo::linear("Mod env curve", -1.0, 1.0, 0.0, Unit::Percent)
        .in_group("Mod env")
        .gentle(),
    part("Mod env velocity", 0.0, "Mod env").gentle(),
    // LFO 1.
    ParamInfo::stepped("LFO 1 shape", &LfoShape::NAMES, 0).in_group("LFO 1"),
    ParamInfo::log("LFO 1 rate", 0.01, 40.0, 5.0, Unit::Hertz).in_group("LFO 1"),
    ParamInfo::stepped("LFO 1 sync", &lfo::SYNC_NAMES, 0).in_group("LFO 1"),
    ParamInfo::linear("LFO 1 delay", 0.0, 5.0, 0.0, Unit::Seconds)
        .in_group("LFO 1")
        .gentle(),
    ParamInfo::linear("LFO 1 fade", 0.0, 5.0, 0.0, Unit::Seconds)
        .in_group("LFO 1")
        .gentle(),
    ParamInfo::stepped("LFO 1 mode", LFO_MODES, 0).in_group("LFO 1"),
    // LFO 2.
    ParamInfo::stepped("LFO 2 shape", &LfoShape::NAMES, 1).in_group("LFO 2"),
    ParamInfo::log("LFO 2 rate", 0.01, 40.0, 0.5, Unit::Hertz).in_group("LFO 2"),
    ParamInfo::stepped("LFO 2 sync", &lfo::SYNC_NAMES, 0).in_group("LFO 2"),
    ParamInfo::linear("LFO 2 delay", 0.0, 5.0, 0.0, Unit::Seconds)
        .in_group("LFO 2")
        .gentle(),
    ParamInfo::linear("LFO 2 fade", 0.0, 5.0, 0.0, Unit::Seconds)
        .in_group("LFO 2")
        .gentle(),
    ParamInfo::stepped("LFO 2 mode", LFO_MODES, 1).in_group("LFO 2"),
    // Modulation matrix. The first slots make MPE and aftertouch work at once.
    source("Mod 1 source", SRC_NOTE_SLIDE as u8),
    target("Mod 1 target", TARGET_FILTER1_CUTOFF),
    amount("Mod 1 amount", 0.3).gentle(),
    source("Mod 2 source", SRC_NOTE_PRESSURE as u8),
    target("Mod 2 target", TARGET_FILTER1_CUTOFF),
    amount("Mod 2 amount", 0.2).gentle(),
    source("Mod 3 source", SRC_AFTERTOUCH as u8),
    target("Mod 3 target", TARGET_FILTER1_CUTOFF),
    amount("Mod 3 amount", 0.2).gentle(),
    source("Mod 4 source", 0),
    target("Mod 4 target", 0),
    amount("Mod 4 amount", 0.0).gentle(),
    source("Mod 5 source", 0),
    target("Mod 5 target", 0),
    amount("Mod 5 amount", 0.0).gentle(),
    source("Mod 6 source", 0),
    target("Mod 6 target", 0),
    amount("Mod 6 amount", 0.0).gentle(),
    source("Mod 7 source", 0),
    target("Mod 7 target", 0),
    amount("Mod 7 amount", 0.0).gentle(),
    source("Mod 8 source", 0),
    target("Mod 8 target", 0),
    amount("Mod 8 amount", 0.0).gentle(),
    source("Mod 9 source", 0),
    target("Mod 9 target", 0),
    amount("Mod 9 amount", 0.0).gentle(),
    source("Mod 10 source", 0),
    target("Mod 10 target", 0),
    amount("Mod 10 amount", 0.0).gentle(),
    source("Mod 11 source", 0),
    target("Mod 11 target", 0),
    amount("Mod 11 amount", 0.0).gentle(),
    source("Mod 12 source", 0),
    target("Mod 12 target", 0),
    amount("Mod 12 amount", 0.0).gentle(),
    source("Mod 13 source", 0),
    target("Mod 13 target", 0),
    amount("Mod 13 amount", 0.0).gentle(),
    source("Mod 14 source", 0),
    target("Mod 14 target", 0),
    amount("Mod 14 amount", 0.0).gentle(),
    source("Mod 15 source", 0),
    target("Mod 15 target", 0),
    amount("Mod 15 amount", 0.0).gentle(),
    source("Mod 16 source", 0),
    target("Mod 16 target", 0),
    amount("Mod 16 amount", 0.0).gentle(),
    // Voice.
    ParamInfo::stepped("Voice mode", VOICE_MODES, 0).in_group("Voice"),
    ParamInfo::stepped("Glide", &["Off", "Always", "Legato"], 0).in_group("Voice"),
    ParamInfo::log("Glide time", 0.001, 5.0, 0.1, Unit::Seconds)
        .in_group("Voice")
        .gentle(),
    ParamInfo::stepped(
        "Polyphony",
        &["1", "2", "4", "6", "8", "12", "16", "24", "32"],
        6,
    )
    .in_group("Voice"),
    ParamInfo::linear("Bend range", 0.0, 24.0, 2.0, Unit::Semitones)
        .in_group("Voice")
        .kept(),
    ParamInfo::linear("Transpose", -24.0, 24.0, 0.0, Unit::Semitones)
        .in_group("Voice")
        .kept(),
    // Effects.
    ParamInfo::stepped("Drive", OFF_ON, 0).in_group("Effects"),
    part("Drive amount", 0.3, "Effects").gentle(),
    ParamInfo::stepped("Chorus", OFF_ON, 0).in_group("Effects"),
    ParamInfo::log("Chorus rate", 0.05, 8.0, 0.6, Unit::Hertz).in_group("Effects"),
    part("Chorus depth", 0.5, "Effects"),
    part("Chorus mix", 0.4, "Effects").gentle(),
    ParamInfo::stepped("Delay", OFF_ON, 0).in_group("Effects"),
    ParamInfo::stepped("Delay sync", echo::SYNC_STEPS, 3).in_group("Effects"),
    ParamInfo::log("Delay time", 0.001, 2.0, 0.25, Unit::Seconds).in_group("Effects"),
    ParamInfo::linear("Delay feedback", 0.0, 0.95, 0.35, Unit::Percent)
        .in_group("Effects")
        .gentle(),
    part("Delay mix", 0.25, "Effects").gentle(),
    ParamInfo::stepped("Reverb", OFF_ON, 0).in_group("Effects"),
    part("Reverb size", 0.7, "Effects"),
    part("Reverb damping", 0.5, "Effects").gentle(),
    part("Reverb mix", 0.25, "Effects").gentle(),
    // Output.
    ParamInfo::stepped("Oversample", &["Off", "2x"], 0).in_group("Output"),
    ParamInfo::linear("Volume", -48.0, 6.0, -6.0, Unit::Decibels)
        .in_group("Output")
        .kept(),
    // Macros.
    part("Macro 1", 0.0, "Macros").gentle(),
    part("Macro 2", 0.0, "Macros").gentle(),
    part("Macro 3", 0.0, "Macros").gentle(),
    part("Macro 4", 0.0, "Macros").gentle(),
    part("Macro 5", 0.0, "Macros").gentle(),
    part("Macro 6", 0.0, "Macros").gentle(),
    part("Macro 7", 0.0, "Macros").gentle(),
    part("Macro 8", 0.0, "Macros").gentle(),
    // The on/off switches of the matrix slots. They come last, so older
    // projects and presets keep their parameter indices and get "On".
    slot_on("Mod 1 on"),
    slot_on("Mod 2 on"),
    slot_on("Mod 3 on"),
    slot_on("Mod 4 on"),
    slot_on("Mod 5 on"),
    slot_on("Mod 6 on"),
    slot_on("Mod 7 on"),
    slot_on("Mod 8 on"),
    slot_on("Mod 9 on"),
    slot_on("Mod 10 on"),
    slot_on("Mod 11 on"),
    slot_on("Mod 12 on"),
    slot_on("Mod 13 on"),
    slot_on("Mod 14 on"),
    slot_on("Mod 15 on"),
    slot_on("Mod 16 on"),
    // The warps of the oscillators, the unison and noise settings and the
    // sub octave. They come after the slot switches (phase 105).
    warp_mode("Osc 1 warp 1", "Osc 1"),
    part("Osc 1 depth 1", 0.0, "Osc 1"),
    warp_mode("Osc 1 warp 2", "Osc 1"),
    part("Osc 1 depth 2", 0.0, "Osc 1"),
    ParamInfo::stepped("Osc 1 source", &WARP_SOURCES, 1).in_group("Osc 1"),
    warp_mode("Osc 2 warp 1", "Osc 2"),
    part("Osc 2 depth 1", 0.0, "Osc 2"),
    warp_mode("Osc 2 warp 2", "Osc 2"),
    part("Osc 2 depth 2", 0.0, "Osc 2"),
    ParamInfo::stepped("Osc 2 source", &WARP_SOURCES, 0).in_group("Osc 2"),
    warp_mode("Osc 3 warp 1", "Osc 3"),
    part("Osc 3 depth 1", 0.0, "Osc 3"),
    warp_mode("Osc 3 warp 2", "Osc 3"),
    part("Osc 3 depth 2", 0.0, "Osc 3"),
    ParamInfo::stepped("Osc 3 source", &WARP_SOURCES, 0).in_group("Osc 3"),
    ParamInfo::linear("Unison curve", -1.0, 1.0, 0.0, Unit::Percent).in_group("Unison"),
    part("Unison warp spread", 0.0, "Unison"),
    part("Unison phase random", 0.0, "Unison"),
    ParamInfo::linear("Noise pitch", -48.0, 48.0, 0.0, Unit::Semitones)
        .in_group("Mixer")
        .gentle(),
    part("Noise key track", 0.0, "Mixer").gentle(),
    ParamInfo::stepped("Sub octave", &["-1", "-2"], 0).in_group("Mixer"),
    // The filter morphs and the inserts (phase 106).
    part("Filter 1 morph", 0.0, "Filter 1").gentle(),
    part("Filter 2 morph", 0.0, "Filter 2").gentle(),
    insert_type("FX 1 type", "FX 1"),
    part("FX 1 amount", 0.5, "FX 1"),
    insert_freq("FX 1 freq", "FX 1").gentle(),
    part("FX 1 key track", 1.0, "FX 1").gentle(),
    insert_feedback("FX 1 feedback", "FX 1").gentle(),
    part("FX 1 mix", 1.0, "FX 1").gentle(),
    insert_type("FX 2 type", "FX 2"),
    part("FX 2 amount", 0.5, "FX 2"),
    insert_freq("FX 2 freq", "FX 2").gentle(),
    part("FX 2 key track", 1.0, "FX 2").gentle(),
    insert_feedback("FX 2 feedback", "FX 2").gentle(),
    part("FX 2 mix", 1.0, "FX 2").gentle(),
    insert_type("FX 3 type", "FX 3"),
    part("FX 3 amount", 0.5, "FX 3"),
    insert_freq("FX 3 freq", "FX 3").gentle(),
    part("FX 3 key track", 1.0, "FX 3").gentle(),
    insert_feedback("FX 3 feedback", "FX 3").gentle(),
    part("FX 3 mix", 1.0, "FX 3").gentle(),
    insert_type("FX 4 type", "FX 4"),
    part("FX 4 amount", 0.5, "FX 4"),
    insert_freq("FX 4 freq", "FX 4").gentle(),
    part("FX 4 key track", 1.0, "FX 4").gentle(),
    insert_feedback("FX 4 feedback", "FX 4").gentle(),
    part("FX 4 mix", 1.0, "FX 4").gentle(),
    // The effect chain after the voices (phase 106).
    fx_slot("FX chain 1", 0),
    fx_slot("FX chain 2", 1),
    fx_slot("FX chain 3", 2),
    fx_slot("FX chain 4", 3),
    fx_slot("FX chain 5", 4),
    fx_slot("FX chain 6", 5),
    fx_slot("FX chain 7", 6),
    fx_slot("FX chain 8", 7),
    fx_slot("FX chain 9", 8),
    fx_slot("FX chain 10", 9),
    ParamInfo::stepped("Hyper", OFF_ON, 0).in_group("Effects"),
    ParamInfo::log("Hyper rate", 0.05, 8.0, 0.6, Unit::Hertz).in_group("Effects"),
    part("Hyper detune", 0.4, "Effects"),
    part("Hyper dimension", 0.7, "Effects"),
    part("Hyper mix", 0.5, "Effects").gentle(),
    ParamInfo::stepped("Drive mode", &DIST_MODES, 0).in_group("Effects"),
    part("Drive mix", 1.0, "Effects").gentle(),
    ParamInfo::stepped("Flanger", OFF_ON, 0).in_group("Effects"),
    ParamInfo::log("Flanger rate", 0.01, 10.0, 0.2, Unit::Hertz).in_group("Effects"),
    part("Flanger depth", 0.6, "Effects"),
    ParamInfo::linear("Flanger feedback", -0.95, 0.95, 0.5, Unit::Percent)
        .in_group("Effects")
        .gentle(),
    part("Flanger mix", 0.5, "Effects").gentle(),
    ParamInfo::stepped("Phaser", OFF_ON, 0).in_group("Effects"),
    ParamInfo::log("Phaser rate", 0.01, 10.0, 0.3, Unit::Hertz).in_group("Effects"),
    part("Phaser depth", 0.6, "Effects"),
    ParamInfo::log("Phaser freq", 100.0, 8_000.0, 800.0, Unit::Hertz)
        .in_group("Effects")
        .gentle(),
    ParamInfo::linear("Phaser feedback", -0.95, 0.95, 0.5, Unit::Percent)
        .in_group("Effects")
        .gentle(),
    part("Phaser mix", 0.5, "Effects").gentle(),
    ParamInfo::stepped("Compressor", OFF_ON, 0).in_group("Effects"),
    part("Compressor depth", 1.0, "Effects").gentle(),
    part("Compressor time", 0.3, "Effects").gentle(),
    part("Compressor up", 0.5, "Effects").gentle(),
    part("Compressor down", 0.5, "Effects").gentle(),
    ParamInfo::linear("Compressor gain", -12.0, 12.0, 0.0, Unit::Decibels)
        .in_group("Effects")
        .gentle(),
    ParamInfo::stepped("EQ", OFF_ON, 0).in_group("Effects"),
    ParamInfo::log("EQ low freq", 20.0, 1_000.0, 100.0, Unit::Hertz)
        .in_group("Effects")
        .gentle(),
    ParamInfo::linear("EQ low gain", -18.0, 18.0, 0.0, Unit::Decibels)
        .in_group("Effects")
        .gentle(),
    ParamInfo::log("EQ high freq", 1_000.0, 20_000.0, 8_000.0, Unit::Hertz)
        .in_group("Effects")
        .gentle(),
    ParamInfo::linear("EQ high gain", -18.0, 18.0, 0.0, Unit::Decibels)
        .in_group("Effects")
        .gentle(),
    ParamInfo::stepped("FX filter", OFF_ON, 0).in_group("Effects"),
    ParamInfo::stepped("FX filter type", &FX_FILTER_TYPES, 0).in_group("Effects"),
    ParamInfo::log("FX filter cutoff", 20.0, 20_000.0, 2_000.0, Unit::Hertz)
        .in_group("Effects")
        .gentle(),
    part("FX filter resonance", 0.2, "Effects").gentle(),
    part("FX filter mix", 1.0, "Effects").gentle(),
    // The quality of the warps (phase 188).
    ParamInfo::stepped("Warp oversample", &["Off", "2x"], 0).in_group("Output"),
];
