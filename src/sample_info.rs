//! Facts about an audio file for the browser: length, sample rate, a tempo
//! guess and a small waveform.
//!
//! [`read`] decodes the whole file: call it from a worker thread.

use std::path::Path;

use sounder_core::buffer::AudioBuffer;
use sounder_io::import::{ImportOptions, ImportedSource, import_audio_file};

use crate::preview_level::PreviewLevel;

/// The number of points of the waveform.
pub const PEAKS: usize = 96;

/// The sample rate of the decode in Hz.
const DECODE_RATE: u32 = 48_000;

/// The largest file in bytes that the browser decodes.
const MAX_BYTES: u64 = 64 * 1024 * 1024;

/// The longest file in seconds that gets a tempo guess. Longer files are songs, not loops.
const MAX_TEMPO_SECONDS: f64 = 60.0;

/// The tempo range in BPM of a number in a file name.
const NAME_TEMPO: std::ops::RangeInclusive<f64> = 50.0..=250.0;

/// The shortest loop in beats.
const MIN_LOOP_BEATS: f64 = 2.0;

/// The shortest loop in beats with a guessed tempo: one bar of 4/4.
const MIN_GUESSED_BEATS: f64 = 4.0;

/// The range in BPM of a guessed loop tempo. A guess out of it is often a
/// half or double tempo, or a one-shot.
const GUESSED_TEMPO: std::ops::RangeInclusive<f64> = 60.0..=180.0;

/// The largest distance in beats between the length of a loop and a whole number of beats.
const BEAT_TOLERANCE: f64 = 0.05;

/// Facts about an audio file.
#[derive(Debug, Clone, PartialEq)]
pub struct SampleInfo {
    /// The length in seconds.
    pub seconds: f64,
    /// The sample rate of the file in Hz, or `None` if the decode did not tell it.
    pub rate: Option<u32>,
    /// The number of channels: 1 or 2.
    pub channels: usize,
    /// The tempo of a loop in BPM (see [`loop_tempo`]), or `None` for a file
    /// that plays at its own speed after a drop.
    pub tempo: Option<f64>,
    /// The highest level of each part of the file, from 0 to 1, [`PEAKS`] values.
    pub peaks: Vec<f32>,
    /// The loudness and the peak, as the preview measures them.
    pub level: PreviewLevel,
}

impl SampleInfo {
    /// Give one line for people, for example
    /// `2.0 s · 44.1 kHz · stereo · about 120 BPM, 1 bar: follows the tempo`.
    pub fn summary(&self) -> String {
        let mut parts = vec![format!("{:.1} s", self.seconds)];
        if let Some(rate) = self.rate {
            parts.push(format!("{:.1} kHz", f64::from(rate) / 1000.0));
        }
        parts.push(if self.channels == 1 { "mono" } else { "stereo" }.to_owned());
        // The same rule as a drop: the text tells what the drop does.
        parts.push(match self.tempo {
            Some(tempo) => {
                let beats = (self.seconds * tempo / 60.0).round();
                // Under one bar the length is in beats: a 2-beat loop is not "1 bar".
                let (count, unit) = if beats < 4.0 {
                    (beats, if beats == 1.0 { "beat" } else { "beats" })
                } else {
                    let bars = (beats / 4.0).round();
                    (bars, if bars == 1.0 { "bar" } else { "bars" })
                };
                format!("about {tempo:.0} BPM, {count:.0} {unit}: follows the tempo")
            }
            None => "no clear beat: plays at its own speed".to_owned(),
        });
        parts.join(" · ")
    }
}

/// Read an audio file and give its facts.
///
/// # Errors
///
/// Gives a message if the file is too large, cannot be read or is not audio.
pub fn read(path: &Path) -> Result<SampleInfo, String> {
    let bytes = std::fs::metadata(path)
        .map_err(|e| format!("Cannot read {}: {e}", path.display()))?
        .len();
    if bytes > MAX_BYTES {
        return Err(format!(
            "The file is {} MB: too large for a preview.",
            bytes / (1024 * 1024)
        ));
    }
    // With no frame limit the audio stays in memory, so nothing goes into the cache folder.
    let options = ImportOptions {
        sample_rate: DECODE_RATE,
        cache_dir: std::env::temp_dir().join("sounder-browser"),
        stream_threshold: u64::MAX,
    };
    let imported = import_audio_file(path, &options).map_err(|e| e.to_string())?;
    let ImportedSource::Memory(buffer) = imported.source else {
        return Err("The file is too long for a preview.".to_owned());
    };
    let seconds = buffer.frames() as f64 / f64::from(buffer.sample_rate());
    let tempo = loop_tempo(path, seconds, Some(&buffer));
    Ok(SampleInfo {
        seconds,
        rate: imported.source_rate,
        channels: imported.channels,
        tempo,
        peaks: peaks(&buffer, PEAKS),
        level: PreviewLevel::measure(&buffer),
    })
}

