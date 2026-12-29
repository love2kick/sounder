//! Tests of the value texts of all parameters: the devices, the modulators,
//! the MIDI effects, the instruments, the Sounder synths and the modules of
//! Sounder Patch.

use sounder_dsp::{ParamInfo, Unit};
use sounder_engine::{DeviceKind, InstrumentKind, device_params, instrument_params};
use sounder_model::{PluginFormat, PluginParam, PluginRef};
use sounder_patch::library::ModuleKind;
use sounder_synths::params::ParamSpec;

/// The number of values that the tests take from each range.
const VALUES: usize = 400;

/// Give the parameters of a synth as the program shows them.
pub fn synth_params(id: &str, specs: &[ParamSpec]) -> &'static [ParamInfo] {
    let params = specs.iter().map(|spec| PluginParam {
        id: spec.id,
        name: spec.name.into(),
        min: spec.min as f32,
        max: spec.max as f32,
        default: spec.default as f32,
        stepped: spec.is_stepped(),
        steps: spec.steps.iter().map(|&step| step.into()).collect(),
        unit: spec.unit.into(),
        module: String::new(),
    });
    sounder_engine::plugin_params(&PluginRef {
        id: id.into(),
        name: id.into(),
        vendor: String::new(),
        version: String::new(),
        params: params.collect(),
        state: None,
        favorites: Vec::new(),
        isolated: false,
        format: PluginFormat::Clap,
    })
}

/// Give all parameters with the name of their owner.
pub fn all_params() -> Vec<(String, &'static ParamInfo)> {
    let kinds = DeviceKind::ALL.into_iter().chain(DeviceKind::MIDI_EFFECTS);
    let devices = kinds.map(|kind| (kind.name().to_owned(), device_params(kind)));
    let instruments = [
        InstrumentKind::Synth,
        InstrumentKind::Synth2,
        InstrumentKind::Sampler,
        InstrumentKind::Drums,
    ];
    let instruments = instruments.map(|kind| (format!("{kind:?}"), instrument_params(kind)));
    let modules = ModuleKind::ALL.map(|kind| (format!("module {kind:?}"), kind.params()));
    let synths = [
        (sounder_sketch::ID, &sounder_sketch::PARAMS[..]),
        (sounder_mono::ID, &sounder_mono::PARAMS[..]),
        (sounder_mdrc::ID, &sounder_mdrc::PARAMS[..]),
        (sounder_supernova::ID, &sounder_supernova::PARAMS[..]),
        (sounder_fm6::ID, &sounder_fm6::PARAMS[..]),
        (sounder_workstation::ID, &sounder_workstation::PARAMS[..]),
    ]
    .map(|(id, specs)| (id.to_owned(), synth_params(id, specs)));
    devices
        .chain(instruments)
        .chain(modules)
        .chain(synths)
        .flat_map(|(owner, infos)| {
            let name = move |info: &'static ParamInfo| (format!("{owner}: {}", info.name), info);
            infos.iter().map(name)
        })
        .collect()
}

/// Give values over the full range of a parameter, with both ends.
pub fn values(info: &ParamInfo) -> impl Iterator<Item = f32> {
    (0..=VALUES).map(|n| info.from_normalized(n as f32 / VALUES as f32))
}

/// Give half of the last digit of a value text, in the stored unit.
fn rounding(info: &ParamInfo, text: &str) -> f32 {
    let number = text.split(' ').next().unwrap_or_default();
    let decimals = number.split_once('.').map_or(0, |(_, part)| part.len());
    let scale = match info.unit {
        Unit::Percent => 0.01,
        Unit::Hertz if text.ends_with("kHz") => 1_000.0,
        Unit::Seconds if text.ends_with("ms") => 0.001,
        _ => 1.0,
    };
    0.5 * scale * 10.0_f32.powi(-(decimals as i32))
}

/// RP-1 and RP-2: each text of the program reads back as the value that it
/// shows, within its last digit.
#[test]
fn each_value_text_reads_back() {
    for (name, info) in all_params() {
        for value in values(info) {
            let text = info.format(value);
            let read = info
                .parse(&text)
                .unwrap_or_else(|| panic!("{name}: `{text}` does not read"));
            let limit = rounding(info, &text) + value.abs() * 1e-5 + 1e-6;
            assert!(
                (read - value).abs() <= limit,
                "{name}: {value} `{text}` {read}"
            );
        }
    }
}

