//! The rules that tell which parameters have an effect with the values of now.

use sounder_dsp::ParamInfo;

/// Tell if the parameter `index` is the ceiling of a device with a "True
/// peak" switch that is on (the limiter in the true-peak mode).
pub(super) fn ceiling_is_true_peak(infos: &[ParamInfo], values: &[f32], index: usize) -> bool {
    infos.get(index).is_some_and(|i| i.name == "Ceiling")
        && infos
            .iter()
            .position(|i| i.name == "True peak")
            .and_then(|t| values.get(t))
            .is_some_and(|v| *v >= 0.5)
}

/// The parameters of a device with their values, for the rules.
struct Values<'a> {
    infos: &'a [ParamInfo],
    values: &'a [f32],
}

impl<'a> Values<'a> {
    /// Give the parameter with the name `wanted` and its value.
    fn find(&self, wanted: &str) -> Option<(&'a ParamInfo, f32)> {
        let index = self
            .infos
            .iter()
            .position(|p| p.name.eq_ignore_ascii_case(wanted))?;
        let info = &self.infos[index];
        Some((
            info,
            self.values.get(index).copied().unwrap_or(info.default),
        ))
    }

    /// Tell if the parameter with the name `wanted` starts with the step `Off` and has it now.
    fn is_off(&self, wanted: &str) -> bool {
        self.find(wanted)
            .is_some_and(|(info, value)| info.steps.first() == Some(&"Off") && value < 0.5)
    }

    /// `<x> time` and `<x> rate` have no effect while `<x> sync` follows the tempo.
    fn follows_tempo(&self, name: &str) -> bool {
        ["time", "rate"].iter().any(|suffix| {
            name.strip_suffix(suffix)
                .and_then(|prefix| self.find(&format!("{prefix}sync")))
                .is_some_and(|(sync, value)| !sync.steps.is_empty() && value >= 1.0)
        })
    }

    /// `Delay` and `Fade in` have no effect without `Retrigger`.
    fn has_no_start(&self, name: &str) -> bool {
        matches!(name, "delay" | "fade in")
            && self.find("retrigger").is_some_and(|(_, value)| value < 1.0)
    }

    /// `Time` has no effect in the unit `Note`, `Length` and `Gate` have none in `Time`.
    fn has_other_unit(&self, name: &str) -> bool {
        let unit = self
            .find("unit")
            .filter(|(info, _)| info.steps == ["Note", "Time"]);
        unit.is_some_and(|(_, unit)| {
            unit < 0.5 && name == "time" || unit >= 0.5 && matches!(name, "length" | "gate")
        })
    }

    /// A detune has no effect with one voice.
    fn has_one_voice(&self, name: &str) -> bool {
        if !name.contains("detune") {
            return false;
        }
        // `Table detune` follows `Table unison`, the other detunes follow `Unison`.
        let own_unison = name
            .strip_suffix("detune")
            .and_then(|prefix| self.find(&format!("{prefix}unison")));
        own_unison
            .or_else(|| self.find("unison"))
            .is_some_and(|(unison, value)| {
                let voices = unison.format(value).parse::<f32>();
                voices.is_ok_and(|voices| voices <= 1.0)
            })
    }

    /// `<x> …` has no effect while `<x> mode` is `Off`.
    fn has_mode_off(&self, name: &str) -> bool {
        let has_modes = self.infos.iter().any(|p| {
            let bytes = p.name.as_bytes();
            bytes.len() > 5 && bytes[bytes.len() - 5..].eq_ignore_ascii_case(b" mode")
        });
        if !has_modes {
            return false;
        }
        name.match_indices(' ').any(|(end, _)| {
            let mode = format!("{} mode", &name[..end]);
            name != mode && self.is_off(&mode)
        })
    }

    /// `<x> depth <n>` has no effect while `<x> warp <n>` is `Off`.
    fn has_warp_off(&self, name: &str) -> bool {
        name.contains(" depth ") && self.is_off(&name.replace(" depth ", " warp "))
    }

    /// `Osc 2 …` has no effect while `Oscillators` is `Single`.
    fn has_one_oscillator(&self, name: &str) -> bool {
        name.starts_with("osc 2")
            && self
                .find("oscillators")
                .is_some_and(|(info, value)| info.format(value) == "Single")
    }
}

/// Tell if parameter `index` has no effect with the current `values`.
///
/// The rules use the parameter names, so they work for the built-in devices
/// and for plugins with the same names:
/// - `<x> time` or `<x> rate` while `<x> sync` follows the tempo (not step 0).
/// - A detune while `Unison` is 1 voice (`<x> detune`: while `<x> unison` is
///   1 voice, if the synth has it).
/// - `<x> …` while `<x> mode` is `Off`.
/// - `<x> depth <n>` while `<x> warp <n>` is `Off` (a warp of Synth v2).
/// - `Delay` and `Fade in` while `Retrigger` is `Off` (an LFO).
/// - `Time` while `Unit` is `Note`, and `Length` and `Gate` while it is `Time` (the note length).
/// - `Osc 2 …` while `Oscillators` is `Single`.
pub fn inactive(infos: &[ParamInfo], values: &[f32], index: usize) -> bool {
    let name = infos[index].name.to_ascii_lowercase();
    let all = Values { infos, values };
    all.follows_tempo(&name)
        || all.has_no_start(&name)
        || all.has_other_unit(&name)
        || all.has_one_voice(&name)
        || all.has_mode_off(&name)
        || all.has_warp_off(&name)
        || all.has_one_oscillator(&name)
}