/// The lowest clarity of a guessed beat. Measured on 2026-12-18: the demo
/// loops and the generated loops have 0.257 to 0.92, the short demo vocals
/// 0.127 and 0.159. A count-in (0.491) and an FX sound (0.541) are above it:
/// the beat check of [`clear_beat`] refuses them.
const MIN_CLARITY: f64 = 0.2;

/// The largest distance in seconds between a beat and a transient on it.
const ON_BEAT_SECONDS: f64 = 0.02;

/// The smallest number of beats after the first beat with a transient on them.
const MIN_BEATS_HIT: usize = 3;

/// The smallest part of the beats after the first beat with a transient on
/// them. Measured on 2026-12-18: the loops have 0.47 (a bass line) to 1.0,
/// a count-in, an FX sound and the demo vocals have 0.
const MIN_BEATS_HIT_SHARE: f64 = 0.4;

/// Words in a file name that mark a sound with no loop: it gets no tempo guess.
const ONE_SHOT_WORDS: [&str; 6] = ["vocal", "vox", "fx", "hit", "shot", "oneshot"];

/// Give the tempo of a loop in BPM, or `None` for a one-shot.
///
/// `seconds` is the length of the file and `buffer` its audio, or `None` for
/// a file that streams from disk. The tempo comes from the file name
/// (`drums_120.wav`, `bass 92bpm.wav`) for any length, or from a guess of
/// the audio for a loop of at most [`MAX_TEMPO_SECONDS`]. A loop has at
/// least [`MIN_LOOP_BEATS`]. A guess needs a clear beat (see [`clear_beat`]),
/// a tempo in [`GUESSED_TEMPO`] and a whole number of beats, at least
/// [`MIN_GUESSED_BEATS`]. A name with a word of [`ONE_SHOT_WORDS`] gets no guess.
pub fn loop_tempo(path: &Path, seconds: f64, buffer: Option<&AudioBuffer>) -> Option<f64> {
    let beats = |tempo: f64| seconds * tempo / 60.0;
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default();
    if let Some(tempo) = name_tempo(stem) {
        return (beats(tempo) >= MIN_LOOP_BEATS - BEAT_TOLERANCE).then_some(tempo);
    }
    if seconds > MAX_TEMPO_SECONDS || is_one_shot_name(stem) {
        return None;
    }
    let tempo = clear_beat(buffer?)?;
    let count = beats(tempo);
    let whole = (count - count.round()).abs() < BEAT_TOLERANCE;
    // The guess shows with two decimals in the window and in the agent tools.
    (whole && count >= MIN_GUESSED_BEATS - BEAT_TOLERANCE)
        .then_some((tempo * 100.0).round() / 100.0)
}

/// Give the tempo of `buffer` in BPM if it has a clear beat, or `None`.
///
/// A clear beat has a tempo in [`GUESSED_TEMPO`], a clarity of at least
/// [`MIN_CLARITY`], and a transient within [`ON_BEAT_SECONDS`] of at least
/// [`MIN_BEATS_HIT`] beats and [`MIN_BEATS_HIT_SHARE`] of the beats after
/// the first one. A vocal or an FX sound has few transients, and they are
/// not on the beats of the guess.
pub fn clear_beat(buffer: &AudioBuffer) -> Option<f64> {
    let estimate = sounder_dsp::onset::tempo_estimate(buffer)
        .filter(|e| GUESSED_TEMPO.contains(&e.bpm) && e.clarity >= MIN_CLARITY)?;
    let rate = f64::from(buffer.sample_rate());
    let beat = 60.0 / estimate.bpm * rate;
    let beats = (buffer.frames() as f64 / beat).round() as usize;
    let transients = sounder_dsp::onset::transients(buffer, 0.5);
    let near = ON_BEAT_SECONDS * rate;
    let hit = (1..beats)
        .filter(|&k| {
            let at = k as f64 * beat;
            transients.iter().any(|&f| (f as f64 - at).abs() <= near)
        })
        .count();
    (hit >= MIN_BEATS_HIT && hit as f64 >= MIN_BEATS_HIT_SHARE * (beats - 1) as f64)
        .then_some(estimate.bpm)
}

