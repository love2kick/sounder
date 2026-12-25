//! The level of a preview: all files of the browser play at one loudness.
//!
//! [`PreviewLevel::measure`] reads the full buffer: call it from a worker thread.

use sounder_core::buffer::AudioBuffer;
use sounder_core::level::db_to_gain;
use sounder_dsp::analysis::{LOUDNESS_FLOOR, max_momentary_loudness};

/// The loudness of each preview in LUFS.
pub const TARGET_LOUDNESS: f32 = -16.0;

/// The largest peak of a preview: the peak of a full-scale file with [`FIXED_GAIN`].
pub const MAX_PEAK: f32 = 0.7;

/// The gain of a preview without equal loudness: a bit below the mix.
pub const FIXED_GAIN: f32 = MAX_PEAK;

/// The smallest and the largest change of a file in dB.
///
/// The largest one brings a file with its peaks at -30 dBFS to the target.
const RANGE_DB: std::ops::RangeInclusive<f32> = -24.0..=18.0;

/// The loudness and the peak of an audio file.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PreviewLevel {
    /// The loudness of the loudest 400 ms in LUFS, or `None` for silence.
    pub loudness: Option<f32>,
    /// The largest sample as a linear level.
    pub peak: f32,
}

impl PreviewLevel {
    /// Measure a buffer as the preview plays it: a mono file on both sides.
    ///
    /// A file shorter than 400 ms counts with silence after it. Thus a drum hit has the
    /// same value with and without a silent tail, as for the ear.
    pub fn measure(buffer: &AudioBuffer) -> Self {
        let channels: Vec<&[f32]> = (0..2).filter_map(|i| buffer.channel(i)).collect();
        let samples = channels.iter().flat_map(|c| c.iter());
        let peak = samples.fold(0.0_f32, |peak, x| peak.max(x.abs()));
        let loudness = max_momentary_loudness(&channels, buffer.sample_rate() as f32);
        // The same signal on two sides has two times the power.
        let sides = if channels.len() == 1 { 2.0_f64 } else { 1.0 };
        let loudness = (loudness > LOUDNESS_FLOOR && loudness.is_finite())
            .then(|| (loudness + 10.0 * sides.log10()) as f32);
        Self { loudness, peak }
    }

    /// Give the gain that brings the file to [`TARGET_LOUDNESS`], with a peak of at
    /// most [`MAX_PEAK`].
    pub fn gain(&self) -> f32 {
        let Some(loudness) = self.loudness else {
            return FIXED_GAIN;
        };
        let change = (TARGET_LOUDNESS - loudness).clamp(*RANGE_DB.start(), *RANGE_DB.end());
        let gain = db_to_gain(change);
        if self.peak * gain > MAX_PEAK {
            MAX_PEAK / self.peak
        } else {
            gain
        }
    }

