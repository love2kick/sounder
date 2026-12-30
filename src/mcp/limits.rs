//! The message for values that a tool put to the limit of their range.

use sounder_dsp::param::{ParamInfo, Unit};

use crate::controller::{Controller, NoticeKind, ValueScale};

/// Give the message for the `given` values of the target `name` that are
/// outside the range of `scale`, or `None` if all are in it. One message holds
/// for all values, however many points a call writes.
pub(super) fn limit_message(name: &str, scale: ValueScale, given: &[f32]) -> Option<String> {
    let outside: Vec<f32> = given
        .iter()
        .copied()
        .filter(|value| is_outside(scale, *value))
        .collect();
    let (low, high) = scale.range();
    let range = format!("{} to {}", scale.format(low), scale.format(high));
    let hint = match scale {
        ValueScale::Gain => " A number is a linear gain: write `-6db` for a level in dB.",
        _ => "",
    };
    let used = |value: f32| scale.format(scale.clamp(value));
    match outside.as_slice() {
        [] => None,
        [value] => Some(format!(
            "{name}: {} is outside the range {range}. Sounder used {}.{hint}",
            text_of(scale, *value),
            used(*value),
        )),
        [first, ..] => {
            let lowest = outside.iter().copied().fold(*first, f32::min);
            let highest = outside.iter().copied().fold(*first, f32::max);
            let example = |value: f32| format!("{} → {}", text_of(scale, value), used(value));
            let mut examples = example(lowest);
            if highest != lowest {
                examples.push_str(", ");
                examples.push_str(&example(highest));
            }
            Some(format!(
                "{name}: {} of {} values are outside the range {range}. Sounder used the \
                 nearest limit ({examples}).{hint}",
                outside.len(),
                given.len(),
            ))
        }
    }
}

/// Put the message of [`limit_message`] into the messages of the call.
pub(super) fn tell_limits(c: &mut Controller, name: &str, scale: ValueScale, given: &[f32]) {
    if let Some(text) = limit_message(name, scale, given) {
        c.notice(NoticeKind::Info, text);
    }
}

/// Tell if `value` is outside the range of `scale`. A value whose text is the
/// text of the limit is not: an agent can write a rounded text back.
fn is_outside(scale: ValueScale, value: f32) -> bool {
    let (low, high) = scale.range();
    let value = if is_whole(scale) {
        value.round()
    } else {
        value
    };
    !(low..=high).contains(&value) && text_of(scale, value) != scale.format(scale.clamp(value))
}

/// Tell if the scale has whole numbers, whose texts have no value outside the range.
fn is_whole(scale: ValueScale) -> bool {
    match scale {
        ValueScale::Toggle => true,
        ValueScale::Param(ParamInfo { steps, unit, .. }) => {
            !steps.is_empty() || *unit == Unit::Note
        }
        ValueScale::Gain | ValueScale::Pan => false,
    }
}

/// Give a value that can be outside the range as text.
fn text_of(scale: ValueScale, value: f32) -> String {
    if is_whole(scale) || (scale == ValueScale::Gain && value < 0.0) {
        value.to_string()
    } else {
        scale.format(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static CEILING: ParamInfo = ParamInfo::linear("Gain", 0.0, 24.0, 0.0, Unit::Decibels);
    static MODE: ParamInfo = ParamInfo::stepped("Mode", &["Off", "On", "Auto"], 0);

    #[test]
    fn one_value_gives_its_name_the_value_the_limit_and_the_range() {
        let scale = ValueScale::Param(&CEILING);
        assert_eq!(
            limit_message("Gain", scale, &[-8.0]).unwrap(),
            "Gain: -8.0 dB is outside the range 0.0 dB to 24.0 dB. Sounder used 0.0 dB."
        );
        assert_eq!(limit_message("Gain", scale, &[0.0, 24.0]), None);
        // The text of the limit itself, with a rounding error.
        assert_eq!(limit_message("Gain", scale, &[24.000_01]), None);
    }

    #[test]
    fn many_values_give_one_message() {
        let text = limit_message(
            "Gain",
            ValueScale::Param(&CEILING),
            &[-8.0, 3.0, 30.0, -2.0],
        );
        assert_eq!(
            text.unwrap(),
            "Gain: 3 of 4 values are outside the range 0.0 dB to 24.0 dB. Sounder used the \
             nearest limit (-8.0 dB → 0.0 dB, 30.0 dB → 24.0 dB)."
        );
    }

    #[test]
    fn steps_switches_and_gains_name_the_given_number() {
        let steps = limit_message("Mode", ValueScale::Param(&MODE), &[7.0]).unwrap();
        assert_eq!(
            steps,
            "Mode: 7 is outside the range Off to Auto. Sounder used Auto."
        );
        assert_eq!(
            limit_message("Mode", ValueScale::Param(&MODE), &[1.6]),
            None
        );
        assert_eq!(limit_message("Mute", ValueScale::Toggle, &[0.7]), None);
        let gain = limit_message("Volume", ValueScale::Gain, &[-6.0]).unwrap();
        assert!(gain.starts_with("Volume: -6 is outside"), "{gain}");
        assert!(gain.ends_with("write `-6db` for a level in dB."), "{gain}");
    }
}
