//! Screenshots of the window for checks without an X11 capture.
//!
//! Set `SOUNDER_SCREENSHOT=<file.png>` to save the window content as a PNG
//! file. The window takes the picture `SOUNDER_SCREENSHOT_DELAY` seconds after
//! the start (default 3). With `SOUNDER_SCREENSHOT_EXIT=1` the window closes
//! after the file is written. A project with unsaved changes then asks for a
//! save first. `SOUNDER_SCREENSHOT_EXIT=discard` closes without the question
//! and loses the changes. egui reads the pixels of its own frame, so other
//! windows that cover Sounder are never in the picture.
//!
//! Two more variables prepare the window for the picture:
//!
//! - `SOUNDER_CLIP` opens a clip in the clip editor: `midi` (the first MIDI
//!   slot clip on a track without a drum machine), `drums` (the first MIDI
//!   slot clip on a drum track), `timeline` (the first MIDI clip on the
//!   timeline), `audio` (the first audio clip on the timeline, also selected
//!   in the Arrangement view) or `<track>:<scene>` (for example `3:1`).
//! - `SOUNDER_PLAY=1` starts to play: the scene of the slot clip, else the arrangement.
//! - `SOUNDER_SYNTH_PAGE=<n>` shows the Devices tab and page `n` of the
//!   synth of the track of the `SOUNDER_CLIP` slot clip. Synth v2 (from 0):
//!   Osc, Mix, Filter, Env, LFO, Matrix, FX, Voice, Mod, Wave, Route. A
//!   Sounder synth plugin: its tabs from the left.
//! - `SOUNDER_KIT_RAIL=<source>` arms the Mod kit source `<source>` (for
//!   example `LFO 3`) of the synth of that track. `folded` folds its source
//!   rail.
//! - `SOUNDER_PRESETS=<text>` opens the preset browser of the synth header
//!   of that track with the text in its search field.
//! - `SOUNDER_WAVE_EDITOR=<osc>` opens the wavetable editor of oscillator
//!   `osc` (1 to 3) of the synth of the track of the `SOUNDER_CLIP` slot clip.
//! - `SOUNDER_BROWSE=<text>` puts the text into the search field of the browser
//!   and selects the first result, as Enter in the search field does. `<text>:compare`
//!   starts the compare of the candidates of the settings file instead.
//! - `SOUNDER_VIEW=clip` opens the `SOUNDER_CLIP` clip as a tab of the view tab bar.
//! - `SOUNDER_PATCH=<track>:<view>` opens the devices of the track as a tab
//!   and shows the view `panel`, `edit` (the panel editor) or `graph` of its
//!   Sounder Patch instrument and effects. `<track>:<view>:tab` opens the
//!   patch of the instrument as a tab instead.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{self, ColorImage};
use sounder_engine::TrackId;

use crate::controller::{ClipRef, Controller};

/// The default time from the start to the screenshot.
const DEFAULT_DELAY: Duration = Duration::from_secs(3);

/// How the window closes after a screenshot (`SOUNDER_SCREENSHOT_EXIT`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Exit {
    /// Close, with the save question for unsaved changes.
    Close,
    /// Close without the save question.
    Discard,
}

impl Exit {
    /// Read the value of `SOUNDER_SCREENSHOT_EXIT`: `discard`, or any other text for a close.
    fn parse(text: &str) -> Self {
        if text.trim().eq_ignore_ascii_case("discard") {
            Self::Discard
        } else {
            Self::Close
        }
    }
}

/// A screenshot that waits for its time.
pub struct Screenshot {
    path: PathBuf,
    at: Instant,
    /// How the window closes after the picture, or `None` (it stays open).
    exit: Option<Exit>,
    requested: bool,
    /// Set by the screenshot callback when the file is written.
    done: Arc<AtomicBool>,
}

impl Screenshot {
    /// Read the environment variables. Give `None` if no screenshot is asked for.
    pub fn from_env() -> Option<Self> {
        let path = PathBuf::from(std::env::var_os("SOUNDER_SCREENSHOT")?);
        let delay = std::env::var("SOUNDER_SCREENSHOT_DELAY")
            .ok()
            .and_then(|text| text.parse::<f64>().ok())
            .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
            .map_or(DEFAULT_DELAY, Duration::from_secs_f64);
        Some(Self {
            path,
            at: Instant::now() + delay,
            exit: std::env::var("SOUNDER_SCREENSHOT_EXIT")
                .ok()
                .map(|text| Exit::parse(&text)),
            requested: false,
            done: Arc::new(AtomicBool::new(false)),
        })
    }

