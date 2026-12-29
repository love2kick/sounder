//! Tests of the preset table: a wrong step or a wrong target must not get lost without a word.

use std::collections::BTreeSet;

use sounder_modkit::Target;
use sounder_synths::kit::decode_kit;

use super::*;
use crate::frame_tables::encode_frame_tables;
use crate::params::MOD_TARGETS;
use crate::preset_state;

#[test]
fn the_text_of_each_table_is_correct() {
    // A table with a wrong step is off after the load, so its text would not come back.
    for preset in &PRESETS {
        let mut line = encode_frame_tables(&preset.frame_tables());
        line.retain(|c| c != '\n');
        let text = line.strip_prefix("frametables 1 ").unwrap_or(&line);
        assert_eq!(text, preset.tables, "{}", preset.name);
    }
}

#[test]
fn the_routes_go_to_targets_and_come_back_from_the_state() {
    for preset in &PRESETS {
        let patch = preset.mod_patch();
        for route in &patch.routes {
            let Target::Param(index) = route.target else {
                panic!("{}: a route on a route", preset.name);
            };
            assert!(MOD_TARGETS.contains(&usize::from(index)), "{}", preset.name);
            for source in [route.source, route.aux] {
                let has_source = match source {
                    Source::Lfo(number) => usize::from(number) < patch.lfos.len(),
                    Source::Env(number) => usize::from(number) < 3 + patch.envelopes.len(),
                    _ => true,
                };
                assert!(has_source, "{}: {source:?}", preset.name);
            }
        }
        assert_eq!(decode_kit(&preset_state(preset)), patch, "{}", preset.name);
    }
}

#[test]
fn each_preset_has_its_own_name_and_its_own_tags() {
    let names: BTreeSet<_> = PRESETS.iter().map(|preset| preset.name).collect();
    assert_eq!(names.len(), PRESETS.len());
    for preset in &PRESETS {
        assert!(!preset.tags.contains(&preset.category), "{}", preset.name);
    }
}