/// Tell if a file name marks a sound with no loop: a word of [`ONE_SHOT_WORDS`].
fn is_one_shot_name(stem: &str) -> bool {
    stem.to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| ONE_SHOT_WORDS.contains(&word))
}

/// How Sounder found the original tempo of a clip for "Warp".
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WarpTempo {
    /// The tempo in the file name.
    Name(f64),
    /// A guess of a clear beat in the audio.
    Beat(f64),
    /// The length rule: the clip is `beats` long at the tempo nearest to the
    /// project tempo, and `beats` is a power of two.
    Length {
        /// The tempo in BPM.
        bpm: f64,
        /// The length of the clip in beats.
        beats: f64,
    },
}

impl WarpTempo {
    /// The tempo in BPM.
    pub fn bpm(self) -> f64 {
        match self {
            Self::Name(bpm) | Self::Beat(bpm) | Self::Length { bpm, .. } => bpm,
        }
    }

    /// Give one line for people about the warp tempo.
    pub fn message(self) -> String {
        match self {
            Self::Name(bpm) => format!("Warp on: {bpm:.1} BPM from the file name."),
            Self::Beat(bpm) => format!("Warp on: {bpm:.1} BPM from the beat of the audio."),
            Self::Length { bpm, beats } => {
                let length = if beats >= 4.0 {
                    let bars = beats / 4.0;
                    format!("{bars} bar{}", if bars == 1.0 { "" } else { "s" })
                } else {
                    format!("{beats} beat{}", if beats == 1.0 { "" } else { "s" })
                };
                format!(
                    "Warp on: {length} at {bpm:.1} BPM. Change the BPM, or use ÷2 or ×2, if the clip has another length."
                )
            }
        }
    }
}

