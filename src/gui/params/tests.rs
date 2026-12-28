use eframe::egui;
use sounder_dsp::Unit;

use super::effect::inactive;
use super::sections::{envelopes, main_indices, sections, short_name};
use super::step_text::{abbreviate_step, step_fits, step_font_size, step_font_sizes};
use super::*;

const SYNC: ParamInfo = ParamInfo::stepped("Sync", &["Off", "1/8", "1/4"], 0);
const TIME: ParamInfo = ParamInfo::log("Time", 0.001, 2.0, 0.25, Unit::Seconds);
const LFO_RATE: ParamInfo = ParamInfo::log("LFO 1 rate", 0.05, 30.0, 2.0, Unit::Hertz);
const LFO_SYNC: ParamInfo = ParamInfo::stepped("LFO 1 sync", &["Free", "1 bar", "1/4"], 0);
const UNISON: ParamInfo = ParamInfo::stepped("Unison", &["1", "2", "3", "4"], 0);
const DETUNE: ParamInfo = ParamInfo::linear("Unison detune", 0.0, 1.0, 0.2, Unit::None);
const ARP_MODE: ParamInfo = ParamInfo::stepped("Arp mode", &["Off", "Up", "Down"], 0);
const ARP_RATE: ParamInfo = ParamInfo::stepped("Arp rate", &["1/8", "1/16"], 0);
const OSCILLATORS: ParamInfo = ParamInfo::stepped("Oscillators", &["Single", "Double"], 0);
const OSC2_LEVEL: ParamInfo = ParamInfo::linear("Osc 2 level", -48.0, 0.0, 0.0, Unit::Decibels);

#[test]
fn a_short_step_name_keeps_its_meaning() {
    assert_eq!(abbreviate_step("1/8 dotted"), "1/8d");
    assert_eq!(abbreviate_step("Sample and hold"), "Sample and hol");
    let algorithm = "10: 3>2>1 5>4 6>4 fb3";
    assert_eq!(abbreviate_step(algorithm), algorithm);
}

#[test]
fn a_step_menu_has_one_font_size_for_all_values() {
    const SHORT: &[&str] = &["Saw", "Square"];
    const MIXED: &[&str] = &["Saw", "Square", "Supersaw"];
    let ctx = egui::Context::default();
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        // "Supersaw" fits at 10 points only (and its short form is the same).
        let width = (10..=200)
            .map(|w| w as f32)
            .find(|&w| step_fits(ui, "Supersaw", step_font_sizes(ui)[2], w))
            .unwrap();
        assert_eq!(step_font_size(ui, SHORT, width), step_font_sizes(ui)[0]);
        // A long name sets a smaller size for each value of its parameter.
        assert_eq!(step_font_size(ui, MIXED, width), step_font_sizes(ui)[2]);
    });
    output.textures_delta.clear();
}

#[test]
fn main_knobs_take_favorites_then_names_then_the_first() {
    let infos = [SYNC, TIME, LFO_RATE, LFO_SYNC, UNISON, DETUNE];
    assert_eq!(main_indices(&infos, &["Time"], &[5, 0]), [5, 0]);
    assert_eq!(
        main_indices(&infos, &["Time", "Nothing", "Unison"], &[]),
        [1, 4]
    );
    assert_eq!(main_indices(&infos, &[], &[]), [0, 1, 2]);
    assert_eq!(
        main_indices(&infos, &[], &[9]),
        [0, 1, 2],
        "no such favorite"
    );
    assert!(main_indices(&[], &["Time"], &[]).is_empty());
}

#[test]
fn time_is_inactive_while_sync_follows_the_tempo() {
    let infos = [SYNC, TIME, LFO_RATE, LFO_SYNC];
    assert!(!inactive(&infos, &[0.0, 0.25, 2.0, 0.0], 1));
    assert!(inactive(&infos, &[2.0, 0.25, 2.0, 0.0], 1));
    assert!(!inactive(&infos, &[2.0, 0.25, 2.0, 0.0], 2));
    assert!(inactive(&infos, &[0.0, 0.25, 2.0, 1.0], 2));
    assert!(
        !inactive(&infos, &[2.0, 0.25, 2.0, 1.0], 0),
        "the sync itself"
    );
}