/// RP-1: a frequency of over 0 never shows as 0, and its text is at most 10 % off.
#[test]
fn slow_rates_show_their_value() {
    let rates = all_params().into_iter();
    let mut slow = 0;
    for (name, info) in rates.filter(|(_, info)| info.unit == Unit::Hertz) {
        slow += usize::from(info.min > 0.0 && info.min < 10.0);
        for value in values(info).filter(|value| *value > 0.0) {
            let text = info.format(value);
            let read = info.parse(&text).unwrap();
            assert!((read / value - 1.0).abs() < 0.1, "{name}: {value} `{text}`");
        }
    }
    assert!(slow > 20, "{slow} slow rates");
}

/// RP-2: the texts from before (`0.80`) keep their meaning for each amount,
/// and the percent with its sign, without it and the stored value agree.
#[test]
fn each_amount_reads_the_old_and_the_new_texts() {
    let amounts = all_params().into_iter();
    let amounts = amounts.filter(|(_, info)| info.unit == Unit::Percent);
    let mut count = 0;
    for (name, info) in amounts {
        count += 1;
        for value in values(info) {
            let read = info.parse(&format!("{value:.2}")).unwrap();
            assert!((read - value).abs() < 0.0051, "{name}: {value} {read}");
        }
        let half = info.clamp(0.5);
        for text in ["50 %", "50%", "50", "0.5"] {
            assert_eq!(info.parse(text), Some(half), "{name}: {text}");
        }
    }
    assert!(count > 200, "{count} amounts");
}

/// RP-2: a part from 0 to 1 shows percent. The list has the parameters that
/// are not an amount.
#[test]
fn no_part_shows_as_a_plain_number() {
    let plain: Vec<String> = all_params()
        .into_iter()
        .filter(|(_, info)| {
            info.unit == Unit::None && info.steps.is_empty() && info.min >= -1.0 && info.max <= 2.0
        })
        .map(|(name, _)| name)
        .collect();
    // The steps of the patch sequencer are signal values, as the inputs of the modules.
    let steps: Vec<String> = (1..=16)
        .map(|n| format!("module StepSeq: Step {n}"))
        .collect();
    assert_eq!(plain, steps);
}

/// The grid: a slow rate and an amount are not longer than `20.00 kHz`, which
/// fits the value cells.
#[test]
fn the_new_texts_fit_the_cell_of_a_frequency() {
    let longest = "20.00 kHz".len();
    for (name, info) in all_params() {
        if matches!(info.unit, Unit::Hertz | Unit::Percent) {
            for value in values(info) {
                let text = info.format(value);
                assert!(text.len() <= longest, "{name}: `{text}`");
            }
        }
    }
}

/// The steps of a drag for each value of the program: a hand that does not move changes nothing,
/// both ends can be reached, and the marks are sorted values inside of the range.
#[test]
fn the_steps_and_the_marks_fit_each_value() {
    for (name, info) in all_params() {
        if !info.steps.is_empty() {
            continue;
        }
        for part in [0.0, 0.123_4, 0.5, 0.876_5, 1.0] {
            let value = info.from_normalized(part);
            for fine in [false, true] {
                assert_eq!(info.step_toward(value, value, fine), value, "{name}");
                assert_eq!(info.step_toward(value, info.max, fine), info.max, "{name}");
                assert_eq!(info.step_toward(value, info.min, fine), info.min, "{name}");
                assert!(!info.short_text(value, fine).is_empty(), "{name}");
            }
        }
        let marks = info.marks();
        for mark in &marks {
            assert!(mark.value > info.min && mark.value < info.max, "{name}");
        }
        assert!(
            marks.windows(2).all(|two| two[0].value < two[1].value),
            "{name}"
        );
        assert!(
            marks.iter().filter(|mark| mark.strong).count() <= 1,
            "{name}"
        );
    }
}
