//! The loudness target of an export: one gain for the full file.
//!
//! The export renders the mix, measures it, and then writes the file with one
//! constant gain. There is no limiter in this step: the balance and the
//! dynamics of the mix stay. If the gain for the loudness brings the true peak
//! over its limit, the limit wins, and the result tells how much is missing.

use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use sounder_engine::Loudness;

/// The range of the loudness target in LUFS.
pub const LUFS_RANGE: (f32, f32) = (-36.0, -3.0);

/// The range of the true peak limit in dBTP.
pub const TRUE_PEAK_RANGE: (f32, f32) = (-12.0, 0.0);

/// A difference to the target up to this many dB counts as reached.
const TOLERANCE_DB: f32 = 0.05;

/// A true peak up to this many dB over the limit is a rounding error of the gain.
const PEAK_TOLERANCE_DB: f32 = 0.005;

/// The most passes that write the file. Only an encoder needs more than one or two.
pub(super) const MAX_PASSES: usize = 5;

/// The loudness that an export aims at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LoudnessTarget {
    /// The integrated loudness in LUFS.
    pub lufs: f32,
    /// The highest true peak in dBTP. It wins over the loudness.
    pub true_peak: f32,
}

impl Default for LoudnessTarget {
    fn default() -> Self {
        Self {
            lufs: -9.0,
            true_peak: -1.0,
        }
    }
}

impl LoudnessTarget {
    /// Make a target from the values of a command.
    ///
    /// # Errors
    ///
    /// Gives a message for a true peak without a loudness and for a value out of its range.
    pub fn from_values(lufs: Option<f32>, true_peak: Option<f32>) -> Result<Option<Self>, String> {
        let Some(lufs) = lufs else {
            return match true_peak {
                Some(_) => Err("The true peak limit needs a loudness target too.".into()),
                None => Ok(None),
            };
        };
        let true_peak = true_peak.unwrap_or(Self::default().true_peak);
        for (value, (low, high), what) in [
            (lufs, LUFS_RANGE, "loudness target must be"),
            (true_peak, TRUE_PEAK_RANGE, "true peak limit must be"),
        ] {
            if !(low..=high).contains(&value) {
                return Err(format!("The {what} {low:.0} to {high:.0}."));
            }
        }
        Ok(Some(Self { lufs, true_peak }))
    }

    /// Give the gain in dB that brings a mix to the target. The true peak
    /// limits it. A mix without a loudness (silence, under 0.4 s) gets no gain.
    pub(super) fn gain_db(&self, mix: &Loudness) -> f32 {
        if !mix.integrated.is_finite() || !mix.true_peak.is_finite() {
            return 0.0;
        }
        (self.lufs - mix.integrated).min(self.true_peak - mix.true_peak)
    }

    /// Give the change of the gain for the next pass from the measure of the
    /// file of pass `pass` (from 0), or `None` if the file is good.
    pub(super) fn correction_db(&self, file: &Loudness, pass: usize) -> Option<f32> {
        if !file.integrated.is_finite() || !file.true_peak.is_finite() {
            return None;
        }
        let over = file.true_peak - self.true_peak;
        if over > PEAK_TOLERANCE_DB {
            // An encoder adds other peaks at each level: go a little lower.
            return Some(-over - 0.02);
        }
        // A louder mix can have more parts over the gate of the measure. One
        // pass repairs it. More passes could go up and down.
        let change = (self.lufs - file.integrated).min(-over);
        (pass == 0 && change.abs() > TOLERANCE_DB).then_some(change)
    }
}

/// What a loudness target did.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LoudnessResult {
    /// The target.
    pub target: LoudnessTarget,
    /// The gain of the file in dB.
    pub gain_db: f32,
    /// The loudness of the mix with the gain. For an MP3 mix it is the
    /// measure of the decoded file.
    pub loudness: Loudness,
}

impl LoudnessResult {
    /// Give the dB that are missing to the loudness target, or 0 if the export reached it.
    pub fn missing_db(&self) -> f32 {
        let missing = self.target.lufs - self.loudness.integrated;
        if missing > TOLERANCE_DB { missing } else { 0.0 }
    }

    /// Give the result as text, for example `Loudness target -9.0 LUFS: reached
    /// with a gain of +2.3 dB.`
    pub fn text(&self) -> String {
        let LoudnessTarget { lufs, true_peak } = self.target;
        let gain = self.gain_db;
        if !self.loudness.integrated.is_finite() {
            return format!(
                "Loudness target {lufs:.1} LUFS: not reached. The mix is silent or too short \
                 to measure, so it has no gain."
            );
        }
        let missing = self.missing_db();
        if missing > 0.0 {
            return format!(
                "Loudness target {lufs:.1} LUFS: not reached, {missing:.1} dB are missing. The \
                 true peak limit of {true_peak:.1} dBTP keeps the gain at {gain:+.1} dB. A \
                 limiter or a clipper on the master makes room."
            );
        }
        format!("Loudness target {lufs:.1} LUFS: reached with a gain of {gain:+.1} dB.")
    }
}

/// A temporary file with the samples of a render. It goes away with the value.
pub(super) struct Spool {
    path: PathBuf,
    writer: BufWriter<File>,
}

