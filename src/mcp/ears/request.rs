//! The common inputs of the renders: the range, the tail, the size of the pictures and the
//! limits.

use std::path::PathBuf;

use sounder_core::time::TICKS_PER_QUARTER;
use sounder_io::export::{FileType, WavFormat};

use crate::controller::Controller;
use crate::mcp::hearing::BarClock;
use crate::mcp::tools;
use crate::project_io::{EXPORT_RATE, ExportContent, ExportRange, ExportRequest, range_ticks};

/// The longest tail of a render in seconds.
pub(super) const MAX_TAIL_SECONDS: f64 = 10.0;

/// Check that a render is at most [`tools::MAX_RENDER_SECONDS`] long.
pub(in crate::mcp) fn check_render_length(
    c: &Controller,
    range: ExportRange,
    content: ExportContent,
    tail: f64,
) -> Result<(), String> {
    let seconds_per_tick = 60.0 / c.settings().tempo / f64::from(TICKS_PER_QUARTER);
    let seconds = match content {
        ExportContent::SessionClips => {
            let clips = c
                .project()
                .tracks()
                .iter()
                .flat_map(|t| t.slots.iter().flatten())
                .count();
            if clips > tools::MAX_RENDER_CLIPS {
                return Err(format!(
                    "At most {} session clips in one render.",
                    tools::MAX_RENDER_CLIPS
                ));
            }
            // Each slot clip renders one time: the files together hold all lengths.
            crate::project_io::session_clips_ticks(c.project(), c.settings().tempo)
                * seconds_per_tick
        }
        _ => {
            let (start, end) = range_ticks(c.project(), c.settings(), range);
            (end - start) * seconds_per_tick
        }
    };
    if seconds + tail > tools::MAX_RENDER_SECONDS {
        return Err(format!(
            "The render is {:.0} s long. At most {:.0} s: render a range of bars.",
            seconds + tail,
            tools::MAX_RENDER_SECONDS
        ));
    }
    Ok(())
}

/// The default and the limits of the picture size in pixels.
const WIDTH: (u32, u32, u32) = (1_200, 400, 2_400);

pub(super) const HEIGHT: (u32, u32, u32) = (520, 240, 1_400);

/// Read a range text: `all`, `loop` or bars such as `5-8`.
pub(in crate::mcp) fn range_of(text: Option<&str>) -> Result<(ExportRange, String), String> {
    let text = text.unwrap_or("all");
    let range = ExportRange::parse(text)
        .ok_or_else(|| format!("`{text}` is not a range. Use all, loop or bars such as 5-8."))?;
    let name = match range {
        ExportRange::Arrangement => "all".to_owned(),
        ExportRange::Loop => "loop".to_owned(),
        ExportRange::Bars(a, b) => format!("bars {a}-{b}"),
        ExportRange::Ticks(a, b) => format!("ticks {a}-{b}"),
    };
    Ok((range, name))
}

/// Check a tail length in seconds.
pub(in crate::mcp) fn tail_of(tail: Option<f64>, default: f64) -> Result<f64, String> {
    let tail = tail.unwrap_or(default);
    if (0.0..=MAX_TAIL_SECONDS).contains(&tail) {
        Ok(tail)
    } else {
        Err(format!("The tail must be 0 to {MAX_TAIL_SECONDS} seconds."))
    }
}

/// Give the picture size from the input, with the defaults and the limits.
pub(in crate::mcp) fn size_of(width: Option<u32>, height: Option<u32>) -> (usize, usize) {
    let w = width.unwrap_or(WIDTH.0).clamp(WIDTH.1, WIDTH.2);
    let h = height.unwrap_or(HEIGHT.0).clamp(HEIGHT.1, HEIGHT.2);
    (w as usize, h as usize)
}

/// Give the sample rate of the renders.
pub(in crate::mcp) fn rate_of(c: &Controller) -> u32 {
    c.sample_rate().unwrap_or(EXPORT_RATE)
}

/// Give the bar grid of a render that starts at `start_tick`.
pub(in crate::mcp) fn clock_at(c: &Controller, start_tick: f64) -> BarClock {
    let rate = f64::from(rate_of(c));
    BarClock::new(
        c.tempo_timeline(rate),
        rate,
        start_tick,
        &c.project().song().locators,
    )
}

/// Give the request of a WAV render of the mix.
pub(in crate::mcp) fn request(
    path: PathBuf,
    range: ExportRange,
    tail: f64,
    content: ExportContent,
) -> ExportRequest {
    ExportRequest {
        path,
        file_type: FileType::Wav,
        format: WavFormat::Float32,
        dither: false,
        range,
        tail_seconds: tail,
        content,
        mp3: Default::default(),
        target: None,
    }
}
