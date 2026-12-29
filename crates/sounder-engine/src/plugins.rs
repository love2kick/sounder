//! External plugins in the render graph.
//!
//! The engine does not load plugins itself. A [`PluginProvider`] makes the
//! processing instance of each plugin device and plugin instrument while the
//! UI thread compiles a render graph. [`compile`](crate::compile) uses
//! [`NoPlugins`]: then each plugin is a stand-in that passes the signal
//! through (an effect) or is silent (an instrument).
//!
//! A plugin parameter list comes from the plugin at run time, but
//! [`ParamInfo`] has static text. Thus [`plugin_params`] makes each list one
//! time and keeps it for the life of the program.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use sounder_dsp::param::{Mutation, PART_MAX, Snap};
use sounder_dsp::{Device, Instrument, ParamInfo, Unit};
use sounder_model::{
    ChainInstrument, DeviceId, DeviceKind, DeviceModel, InstrumentModel, PluginRef, TrackId,
};

use crate::automation::instrument_params;
use crate::devices::device_params;

/// The largest number of steps that a stepped plugin parameter shows as named steps.
const MAX_NAMED_STEPS: f32 = 32.0;

/// Makes the processing instances of plugins. The UI thread calls it during a compile.
pub trait PluginProvider {
    /// Give the processing instance of the plugin device `device`.
    fn effect(&mut self, device: &DeviceModel, sample_rate: u32) -> Box<dyn Device>;

    /// Give the processing instance of the plugin instrument of track `track`.
    fn instrument(
        &mut self,
        track: TrackId,
        instrument: &InstrumentModel,
        sample_rate: u32,
    ) -> Box<dyn Instrument>;

    /// Give the processing instance of the plugin instrument of a rack chain
    /// with the plugin ID `id`.
    fn chain_instrument(
        &mut self,
        id: DeviceId,
        instrument: &ChainInstrument,
        sample_rate: u32,
    ) -> Box<dyn Instrument>;
}

/// A provider without plugins: each plugin is a stand-in.
pub struct NoPlugins;

impl PluginProvider for NoPlugins {
    fn effect(&mut self, _device: &DeviceModel, _sample_rate: u32) -> Box<dyn Device> {
        Box::new(MissingPlugin)
    }

    fn instrument(
        &mut self,
        _track: TrackId,
        _instrument: &InstrumentModel,
        _sample_rate: u32,
    ) -> Box<dyn Instrument> {
        Box::new(MissingPlugin)
    }

    fn chain_instrument(
        &mut self,
        _id: DeviceId,
        _instrument: &ChainInstrument,
        _sample_rate: u32,
    ) -> Box<dyn Instrument> {
        Box::new(MissingPlugin)
    }
}

/// The stand-in of a plugin that is not available: it passes the signal
/// through, and as an instrument it is silent.
pub struct MissingPlugin;

impl Device for MissingPlugin {
    fn set_param(&mut self, _index: usize, _value: f32) {}

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        (left, right)
    }
}

impl Instrument for MissingPlugin {
    fn note_on(&mut self, _pitch: u8, _velocity: u8) {}

    fn note_off(&mut self, _pitch: u8) {}

    fn release_all(&mut self) {}

    fn next_frame(&mut self) -> (f32, f32) {
        (0.0, 0.0)
    }
}

/// Give the parameter list of a plugin.
///
/// Each different list is made one time and kept until the program stops.
/// Call this in the UI thread: it can allocate.
pub fn plugin_params(plugin: &PluginRef) -> &'static [ParamInfo] {
    static LISTS: OnceLock<Mutex<HashMap<String, &'static [ParamInfo]>>> = OnceLock::new();
    let key = format!("{}|{:?}", plugin.id, plugin.params);
    let mut lists = LISTS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    lists.entry(key).or_insert_with(|| {
        let own = is_own_synth(&plugin.id);
        let list: Vec<ParamInfo> = plugin
            .params
            .iter()
            .map(|param| param_info(param, own))
            .collect();
        Box::leak(list.into_boxed_slice())
    })
}