impl Spool {
    /// Make the file next to `target`: the disk of the export has the room.
    pub(super) fn create(target: &Path) -> io::Result<Self> {
        let mut name = target.file_name().unwrap_or_default().to_owned();
        name.push(format!(".{}.render", std::process::id()));
        let path = target.with_file_name(name);
        let writer = BufWriter::new(File::create(&path)?);
        Ok(Self { path, writer })
    }

    pub(super) fn write(&mut self, samples: &[f32]) -> io::Result<()> {
        for sample in samples {
            self.writer.write_all(&sample.to_le_bytes())?;
        }
        Ok(())
    }

    /// Give all samples in blocks to `sink`.
    pub(super) fn read(
        &mut self,
        mut sink: impl FnMut(&mut [f32]) -> io::Result<()>,
    ) -> io::Result<()> {
        self.writer.flush()?;
        let mut reader = BufReader::new(File::open(&self.path)?);
        let mut bytes = vec![0_u8; 4 * 8_192];
        let mut samples = Vec::with_capacity(8_192);
        loop {
            // The file is a whole number of blocks, except its end.
            let mut filled = 0;
            while filled < bytes.len() {
                let count = reader.read(&mut bytes[filled..])?;
                if count == 0 {
                    break;
                }
                filled += count;
            }
            if filled == 0 {
                return Ok(());
            }
            samples.clear();
            let (parts, _) = bytes[..filled].as_chunks::<4>();
            samples.extend(parts.iter().map(|part| f32::from_le_bytes(*part)));
            sink(&mut samples)?;
        }
    }
}

impl Drop for Spool {
    fn drop(&mut self) {
        // A file that stays is only lost room on the disk.
        let _ = fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loudness(integrated: f32, true_peak: f32) -> Loudness {
        Loudness {
            integrated,
            true_peak,
            ..Loudness::default()
        }
    }

    #[test]
    fn the_true_peak_limits_the_gain() {
        let target = LoudnessTarget::default();
        assert_eq!(target.gain_db(&loudness(-14.0, -8.0)), 5.0);
        assert_eq!(target.gain_db(&loudness(-14.0, -3.0)), 2.0);
        assert_eq!(target.gain_db(&loudness(-7.0, -0.5)), -2.0);
        assert_eq!(target.gain_db(&loudness(f32::NEG_INFINITY, -3.0)), 0.0);
        // A quiet mix with a high peak goes down for the limit.
        assert_eq!(target.gain_db(&loudness(-20.0, 0.5)), -1.5);
    }

    #[test]
    fn the_passes_end_and_never_leave_a_peak_over_the_limit() {
        let target = LoudnessTarget::default();
        assert_eq!(target.correction_db(&loudness(-9.0, -2.0), 0), None);
        assert_eq!(target.correction_db(&loudness(-10.0, -1.0), 0), None);
        let up = target.correction_db(&loudness(-9.5, -2.0), 0).unwrap();
        assert!((up - 0.5).abs() < 1e-5);
        assert_eq!(target.correction_db(&loudness(-9.5, -2.0), 1), None);
        let over = target.correction_db(&loudness(-9.0, -0.5), 3).unwrap();
        assert!((over + 0.52).abs() < 1e-5);
    }

    #[test]
    fn values_make_a_target_or_a_message() {
        let make = LoudnessTarget::from_values;
        assert_eq!(make(None, None), Ok(None));
        assert_eq!(make(Some(-9.0), None), Ok(Some(LoudnessTarget::default())));
        assert!(make(None, Some(-1.0)).unwrap_err().contains("needs"));
        assert!(make(Some(9.0), None).unwrap_err().contains("-36 to -3"));
        assert!(
            make(Some(-9.0), Some(1.0))
                .unwrap_err()
                .contains("-12 to 0")
        );
        assert!(make(Some(f32::NAN), None).is_err());
    }

    #[test]
    fn the_text_tells_what_is_missing() {
        let result = |integrated, gain_db| LoudnessResult {
            target: LoudnessTarget::default(),
            gain_db,
            loudness: loudness(integrated, -1.0),
        };
        assert_eq!(
            result(-9.02, 2.31).text(),
            "Loudness target -9.0 LUFS: reached with a gain of +2.3 dB."
        );
        let text = result(-10.4, -0.5).text();
        assert!(
            text.contains("1.4 dB are missing") && text.contains("-0.5 dB"),
            "{text}"
        );
        assert!(result(f32::NEG_INFINITY, 0.0).text().contains("silent"));
    }

    #[test]
    fn the_spool_gives_the_samples_back_and_removes_its_file() {
        let folder = std::env::temp_dir();
        let target = folder.join(format!("sounder-spool-{}.wav", std::process::id()));
        let samples: Vec<f32> = (0..20_001).map(|n| (n as f32 * 0.1).sin()).collect();
        let mut spool = Spool::create(&target).unwrap();
        for part in samples.chunks(777) {
            spool.write(part).unwrap();
        }
        // More than one pass reads the same samples.
        for _ in 0..2 {
            let mut read = Vec::new();
            spool
                .read(|part| {
                    read.extend_from_slice(part);
                    Ok(())
                })
                .unwrap();
            assert!(read == samples);
        }
        let path = spool.path.clone();
        assert!(path.is_file());
        drop(spool);
        assert!(!path.exists() && !target.exists());
    }
}