/// Give the original tempo of audio from the file `name` for "Warp": the
/// tempo in the name, a clear beat (see [`clear_beat`]), else the length
/// rule of [`length_tempo`]. `seconds` is the length of the audio and
/// `buffer` the audio, or `None` for a clip that streams from disk.
pub fn warp_tempo(
    name: &str,
    seconds: f64,
    buffer: Option<&AudioBuffer>,
    project_tempo: f64,
) -> WarpTempo {
    let stem = Path::new(name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or(name);
    if let Some(bpm) = name_tempo(stem) {
        return WarpTempo::Name(bpm);
    }
    if let Some(bpm) = buffer.and_then(clear_beat) {
        return WarpTempo::Beat((bpm * 100.0).round() / 100.0);
    }
    length_tempo(seconds, project_tempo)
}

/// Give the tempo of a clip of `seconds` by its length: the
/// clip is 1, 2, 4 … 256 beats long, and the number of beats gives the tempo
/// nearest to `project_tempo`. The tempo is rounded to 0.01 BPM.
pub fn length_tempo(seconds: f64, project_tempo: f64) -> WarpTempo {
    let seconds = seconds.max(1e-3);
    let distance = |bpm: f64| (bpm / project_tempo).log2().abs();
    let (beats, bpm) = (0..=8)
        .map(|k| {
            let beats = f64::from(1_u32 << k);
            (beats, beats * 60.0 / seconds)
        })
        .min_by(|a, b| distance(a.1).total_cmp(&distance(b.1)))
        .unwrap_or((4.0, project_tempo));
    WarpTempo::Length {
        bpm: ((bpm * 100.0).round() / 100.0).clamp(20.0, 999.0),
        beats,
    }
}

/// Give the tempo in a file name: a number with `bpm` after it, or else the
/// last number in [`NAME_TEMPO`] (`drums_main_120`).
fn name_tempo(name: &str) -> Option<f64> {
    let lower = name.to_ascii_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    // A recording is `take-<seconds>-<take>-<track>`: its numbers are no tempo (D74).
    let digits = |word: &str| word.bytes().all(|b| b.is_ascii_digit());
    let words = match words.as_slice() {
        ["take", seconds, take, rest @ ..] if digits(seconds) && digits(take) => rest.to_vec(),
        _ => words,
    };
    let number = |word: &str| {
        (!word.is_empty() && word.bytes().all(|b| b.is_ascii_digit()))
            .then(|| word.parse::<f64>().ok())
            .flatten()
            .filter(|value| NAME_TEMPO.contains(value))
    };
    let with_bpm = words.iter().enumerate().find_map(|(index, word)| {
        let before = word.strip_suffix("bpm")?;
        if before.is_empty() {
            number(words.get(index.checked_sub(1)?)?)
        } else {
            number(before)
        }
    });
    with_bpm.or_else(|| words.iter().rev().find_map(|word| number(word)))
}

/// Give the warp mode for a loop with the file name `name`: Beats for drums,
/// Complex for the rest.
pub fn loop_warp_mode(name: &str) -> sounder_core::warp::WarpMode {
    const DRUM_WORDS: [&str; 10] = [
        "drum", "beat", "perc", "hat", "kick", "snare", "clap", "break", "groove", "cymbal",
    ];
    let lower = name.to_ascii_lowercase();
    if DRUM_WORDS.iter().any(|word| lower.contains(word)) {
        sounder_core::warp::WarpMode::Beats
    } else {
        sounder_core::warp::WarpMode::Complex
    }
}

/// Give the highest level of all channels in each of `count` equal parts of the buffer.
pub fn peaks(buffer: &AudioBuffer, count: usize) -> Vec<f32> {
    let frames = buffer.frames();
    if frames == 0 || count == 0 {
        return vec![0.0; count];
    }
    (0..count)
        .map(|part| {
            let start = part * frames / count;
            let end = ((part + 1) * frames / count).max(start + 1).min(frames);
            (0..buffer.channel_count())
                .filter_map(|c| buffer.channel(c))
                .flat_map(|samples| &samples[start..end])
                .fold(0.0_f32, |peak, s| peak.max(s.abs()))
                .min(1.0)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peaks_follow_the_level_of_each_part() {
        let mut samples = vec![0.0_f32; 400];
        samples[50] = -0.5;
        samples[350] = 0.25;
        let buffer = AudioBuffer::new(48_000, vec![samples]);
        assert_eq!(peaks(&buffer, 4), vec![0.5, 0.0, 0.0, 0.25]);
        assert_eq!(
            peaks(&AudioBuffer::new(48_000, vec![vec![]]), 3),
            vec![0.0; 3]
        );
    }

    #[test]
    fn read_gives_length_rate_channels_and_waveform() {
        let dir = std::env::temp_dir().join(format!("sounder-sample-info-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tone.wav");
        let samples: Vec<f32> = (0..44_100).map(|i| 0.5 * (i as f32 * 0.05).sin()).collect();
        crate::audio_edit::write_wav(
            &path,
            &AudioBuffer::new(44_100, vec![samples.clone(), samples]),
        )
        .unwrap();
        let info = read(&path).unwrap();
        assert!((info.seconds - 1.0).abs() < 0.01, "{}", info.seconds);
        assert_eq!(info.rate, Some(44_100));
        assert_eq!(info.channels, 2);
        assert_eq!(info.peaks.len(), PEAKS);
        assert!(info.peaks.iter().all(|p| (0.4..=0.51).contains(p)));
        assert!(info.summary().starts_with("1.0 s · 44.1 kHz · stereo"));
        // A tone has no beat: the line tells that a drop keeps its speed.
        assert!(
            info.summary()
                .ends_with("no clear beat: plays at its own speed")
        );
        let looped = SampleInfo {
            tempo: Some(120.0),
            seconds: 2.0,
            ..info
        };
        assert!(
            looped
                .summary()
                .ends_with("about 120 BPM, 1 bar: follows the tempo")
        );
        // Under one bar the length is in beats.
        let short = SampleInfo {
            seconds: 1.0,
            ..looped
        };
        assert!(
            short
                .summary()
                .ends_with("about 120 BPM, 2 beats: follows the tempo"),
            "{}",
            short.summary()
        );
        assert!(read(&dir.join("missing.wav")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn name_tempo_reads_the_tempo_of_a_loop_name() {
        assert_eq!(name_tempo("drums_main_120"), Some(120.0));
        assert_eq!(name_tempo("Bass 92bpm"), Some(92.0));
        assert_eq!(name_tempo("pad_174_BPM_take2"), Some(174.0));
        assert_eq!(name_tempo("kick_808"), None);
        // D74: the take number of a recording is not a tempo.
        assert_eq!(name_tempo("take-1766000000-57-Vox_1"), None);
        assert_eq!(name_tempo("take-1766000000-57-Drums_120"), Some(120.0));
        assert_eq!(name_tempo("vocal_word_up"), None);
    }

    #[test]
    fn loop_warp_mode_is_beats_for_drums() {
        use sounder_core::warp::WarpMode;
        assert_eq!(loop_warp_mode("hats_filtered_120"), WarpMode::Beats);
        assert_eq!(loop_warp_mode("bass_sounder_120"), WarpMode::Complex);
    }

    fn demo(name: &str) -> (f64, AudioBuffer) {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("demo/audio")
            .join(name);
        let options = ImportOptions {
            sample_rate: DECODE_RATE,
            cache_dir: std::env::temp_dir().join("sounder-test-sample-info"),
            stream_threshold: u64::MAX,
        };
        let ImportedSource::Memory(buffer) = import_audio_file(&path, &options).unwrap().source
        else {
            panic!("{name} is not in memory");
        };
        let seconds = buffer.frames() as f64 / f64::from(DECODE_RATE);
        (seconds, (*buffer).clone())
    }

    #[test]
    fn vocals_and_fx_sounds_get_no_loop_tempo() {
        // Before phase 73 the guess gave 163.33 and 114.29 BPM: a whole
        // number of bars of the length always won.
        for (file, neutral) in [
            ("vocal_count_in.wav", "take_a.wav"),
            ("fx_alien_shot.wav", "take_b.wav"),
            ("vocal_word_up.wav", "take_c.wav"),
            ("vocal_check_this_out.wav", "take_d.wav"),
        ] {
            let (seconds, buffer) = demo(file);
            assert_eq!(loop_tempo(Path::new(file), seconds, Some(&buffer)), None);
            assert_eq!(
                loop_tempo(Path::new(neutral), seconds, Some(&buffer)),
                None,
                "{file} as {neutral}"
            );
        }
    }

    #[test]
    fn demo_loops_with_neutral_names_get_their_tempo() {
        for file in [
            "bass_sounder_120.wav",
            "beat_funky_120.wav",
            "drums_main_120.wav",
            "hats_filtered_120.wav",
            "perc_crossed_120.wav",
        ] {
            let (seconds, buffer) = demo(file);
            assert_eq!(
                loop_tempo(Path::new("loop.wav"), seconds, Some(&buffer)),
                Some(120.0),
                "{file}"
            );
            // A tempo in the name wins over a word of a one-shot.
            assert_eq!(
                loop_tempo(Path::new("vocal_120.wav"), seconds, Some(&buffer)),
                Some(120.0)
            );
            assert_eq!(
                loop_tempo(Path::new("vocal_take.wav"), seconds, Some(&buffer)),
                None
            );
        }
    }

    #[test]
    fn a_long_file_gets_the_tempo_of_its_name() {
        assert_eq!(
            loop_tempo(Path::new("long_128.wav"), 90.0, None),
            Some(128.0)
        );
        assert_eq!(loop_tempo(Path::new("song.wav"), 90.0, None), None);
        assert_eq!(loop_tempo(Path::new("loop.wav"), 4.0, None), None);
    }

    #[test]
    fn the_length_rule_gives_the_tempo_nearest_to_the_project() {
        assert_eq!(
            length_tempo(3.75, 128.0),
            WarpTempo::Length {
                bpm: 128.0,
                beats: 8.0
            }
        );
        // 3.75 s at 90 BPM: 4 beats give 64 BPM, 8 beats 128 BPM. 64 is nearer.
        assert_eq!(length_tempo(3.75, 90.0).bpm(), 64.0);
        assert_eq!(length_tempo(2.0, 120.0).bpm(), 120.0);
        assert!(
            length_tempo(3.75, 128.0)
                .message()
                .contains("2 bars at 128.0 BPM")
        );
        let (seconds, buffer) = demo("vocal_count_in.wav");
        assert!(matches!(
            warp_tempo("vocal_count_in.wav", seconds, Some(&buffer), 120.0),
            WarpTempo::Length { .. }
        ));
        let (seconds, buffer) = demo("drums_main_120.wav");
        assert_eq!(
            warp_tempo("drums.wav", seconds, Some(&buffer), 90.0),
            WarpTempo::Beat(120.0)
        );
        assert_eq!(
            warp_tempo("drums_96.wav", seconds, Some(&buffer), 90.0),
            WarpTempo::Name(96.0)
        );
    }
}
