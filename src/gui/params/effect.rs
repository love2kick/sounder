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
    let find = |wanted: &str| {
        infos
            .iter()
            .position(|p| p.name.eq_ignore_ascii_case(wanted))
            .map(|i| {
                (
                    &infos[i],
                    values.get(i).copied().unwrap_or(infos[i].default),
                )
            })
    };
    for suffix in ["time", "rate"] {
        if let Some(prefix) = name.strip_suffix(suffix)
            && let Some((sync, value)) = find(&format!("{prefix}sync"))
            && !sync.steps.is_empty()
            && value >= 1.0
        {
            return true;
        }
    }
    if matches!(name.as_str(), "delay" | "fade in")
        && find("retrigger").is_some_and(|(_, value)| value < 1.0)
    {
        return true;
    }
    if let Some((_, unit)) = find("unit").filter(|(info, _)| info.steps == ["Note", "Time"])
        && (unit < 0.5 && name == "time"
            || unit >= 0.5 && matches!(name.as_str(), "length" | "gate"))
    {
        return true;
    }
    // `Table detune` follows `Table unison`, the other detunes follow `Unison`.
    let own_unison = name
        .strip_suffix("detune")
        .and_then(|prefix| find(&format!("{prefix}unison")));
    if name.contains("detune")
        && let Some((unison, value)) = own_unison.or_else(|| find("unison"))
        && unison
            .format(value)
            .parse::<f32>()
            .is_ok_and(|voices| voices <= 1.0)
    {
        return true;
    }
    let has_modes = infos.iter().any(|p| {
        let bytes = p.name.as_bytes();
        bytes.len() > 5 && bytes[bytes.len() - 5..].eq_ignore_ascii_case(b" mode")
    });
    let words: Vec<&str> = if has_modes {
        name.split(' ').collect()
    } else {
        Vec::new()
    };
    for end in 1..words.len() {
        let prefix = words[..end].join(" ");
        if let Some((mode, value)) = find(&format!("{prefix} mode"))
            && name != format!("{prefix} mode")
            && mode.steps.first() == Some(&"Off")
            && value < 0.5
        {
            return true;
        }
    }
    if name.contains(" depth ")
        && let Some((warp, value)) = find(&name.replace(" depth ", " warp "))
        && warp.steps.first() == Some(&"Off")
        && value < 0.5
    {
        return true;
    }
    if name.starts_with("osc 2")
        && let Some((oscillators, value)) = find("oscillators")
        && oscillators.format(value) == "Single"
    {
        return true;
    }
    false
}