#[test]
fn detune_needs_more_than_one_unison_voice() {
    let infos = [UNISON, DETUNE];
    assert!(inactive(&infos, &[0.0, 0.2], 1));
    assert!(!inactive(&infos, &[1.0, 0.2], 1));
    // A detune with its own unison (the table of Supernova) follows it.
    let table_unison = ParamInfo::stepped("Table unison", &["1", "2"], 0);
    let table_detune = ParamInfo::linear("Table detune", 0.0, 100.0, 20.0, Unit::Cents);
    let infos = [UNISON, table_unison, table_detune];
    assert!(!inactive(&infos, &[0.0, 1.0, 20.0], 2));
    assert!(inactive(&infos, &[1.0, 0.0, 20.0], 2));
}

#[test]
fn a_note_length_has_a_note_value_or_a_time() {
    use sounder_engine::midi_effects::length::{GATE, KEY_UP, LENGTH, PARAMS, TIME, UNIT};
    let mut values = sounder_dsp::param::defaults(&PARAMS);
    for (unit, off) in [(0.0, vec![TIME]), (1.0, vec![LENGTH, GATE])] {
        values[UNIT] = unit;
        let is_off = |n: &usize| inactive(&PARAMS, &values, *n);
        assert_eq!((LENGTH..=KEY_UP).filter(is_off).collect::<Vec<_>>(), off);
    }
}

#[test]
fn the_start_of_an_lfo_needs_the_retrigger() {
    use sounder_dsp::modulator::lfo::{DELAY, FADE, PARAMS, RETRIGGER, SOFTEN};
    let mut values = sounder_dsp::param::defaults(&PARAMS);
    for index in [DELAY, FADE] {
        values[RETRIGGER] = 0.0;
        assert!(inactive(&PARAMS, &values, index));
        values[RETRIGGER] = 2.0;
        assert!(!inactive(&PARAMS, &values, index));
    }
    assert!(!inactive(&PARAMS, &values, SOFTEN));
}

#[test]
fn mode_off_and_single_oscillator_gray_their_parameters() {
    let infos = [ARP_MODE, ARP_RATE, OSCILLATORS, OSC2_LEVEL];
    assert!(inactive(&infos, &[0.0, 0.0, 0.0, 0.0], 1));
    assert!(!inactive(&infos, &[1.0, 0.0, 0.0, 0.0], 1));
    assert!(
        !inactive(&infos, &[0.0, 0.0, 0.0, 0.0], 0),
        "the mode itself"
    );
    assert!(inactive(&infos, &[0.0, 0.0, 0.0, 0.0], 3));
    assert!(!inactive(&infos, &[0.0, 0.0, 1.0, 0.0], 3));
}

#[test]
fn sections_follow_the_groups_or_the_layout() {
    let infos = [
        TIME.in_group("Delay"),
        SYNC.in_group("Delay"),
        DETUNE.in_group("Voices"),
        TIME,
    ];
    let names: Vec<_> = sections(&infos, None)
        .into_iter()
        .map(|s| (s.name, s.params))
        .collect();
    assert_eq!(
        names,
        [("Delay", vec![0, 1]), ("Voices", vec![2]), ("", vec![3])]
    );
    assert!(sections(&[], None).is_empty());

    let layout: HandLayout = &[("Sync", &["Sync", "Nothing"]), ("Main", &["Time"])];
    let names: Vec<_> = sections(&[TIME, SYNC, DETUNE], Some(layout))
        .into_iter()
        .map(|s| (s.name, s.params))
        .collect();
    assert_eq!(
        names,
        [("Sync", vec![1]), ("Main", vec![0]), ("More", vec![2])]
    );
}

#[test]
fn envelopes_need_all_four_stages_with_one_prefix() {
    use sounder_dsp::Unit;
    let p = |name| ParamInfo::linear(name, 0.0, 1.0, 0.5, Unit::None);
    let infos = [
        p("Amp attack"),
        p("Amp decay"),
        p("Amp sustain"),
        p("Amp release"),
        p("Filter decay"),
        p("Filter sustain"),
        p("Attack"),
        p("Decay"),
        p("Sustain"),
        p("Release"),
        p("Pitch env release level"),
    ];
    let all: Vec<usize> = (0..infos.len()).collect();
    assert_eq!(envelopes(&infos, &all), vec![[0, 1, 2, 3], [6, 7, 8, 9]]);
    assert!(envelopes(&infos, &[4, 5, 10]).is_empty());
}

#[test]
fn short_names_drop_the_section_name() {
    assert_eq!(short_name("Mid 1 freq", "Mid 1"), "Freq");
    assert_eq!(short_name("Osc 1 wave", "osc 1"), "Wave");
    assert_eq!(short_name("Low", "Low"), "Low");
    assert_eq!(short_name("Lowpass", "Low"), "Lowpass");
    assert_eq!(short_name("Cutoff", ""), "Cutoff");
}