/// Tell if `id` is the ID of a synth of Sounder. The test plugins are none.
fn is_own_synth(id: &str) -> bool {
    let name = id.strip_prefix("org.sounder.");
    name.is_some_and(|name| !name.contains('.'))
}

/// Make the description of one plugin parameter. The text leaks on purpose (see [`plugin_params`]).
/// `own` tells if the plugin is a synth of Sounder.
fn param_info(param: &sounder_model::PluginParam, own: bool) -> ParamInfo {
    let name: &'static str = Box::leak(param.name.clone().into_boxed_str());
    let named_steps = param.stepped && param.min == 0.0 && param.max <= MAX_NAMED_STEPS;
    let steps: &'static [&'static str] = if named_steps {
        // The names of the plugin, else the step numbers.
        let count = param.max as usize + 1;
        let names: Vec<&'static str> = (0..count)
            .map(|n| {
                let name = param.steps.get(n).cloned().unwrap_or_else(|| n.to_string());
                &*Box::leak(name.into_boxed_str())
            })
            .collect();
        Box::leak(names.into_boxed_slice())
    } else {
        &[]
    };
    ParamInfo {
        name,
        min: param.min,
        max: param.max,
        default: param.default.clamp(param.min, param.max),
        unit: plugin_unit(param),
        log: !param.stepped && param.min > 0.0 && param.max / param.min >= LOG_RATIO,
        steps,
        group: if param.module.is_empty() {
            ""
        } else {
            Box::leak(param.module.clone().into_boxed_str())
        },
        // The window cannot know what a value of another vendor means.
        snap: match (own, param.stepped) {
            (false, _) => Snap::Free,
            (true, true) => Snap::Whole,
            (true, false) => Snap::Auto,
        },
        // The program has the marks of its own synths (see `Controller::mutate`).
        mutation: Mutation::Free,
    }
}

/// The smallest ratio of `max / min` that gives a log scale to a plugin
/// parameter: frequencies and times span 2 or more decades.
const LOG_RATIO: f32 = 100.0;

/// Give the display unit of a plugin parameter. `Hz`, `s` and `dB` use the
/// Sounder formats, other text stays as the plugin wrote it. `%` with a range
/// up to [`PART_MAX`] is an amount: the value 0.5 is `50 %`. The Sounder synths
/// and the VST3 plugins have such values.
fn plugin_unit(param: &sounder_model::PluginParam) -> Unit {
    match param.unit.as_str() {
        "%" if param.min.abs().max(param.max.abs()) <= PART_MAX => Unit::Percent,
        "" => Unit::None,
        "Hz" => Unit::Hertz,
        "s" => Unit::Seconds,
        "dB" => Unit::Decibels,
        other => Unit::Suffix(Box::leak(other.to_owned().into_boxed_str())),
    }
}

/// Give the parameter list of a device: the built-in list, or the plugin list.
pub fn model_params(device: &DeviceModel) -> &'static [ParamInfo] {
    match &device.plugin {
        Some(plugin) => plugin_params(plugin),
        None => match device.kind {
            DeviceKind::Eq if device.old_ranges => &sounder_dsp::effects::eq::OLD_RANGE_PARAMS,
            DeviceKind::Saturator if device.old_ranges => {
                &sounder_dsp::effects::saturator::OLD_RANGE_PARAMS
            }
            DeviceKind::Filter if device.old_ranges => {
                &sounder_dsp::effects::filter::OLD_RANGE_PARAMS
            }
            DeviceKind::AutoFilter if device.old_ranges => {
                &sounder_dsp::effects::auto_filter::OLD_RANGE_PARAMS
            }
            DeviceKind::AutoPan if device.old_ranges => {
                &sounder_dsp::effects::auto_pan::OLD_RANGE_PARAMS
            }
            DeviceKind::Lfo if device.old_ranges => &sounder_dsp::modulator::lfo::OLD_RANGE_PARAMS,
            DeviceKind::StepModulator if device.old_ranges => {
                &sounder_dsp::modulator::steps::OLD_RANGE_PARAMS
            }
            kind => device_params(kind),
        },
    }
}

