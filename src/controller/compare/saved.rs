//! The A/B compares in the project file.
//!
//! A file gets a compare only if its two sides differ (see [`drop_equal`]). The
//! worker that makes the text of the file does this compare. A load removes a
//! compare that is not correct, with a message (see [`Controller::check_compares`]).

use std::borrow::Cow;

use sounder_engine::instrument_model_params;
use sounder_model::compare::Compare;
use sounder_model::{InstrumentKind, InstrumentModel, PluginRef, Project};
use sounder_synths::params::{STATE_HEADER, with_values};

use super::super::{Controller, NoticeKind};
use crate::presets;

/// Give the preset state of a built-in instrument: its values, for a Synth v2
/// also the Mod kit, the tables and the voice route, and for a Sounder Patch
/// its patch.
pub(in crate::controller) fn instrument_state(instrument: &InstrumentModel) -> Vec<u8> {
    let mut state = presets::encode_values(instrument_model_params(instrument), &instrument.params);
    match instrument.kind {
        InstrumentKind::Synth2 => {
            state.extend(sounder_synths::kit::encode_kit(&instrument.mods).into_bytes());
            state.extend(presets::encode_waves(&instrument.waves).into_bytes());
            state.extend(presets::encode_route(&instrument.route).into_bytes());
        }
        InstrumentKind::Patch => {
            let patch = instrument.patch.as_deref().map_or_else(
                || Cow::Owned(sounder_patch::factory::init_instrument()),
                Cow::Borrowed,
            );
            state.extend(presets::encode_patch(&patch).into_bytes());
        }
        _ => {}
    }
    state
}

/// Give the state of a plugin in the project with the parameter values
/// `params` of the project, as a save writes it. Only the state of a Sounder
/// synth gets the values: another state is not text.
fn plugin_state<'a>(plugin: &'a PluginRef, params: &[f32]) -> Option<Cow<'a, [u8]>> {
    let state = plugin.state.as_deref()?;
    let text = std::str::from_utf8(state)
        .ok()
        .filter(|text| text.starts_with(STATE_HEADER));
    let values: Vec<(u32, f64)> = (plugin.params.iter().zip(params))
        .map(|(param, value)| (param.id, f64::from(*value)))
        .collect();
    Some(match text.and_then(|text| with_values(text, &values)) {
        Some(text) => Cow::Owned(text.into_bytes()),
        None => Cow::Borrowed(state),
    })
}

/// Tell if the two sides of `compare` differ, so the file must keep the other side.
fn sides_differ(instrument: &InstrumentModel, compare: &Compare) -> bool {
    let playing = match &instrument.plugin {
        Some(plugin) => plugin_state(plugin, &instrument.params),
        None => Some(Cow::Owned(instrument_state(instrument))),
    };
    playing.as_deref() != compare.other.as_deref()
}

/// Remove the compares with two equal sides from the copy of a project for a
/// file: the file does not grow, and a click on the other letter is no change.
pub(in crate::controller) fn drop_equal(project: &mut Project) {
    project.retain_compares(|_, instrument, compare| sides_differ(instrument, compare));
}

/// Tell if the instrument can load the other side of a compare from a file.
/// A side of a Sounder synth starts as the side that plays. The state of a
/// foreign plugin has no form that Sounder knows.
fn is_correct(instrument: &InstrumentModel, compare: &Compare) -> bool {
    let Some(state) = compare.other.as_deref() else {
        return false;
    };
    if let Some(plugin) = &instrument.plugin {
        let is_text = |state: &[u8]| state.starts_with(STATE_HEADER.as_bytes());
        return is_text(state) || !plugin.state.as_deref().is_some_and(is_text);
    }
    let params = instrument_model_params(instrument);
    presets::decode_values(params, state).is_ok()
        && (instrument.kind != InstrumentKind::Patch
            || presets::decode_patch(&String::from_utf8_lossy(state)).is_some())
}

impl Controller {
    /// Remove the A/B compares of a loaded project that are not correct, with a
    /// message for each one. The sound that plays does not change.
    pub(in crate::controller) fn check_compares(&mut self) {
        let mut broken = Vec::new();
        self.project.retain_compares(|track, instrument, compare| {
            let correct = is_correct(instrument, compare);
            if !correct {
                broken.push(format!(
                    "The other side of the A/B compare of {} on track {track} is damaged. The \
                     project opened without it. The sound that plays did not change.",
                    instrument.name()
                ));
            }
            correct
        });
        for message in broken {
            self.notice(NoticeKind::Error, message);
        }
    }
}
