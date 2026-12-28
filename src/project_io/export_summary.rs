//! The result of an export and its warnings.

use std::path::PathBuf;

use sounder_model::Project;

use super::export_request::LOSSY_TRUE_PEAK_DBTP;
use super::loudness::LoudnessResult;

/// The result of an export.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportSummary {
    /// The files that the export wrote.
    pub files: Vec<PathBuf>,
    /// The length of the audio in all files, in seconds.
    pub seconds: f64,
    /// The time that the export took, in seconds.
    pub elapsed: f64,
    /// The number of threads that rendered the files.
    pub threads: usize,
    /// The loudness of the mix file (integrated loudness and true peak), or
    /// `None` for stems and session clips. For an MP3 it is the measure of the
    /// decoded file (D127).
    pub loudness: Option<sounder_engine::Loudness>,
    /// The loudness of an MP3 mix before the encoder (after the margin), or
    /// `None` for other files.
    pub encoder_input: Option<sounder_engine::Loudness>,
    /// The margin of an MP3 export in dB (see [`super::Mp3Options::margin_db`]), 0 for other files.
    pub margin_db: f32,
    /// What the loudness target did, or `None` without a target.
    pub target: Option<LoudnessResult>,
    /// The number of files with samples over 0 dBFS that the file format cuts.
    /// The text of a loudness target tells it (see [`ExportSummary::target_text`]).
    pub clipped_files: usize,
    /// The warning about muted or soloed drum pads (see [`silent_pads_warning`]).
    pub silent_pads: Option<String>,
}

/// Give the mutes and the solos of the pads of a drum machine as text, for
/// example "pads 3, 5 muted, pad 1 soloed", or `None` if all pads play.
pub fn pad_mutes_text(instrument: &sounder_model::InstrumentModel) -> Option<String> {
    if instrument.kind != sounder_model::InstrumentKind::Drums {
        return None;
    }
    let mutes = sounder_dsp::drums::PadMutes::of(&instrument.params);
    let list = |on: &[bool], state: &str| {
        let pads: Vec<String> = (on.iter().zip(1..))
            .filter(|(on, _)| **on)
            .map(|(_, pad): (_, usize)| pad.to_string())
            .collect();
        let word = if pads.len() == 1 { "pad" } else { "pads" };
        (!pads.is_empty()).then(|| format!("{word} {} {state}", pads.join(", ")))
    };
    let parts: Vec<String> = [list(&mutes.muted, "muted"), list(&mutes.soloed, "soloed")]
        .into_iter()
        .flatten()
        .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// Give a warning that names the tracks with muted or soloed drum pads, or
/// `None` if all pads play. A frozen track has the mutes in its audio: its
/// original tells them.
pub fn silent_pads_warning(project: &Project) -> Option<String> {
    let tracks: Vec<String> = project
        .tracks()
        .iter()
        .filter_map(|track| {
            let original = project.frozen_original(track.id).unwrap_or(track);
            let text = pad_mutes_text(original.instrument.as_ref()?)?;
            Some(format!("{} {} ({text})", track.id, track.name))
        })
        .collect();
    (!tracks.is_empty()).then(|| {
        format!(
            "Some drum pads are silent through a mute or a solo: {}.",
            tracks.join("; ")
        )
    })
}

impl ExportSummary {
    /// Give a warning when the encoder put the true peak of an MP3 mix over
    /// -1 dBTP and over the true peak of the mix (the limiter ceiling), with
    /// the margin that keeps that true peak (or -1 dBTP).
    ///
    /// An export with a loudness target has no warning: its gain already
    /// follows the peaks of the decoded file.
    pub fn lossy_warning(&self) -> Option<String> {
        if self.target.is_some() {
            return None;
        }
        let decoded = self.loudness?.true_peak;
        let input = self.encoder_input?.true_peak;
        // The true peak of the mix before the margin.
        let target = (input + self.margin_db).min(LOSSY_TRUE_PEAK_DBTP);
        if !(decoded > LOSSY_TRUE_PEAK_DBTP && decoded > target + 0.05) {
            return None;
        }
        let margin = self.margin_db + ((decoded - target) * 10.0 - 0.01).ceil() / 10.0;
        Some(format!(
            "The MP3 true peak is {decoded:.1} dBTP: the encoder added {:.1} dB over its \
             input ({input:.1} dBTP). Export again with margin={margin:.1} for a true peak \
             near {target:.1} dBTP.",
            decoded - input
        ))
    }

    /// Give the text of the loudness target: if the export reached it, and a
    /// warning for files that clip. `None` without a target.
    pub fn target_text(&self) -> Option<String> {
        let mut text = self.target?.text();
        if self.clipped_files > 0 {
            text.push_str(&format!(
                " Warning: {} file(s) go over 0 dBFS and clip. Export 32-bit float WAV files, \
                 or use a lower target.",
                self.clipped_files
            ));
        }
        Some(text)
    }

    /// The speed of the export as a multiple of real time.
    pub fn speed(&self) -> f64 {
        self.seconds / self.elapsed.max(1e-6)
    }
}
