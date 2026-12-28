//! The mixer: levels, pans, mutes, return tracks and sends.

use super::args::parse_number;

/// The highest channel or send gain in dB.
pub(super) const MAX_CHANNEL_GAIN_DB: f32 = 12.0;

pub(super) fn parse_pan(value: &str) -> Result<f32, String> {
    let pan: f32 = parse_number(value)?;
    if !(-1.0..=1.0).contains(&pan) {
        return Err("The pan must be -1 (left) to 1 (right).".into());
    }
    Ok(pan)
}

pub(super) fn parse_pre_post(value: &str) -> Result<bool, String> {
    match value {
        "pre" => Ok(true),
        "post" => Ok(false),
        _ => Err(format!("Type `pre` or `post`, not `{value}`.")),
    }
}
