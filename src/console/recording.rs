//! Recordings: the arrangement, the clip slots and the overdub.

use super::args::parse_number;
use crate::controller::RecordLength;

/// Read the optional length of a slot recording: bars, `open`, or nothing for the
/// length of the scene.
pub(super) fn parse_record_length(rest: &[&str]) -> Result<RecordLength, String> {
    Ok(match rest.first() {
        None => RecordLength::Line,
        Some(&"open") => RecordLength::Open,
        Some(bars) => RecordLength::Bars(parse_number(bars)?),
    })
}
