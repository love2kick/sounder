//! The values of the MIDI effects: how an effect reads one, and small helpers for pitches.

use sounder_dsp::ParamInfo;

/// Give parameter `index` of `params`, or the default of `info` if the list is short: an older
/// project has fewer values.
#[inline]
pub(super) fn param(params: &[f32], info: &[ParamInfo], index: usize) -> f32 {
    info[index].clamp(params.get(index).copied().unwrap_or(info[index].default))
}

/// Give the step of a parameter with steps.
#[inline]
pub(super) fn step(params: &[f32], info: &[ParamInfo], index: usize) -> usize {
    param(params, info, index) as usize
}

/// Give a parameter that is a whole number.
#[inline]
pub(super) fn whole(params: &[f32], info: &[ParamInfo], index: usize) -> i32 {
    param(params, info, index).round() as i32
}

/// Give a note number in the MIDI range, or `None`.
#[inline]
pub(super) fn shifted(pitch: u8, semitones: i32) -> Option<u8> {
    u8::try_from(i32::from(pitch) + semitones)
        .ok()
        .filter(|p| *p < 128)
}

/// Give a velocity times `part`. The part 1 changes nothing, and a note keeps at least 1.
#[inline]
pub(super) fn scaled(velocity: u8, part: f32) -> u8 {
    (f32::from(velocity) * part).round().clamp(1.0, 127.0) as u8
}

/// The bit of a pitch in a set of pitches.
#[inline]
pub(super) fn bit(pitch: u8) -> u128 {
    1 << (pitch & 0x7f)
}