    /// Ask egui for the picture when the time comes, and close the window
    /// after the file is written if the user asked for it.
    ///
    /// Gives `true` when the window closes without the save question.
    pub fn update(&mut self, ctx: &egui::Context) -> bool {
        if !self.requested {
            if Instant::now() < self.at {
                ctx.request_repaint_after(Duration::from_millis(100));
                return false;
            }
            self.requested = true;
            let path = self.path.clone();
            let done = Arc::clone(&self.done);
            ctx.request_screenshot(move |image| {
                if let Err(error) = write_png(&path, &image) {
                    tracing::error!("{error}");
                } else {
                    tracing::info!("screenshot written to {}", path.display());
                }
                done.store(true, Ordering::Release);
            });
        }
        if !self.done.load(Ordering::Acquire) {
            ctx.request_repaint_after(Duration::from_millis(50));
            return false;
        }
        match self.exit {
            Some(exit) => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                exit == Exit::Discard
            }
            None => false,
        }
    }
}

/// Read `<track ID>:<pad>` of `SOUNDER_SWAP_PAD`. The first pad is 1.
fn parse_pad(text: &str) -> Option<(TrackId, usize)> {
    let (track, pad) = text.split_once(':')?;
    Some((
        TrackId(track.parse().ok()?),
        pad.parse::<usize>().ok()?.checked_sub(1)?,
    ))
}

/// Read `<track>:<view>[:tab]` of `SOUNDER_PATCH`, for example `1:graph:tab`.
fn parse_patch(text: &str) -> Option<(TrackId, super::patch_editor::View, bool)> {
    use super::patch_editor::View;
    let mut parts = text.split(':').map(str::trim);
    let track = TrackId(parts.next()?.parse().ok()?);
    let view = match parts.next()? {
        "panel" => View::Panel,
        "edit" => View::EditPanel,
        "graph" => View::Graph,
        _ => return None,
    };
    Some((track, view, parts.next() == Some("tab")))
}

/// What the window does at the start for a screenshot: open a clip and play.
pub struct Startup {
    /// The clip choice of `SOUNDER_CLIP`, or `None`.
    pub clip: Option<String>,
    /// Tells if `SOUNDER_PLAY` asks to play.
    pub play: bool,
    /// The synth page of `SOUNDER_SYNTH_PAGE`, or `None`.
    pub synth_page: Option<usize>,
    /// The armed source or `folded` of `SOUNDER_KIT_RAIL`, or `None`.
    pub kit_rail: Option<String>,
    /// The search of the preset browser of `SOUNDER_PRESETS`, or `None`.
    pub presets: Option<String>,
    /// The browser search of `SOUNDER_BROWSE`, or `None`.
    pub browse: Option<String>,
    /// The drum pad whose hot-swap starts (`SOUNDER_SWAP_PAD`, a track ID and a pad
    /// number, for example `3:1`).
    pub swap_pad: Option<(TrackId, usize)>,
    /// Tells if `SOUNDER_AGAIN` asks for an "Again" on the clip of `SOUNDER_CLIP`.
    pub again: bool,
    /// The minutes of listening and the reference file of `SOUNDER_MONITOR`, or `None`.
    pub monitor: Option<(u64, Option<PathBuf>)>,
    /// The oscillator (from 0) of `SOUNDER_WAVE_EDITOR`, or `None`.
    pub wave_editor: Option<usize>,
    /// Tells if `SOUNDER_VIEW=clip` asks for the clip of `SOUNDER_CLIP` as a tab.
    pub clip_tab: bool,
    /// The track, the patch view and the patch tab choice of `SOUNDER_PATCH`, or `None`.
    pub patch: Option<(TrackId, super::patch_editor::View, bool)>,
}