/// Give the parameter list of an instrument: the built-in list, or the plugin list.
pub fn instrument_model_params(instrument: &InstrumentModel) -> &'static [ParamInfo] {
    match &instrument.plugin {
        Some(plugin) => plugin_params(plugin),
        None => instrument_params(instrument.kind),
    }
}

#[cfg(test)]
mod tests {
    use sounder_model::PluginParam;

    use super::*;

    fn plugin(stepped_max: f32) -> PluginRef {
        PluginRef {
            id: "org.example.test".into(),
            name: "Test".into(),
            vendor: String::new(),
            version: String::new(),
            params: vec![
                PluginParam {
                    id: 3,
                    name: "Drive".into(),
                    min: 0.0,
                    max: 10.0,
                    default: 20.0,
                    stepped: false,
                    steps: Vec::new(),
                    unit: "Hz".into(),
                    module: "Tone".into(),
                },
                PluginParam {
                    id: 9,
                    name: "Mode".into(),
                    min: 0.0,
                    max: stepped_max,
                    default: 1.0,
                    stepped: true,
                    steps: Vec::new(),
                    unit: String::new(),
                    module: String::new(),
                },
            ],
            state: None,
            favorites: Vec::new(),
            isolated: false,
            format: Default::default(),
        }
    }

    #[test]
    fn plugin_params_follow_the_plugin_list() {
        let params = plugin_params(&plugin(2.0));
        assert_eq!(params.len(), 2);
        assert_eq!(params[0].name, "Drive");
        assert_eq!(params[0].default, 10.0, "the default is clamped");
        assert_eq!(params[1].steps, ["0", "1", "2"]);
        assert_eq!(params[0].unit, Unit::Hertz);
        assert_eq!(params[0].group, "Tone");
        assert!(!params[0].log, "0 to 10 is not a log range");
        assert_eq!(params[1].group, "");
        assert!(plugin_params(&plugin(100.0))[1].steps.is_empty());
    }

    #[test]
    fn wide_ranges_get_a_log_scale_and_other_units_stay_text() {
        let mut plugin = plugin(2.0);
        plugin.params[0].min = 20.0;
        plugin.params[0].max = 20_000.0;
        plugin.params[0].unit = "ms".into();
        let params = plugin_params(&plugin);
        assert!(params[0].log);
        assert_eq!(params[0].unit, Unit::Suffix("ms"));
        assert_eq!(params[0].format(250.0), "250 ms");
    }

    #[test]
    fn same_list_is_made_one_time() {
        let a = plugin_params(&plugin(2.0));
        let b = plugin_params(&plugin(2.0));
        assert!(std::ptr::eq(a, b));
    }

    #[test]
    fn model_params_use_plugin_list_for_plugins() {
        let mut device = DeviceModel {
            old_ranges: false,
            modulation: Vec::new(),
            modulator: None,
            sidechain: None,
            id: DeviceId(1),
            kind: DeviceKind::Plugin,
            params: vec![0.0, 1.0],
            bypass: false,
            plugin: Some(plugin(2.0)),
            rack: None,
            impulse: None,
            patch: None,
        };
        assert_eq!(model_params(&device).len(), 2);
        device.plugin = None;
        assert!(model_params(&device).is_empty());
        device.kind = DeviceKind::Utility;
        assert_eq!(model_params(&device), device_params(DeviceKind::Utility));
    }

    #[test]
    fn missing_plugin_passes_the_signal() {
        let mut device = MissingPlugin;
        assert_eq!(device.process(0.25, -0.5), (0.25, -0.5));
        assert_eq!(device.next_frame(), (0.0, 0.0));
    }

    /// Phase 219: the window gives steps only to the values whose meaning it knows.
    #[test]
    fn only_a_synth_of_sounder_has_steps_from_its_units() {
        let mut other = plugin(4.0);
        assert!(plugin_params(&other).iter().all(|p| p.snap == Snap::Free));
        other.id = "org.sounder.mono".into();
        let own = plugin_params(&other).iter().zip(&other.params);
        for (info, param) in own {
            let row = [Snap::Auto, Snap::Whole][usize::from(param.stepped)];
            assert_eq!(info.snap, row, "{}", info.name);
        }
        assert!(!is_own_synth("org.sounder.test.gain"));
    }
}