    /// Give the loudness for people, for example "Loudness: -9.3 LUFS".
    pub fn text(&self) -> String {
        match self.loudness {
            Some(loudness) => format!("Loudness: {loudness:.1} LUFS"),
            None => "Loudness: silent".to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Give one second of a 1 kHz sine with the peak `db` in dBFS.
    fn sine(db: f32, channels: usize) -> AudioBuffer {
        let wave: Vec<f32> = (0..48_000)
            .map(|n| (n as f32 * std::f32::consts::TAU / 48.0).sin() * db_to_gain(db))
            .collect();
        AudioBuffer::new(48_000, vec![wave; channels])
    }

    /// Give the buffer with a gain.
    fn scaled(buffer: &AudioBuffer, gain: f32) -> AudioBuffer {
        let channels = (0..buffer.channel_count())
            .filter_map(|i| buffer.channel(i))
            .map(|c| c.iter().map(|x| x * gain).collect())
            .collect();
        AudioBuffer::new(buffer.sample_rate(), channels)
    }

    /// Acceptance test 2 of phase 191.
    #[test]
    fn quiet_and_loud_files_play_at_one_loudness() {
        for (db, channels) in [(-30.0, 2), (-3.0, 2), (-30.0, 1), (-3.0, 1)] {
            let file = sine(db, channels);
            let level = PreviewLevel::measure(&file);
            // A sine on both sides: its peak in dBFS is its loudness.
            assert!((level.loudness.unwrap() - db).abs() < 0.2, "{level:?}");
            let played = PreviewLevel::measure(&scaled(&file, level.gain()));
            let loudness = played.loudness.unwrap();
            assert!(
                (loudness - TARGET_LOUDNESS).abs() < 0.25,
                "{db}: {loudness}"
            );
            assert!(played.peak <= MAX_PEAK);
        }
    }

    #[test]
    fn the_peak_is_never_higher_than_the_peak_of_a_full_scale_file_before() {
        let mut click = vec![0.0; 100];
        click[10] = 1.0;
        let level = PreviewLevel::measure(&AudioBuffer::new(48_000, vec![click]));
        assert!((level.gain() - MAX_PEAK).abs() < 1e-6, "{level:?}");
        // A float file over full scale.
        let level = PreviewLevel {
            loudness: Some(-30.0),
            peak: 4.0,
        };
        assert!((level.gain() * 4.0 - MAX_PEAK).abs() < 1e-6);
    }

    #[test]
    fn silence_and_empty_files_keep_the_fixed_gain() {
        for channels in [vec![vec![0.0; 1_000]], vec![Vec::new()], Vec::new()] {
            let level = PreviewLevel::measure(&AudioBuffer::new(48_000, channels));
            assert_eq!(level.gain(), FIXED_GAIN);
            assert_eq!(level.text(), "Loudness: silent");
        }
    }

    /// A hit of 100 ms has one loudness with and without its silent tail.
    #[test]
    fn a_short_hit_has_the_loudness_of_the_hit_with_a_tail() {
        let hit: Vec<f32> = sine(-6.0, 1).channel(0).unwrap()[..4_800].to_vec();
        let mut tail = hit.clone();
        tail.resize(48_000, 0.0);
        let level = |wave| PreviewLevel::measure(&AudioBuffer::new(48_000, vec![wave]));
        let (short, long) = (level(hit), level(tail));
        let difference = short.loudness.unwrap() - long.loudness.unwrap();
        assert!(difference.abs() < 0.1, "{short:?} {long:?}");
    }

    /// The time of the decode and of the measure for a short kick and for 30 s of noise:
    /// `cargo test --release -- --ignored preview_measure_time --nocapture`.
    #[test]
    #[ignore = "a timing test"]
    fn preview_measure_time() {
        let dir = std::env::temp_dir().join(format!("sounder-level-{}", std::process::id()));
        let mut seed = 1_u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as f32 / 65_536.0 - 0.5
        };
        let long: Vec<f32> = (0..30 * 44_100).map(|_| noise()).collect();
        let long = AudioBuffer::new(44_100, vec![long.clone(), long]);
        let file = dir.join("long.wav");
        std::fs::create_dir_all(&dir).unwrap();
        crate::audio_edit::write_wav(&file, &long).unwrap();
        let kick = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let kick = kick.join("demo/audio/drums/kicks/kick_909.wav");
        for path in [kick, file] {
            let options = sounder_io::import::ImportOptions {
                sample_rate: 48_000,
                cache_dir: dir.clone(),
                stream_threshold: u64::MAX,
            };
            let start = std::time::Instant::now();
            let audio = sounder_io::import::import_audio_file(&path, &options).unwrap();
            let decode = start.elapsed();
            let sounder_io::import::ImportedSource::Memory(buffer) = audio.source else {
                panic!("a stream");
            };
            let start = std::time::Instant::now();
            let level = PreviewLevel::measure(&buffer);
            let (seconds, measure) = (buffer.frames() as f64 / 48_000.0, start.elapsed());
            println!("{seconds:.2} s: decode {decode:?}, measure {measure:?}, {level:?}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