impl Startup {
    /// Read the environment variables. Give `None` if they ask for nothing.
    pub fn from_env() -> Option<Self> {
        let clip = std::env::var("SOUNDER_CLIP").ok();
        let play = std::env::var_os("SOUNDER_PLAY").is_some();
        let synth_page = std::env::var("SOUNDER_SYNTH_PAGE")
            .ok()
            .and_then(|page| page.parse().ok());
        let browse = std::env::var("SOUNDER_BROWSE").ok();
        let swap_pad = std::env::var("SOUNDER_SWAP_PAD").ok();
        let swap_pad = swap_pad.as_deref().and_then(parse_pad);
        let presets = std::env::var("SOUNDER_PRESETS").ok();
        let kit_rail = std::env::var("SOUNDER_KIT_RAIL").ok();
        let wave_editor = std::env::var("SOUNDER_WAVE_EDITOR")
            .ok()
            .and_then(|osc| osc.parse::<usize>().ok()?.checked_sub(1));
        let clip_tab = std::env::var("SOUNDER_VIEW").is_ok_and(|view| view == "clip");
        let patch = std::env::var("SOUNDER_PATCH")
            .ok()
            .and_then(|text| parse_patch(&text));
        let monitor = std::env::var("SOUNDER_MONITOR").ok();
        let monitor = monitor.as_deref().and_then(parse_monitor);
        let any = clip.is_some() || play || synth_page.is_some() || browse.is_some();
        (any || monitor.is_some() || patch.is_some() || swap_pad.is_some()).then_some(Self {
            clip,
            play,
            synth_page,
            kit_rail,
            presets,
            browse,
            swap_pad,
            again: std::env::var_os("SOUNDER_AGAIN").is_some(),
            monitor,
            wave_editor,
            clip_tab,
            patch,
        })
    }

    /// Find the clip of the choice in the project, or `None`.
    pub fn find_clip(&self, controller: &Controller) -> Option<ClipRef> {
        let choice = self.clip.as_deref()?;
        let project = controller.project();
        let first_slot = |drums: bool| {
            project.tracks().iter().find_map(|track| {
                if controller.pad_notes(track.id).is_some() != drums {
                    return None;
                }
                let scene = track
                    .slots
                    .iter()
                    .position(|s| s.as_ref().is_some_and(|s| s.clip.midi().is_some()))?;
                Some(ClipRef::Slot(track.id, scene))
            })
        };
        match choice {
            "midi" => first_slot(false),
            "drums" => first_slot(true),
            "timeline" | "audio" => project.tracks().iter().find_map(|track| {
                track
                    .clips
                    .iter()
                    .find(|c| {
                        matches!(c.content, sounder_model::TimelineContent::Midi(_))
                            == (choice == "timeline")
                    })
                    .map(|c| ClipRef::Timeline(c.id))
            }),
            other => {
                let (track, scene) = other.split_once(':')?;
                let track = TrackId(track.trim().parse().ok()?);
                let scene = scene.trim().parse::<usize>().ok()?.checked_sub(1)?;
                Some(ClipRef::Slot(track, scene))
            }
        }
    }
}

/// Read `72` or `72:/songs/a.wav`: the minutes of listening and the reference file.
fn parse_monitor(text: &str) -> Option<(u64, Option<PathBuf>)> {
    let (minutes, file) = match text.split_once(':') {
        Some((minutes, file)) => (minutes, Some(PathBuf::from(file))),
        None => (text, None),
    };
    Some((minutes.trim().parse().ok()?, file))
}

/// Write an image as an 8-bit RGBA PNG file.
fn write_png(path: &Path, image: &ColorImage) -> Result<(), String> {
    let data = encode_png(image)?;
    std::fs::write(path, data).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Encode an image as an 8-bit RGBA PNG file in memory.
///
/// # Errors
///
/// Gives a message if the encoder fails.
pub fn encode_png(image: &ColorImage) -> Result<Vec<u8>, String> {
    let [width, height] = image.resolution();
    let mut data = Vec::new();
    let mut encoder = png::Encoder::new(&mut data, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let pixels: Vec<u8> = image
        .pixels()
        .iter()
        .flat_map(|pixel| pixel.to_srgba_unmultiplied())
        .collect();
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(&pixels))
        .map_err(|e| format!("cannot encode the screenshot: {e}"))?;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_discard_needs_the_word() {
        assert_eq!(Exit::parse("discard"), Exit::Discard);
        assert_eq!(Exit::parse(" Discard "), Exit::Discard);
        assert_eq!(Exit::parse("1"), Exit::Close);
    }

    #[test]
    fn a_monitor_is_minutes_and_a_file() {
        assert_eq!(parse_monitor("72"), Some((72, None)));
        assert_eq!(
            parse_monitor("5:/songs/a:b.wav"),
            Some((5, Some("/songs/a:b.wav".into())))
        );
        assert_eq!(parse_monitor("on"), None);
    }

    #[test]
    fn a_pad_is_a_track_and_a_number_from_one() {
        assert_eq!(parse_pad("3:1"), Some((TrackId(3), 0)));
        assert_eq!(parse_pad("3:0"), None);
        assert_eq!(parse_pad("3"), None);
    }
}
