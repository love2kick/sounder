//! The multisamples: the sample map, the WAV files and the sample player.
//!
//! The sample folder has the WAV files and `map.txt` (see
//! `examples/make_samples.rs`). Workstation looks for the folder in this order:
//!
//! 1. `Workstation.samples` next to the plugin file (the package and
//!    `scripts/build-plugins.sh` put it there).
//! 2. `samples` in the source folder of this crate (tests and builds from the
//!    source tree).
//!
//! All plugin instances in one process share one [`SampleBank`]: the first
//! activation reads the files, the others use the same memory.

use std::f64::consts::{PI, TAU};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use sounder_core::zones::ZoneMap;

/// The names of the multisamples, in the order of the oscillator parameter steps.
///
/// A name that is not in the sample map plays silence.
pub const MULTISAMPLES: [&str; 20] = [
    "Piano",
    "Strings",
    "Cello",
    "Trumpet",
    "Horn",
    "Flute",
    "Harp",
    "Marimba",
    "Glockenspiel",
    "Organ",
    "Bright Organ",
    "Choir",
    "Bell",
    "Pick Bass",
    "Saw",
    "Square",
    "Pulse",
    "Sine",
    "Noise",
    "Drum Kit",
];

/// The steps of the oscillator sample parameters: the multisamples, then
/// "User" (the zones of the plugin state, see [`UserBank`]).
pub const SAMPLE_STEPS: [&str; MULTISAMPLES.len() + 1] = {
    let mut steps = ["User"; MULTISAMPLES.len() + 1];
    let mut i = 0;
    while i < MULTISAMPLES.len() {
        steps[i] = MULTISAMPLES[i];
        i += 1;
    }
    steps
};

/// The step of the user multisample in [`SAMPLE_STEPS`].
pub const USER_SAMPLE: usize = MULTISAMPLES.len();

/// The name of the sample folder next to the plugin file.
pub const FOLDER_NAME: &str = "Workstation.samples";

/// The name of the sample map in the sample folder.
pub const MAP_FILE: &str = "map.txt";

/// The number of input frames on each side of the interpolation point.
const HALF_TAPS: usize = 4;
/// The number of filter taps of the interpolation.
const TAPS: usize = 2 * HALF_TAPS;
/// The number of fractional positions in the interpolation table.
const PHASES: usize = 512;

/// The path of the plugin file, if the host gave it.
static BUNDLE_PATH: OnceLock<PathBuf> = OnceLock::new();

/// The shared sample bank. A `Weak` reference: the memory goes when the last instance goes.
static SHARED: Mutex<Weak<SampleBank>> = Mutex::new(Weak::new());

/// Keep the path of the plugin file for [`sample_folder`].
pub fn set_bundle_path(path: &Path) {
    // Only the first path counts: one process loads one plugin file.
    let _ = BUNDLE_PATH.set(path.to_path_buf());
}

/// Give the sample folder (see the module documentation), or `None` if no folder has a map.
pub fn sample_folder() -> Option<PathBuf> {
    let next_to_plugin = BUNDLE_PATH
        .get()
        .and_then(|path| path.parent())
        .map(|dir| dir.join(FOLDER_NAME));
    // A package must not name a folder of the computer that built it (`scripts/package.sh`).
    let source = match option_env!("SOUNDER_PACKAGE") {
        Some(_) => None,
        None => Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("samples")),
    };
    next_to_plugin
        .into_iter()
        .chain(source)
        .find(|dir| dir.join(MAP_FILE).is_file())
}

/// Give the shared sample bank. Read it from the sample folder if no instance has it.
///
/// A missing folder or a bad file gives a bank with the files that loaded
/// (maybe none): the plugin then plays silence for the missing sounds.
pub fn shared_bank() -> Arc<SampleBank> {
    let mut shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(bank) = shared.upgrade() {
        return bank;
    }
    let bank = Arc::new(
        sample_folder()
            .map(|dir| SampleBank::load(&dir))
            .unwrap_or_default(),
    );
    *shared = Arc::downgrade(&bank);
    bank
}

/// One sound of a multisample and the keys and velocities that play it.
#[derive(Debug, Clone, PartialEq)]
pub struct Zone {
    /// The key at which the sound plays at its own pitch.
    pub root: u8,
    /// The lowest and the highest key.
    pub keys: (u8, u8),
    /// The lowest and the highest velocity (1 to 127).
    pub velocities: (u8, u8),
    /// The pitch of the file above the root key, in cents.
    pub tune_cents: f32,
    /// The index of the sample in [`SampleBank::samples`].
    pub sample: usize,
}

/// The audio data of one file: one channel.
///
/// The frames are 16-bit integers: half the memory of `f32`, and the CC0
/// files have 16 bits or less of real resolution.
#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    /// The frames, full scale at `i16::MAX`.
    pub data: Vec<i16>,
    /// The sample rate of the file in Hz.
    pub rate: f32,
    /// The loop start and end frame. `None` for a one-shot sound.
    pub looped: Option<(usize, usize)>,
}

/// All multisamples: the samples and the zones of each name of [`MULTISAMPLES`].
#[derive(Debug, Default)]
pub struct SampleBank {
    /// The sample data.
    pub samples: Vec<Sample>,
    /// The zones of each multisample, in the order of [`MULTISAMPLES`].
    pub zones: [Vec<Zone>; MULTISAMPLES.len()],
    /// The problems of the load, for people (a missing file, a bad line).
    pub problems: Vec<String>,
}

impl SampleBank {
    /// Read the sample map and the files of a sample folder.
    pub fn load(dir: &Path) -> Self {
        let mut bank = Self::default();
        let map = match std::fs::read_to_string(dir.join(MAP_FILE)) {
            Ok(map) => map,
            Err(e) => {
                bank.problems
                    .push(format!("{}: {e}", dir.join(MAP_FILE).display()));
                return bank;
            }
        };
        for (number, line) in map.lines().enumerate() {
            if line.starts_with('#') || line.trim().is_empty() {
                continue;
            }
            if let Err(problem) = bank.add_zone(dir, line) {
                bank.problems
                    .push(format!("{MAP_FILE} line {}: {problem}", number + 1));
            }
        }
        bank
    }

    /// Read one `zone` line of the map and its file.
    fn add_zone(&mut self, dir: &Path, line: &str) -> Result<(), String> {
        let fields: Vec<&str> = line.split('\t').collect();
        let [
            "zone",
            name,
            file,
            root,
            low,
            high,
            low_velocity,
            high_velocity,
            tune,
            loop_start,
            loop_end,
        ] = fields.as_slice()
        else {
            return Err("not a zone line with 11 fields".into());
        };
        let Some(index) = MULTISAMPLES.iter().position(|m| m == name) else {
            return Err(format!("unknown multisample {name}"));
        };
        let number = |text: &str| text.parse::<i64>().map_err(|e| format!("{text}: {e}"));
        let key = |text: &str| number(text).map(|v| v.clamp(0, 127) as u8);
        let (loop_start, loop_end) = (number(loop_start)?, number(loop_end)?);
        let mut sample = read_wav(&dir.join(file))?;
        if loop_start >= 0 && loop_end > loop_start + 1 && loop_end as usize <= sample.data.len() {
            sample.looped = Some((loop_start as usize, loop_end as usize));
        }
        self.zones[index].push(Zone {
            root: key(root)?,
            keys: (key(low)?, key(high)?),
            velocities: (key(low_velocity)?, key(high_velocity)?),
            tune_cents: tune.parse().map_err(|e| format!("{tune}: {e}"))?,
            sample: self.samples.len(),
        });
        self.samples.push(sample);
        Ok(())
    }

    /// Find the zone of multisample `multisample` for a key and a velocity (1 to 127).
    ///
    /// If no zone has the key and the velocity, the zone with the nearest
    /// root in the velocity range plays, then any zone with the nearest root.
    pub fn zone(&self, multisample: usize, key: u8, velocity: u8) -> Option<&Zone> {
        let zones = self.zones.get(multisample)?;
        let in_velocity = |z: &&Zone| (z.velocities.0..=z.velocities.1).contains(&velocity);
        zones
            .iter()
            .filter(in_velocity)
            .find(|z| (z.keys.0..=z.keys.1).contains(&key))
            .or_else(|| {
                zones
                    .iter()
                    .filter(in_velocity)
                    .min_by_key(|z| z.root.abs_diff(key))
            })
            .or_else(|| zones.iter().min_by_key(|z| z.root.abs_diff(key)))
    }

    /// Give the memory size of the sample data in bytes.
    pub fn memory_bytes(&self) -> usize {
        self.samples
            .iter()
            .map(|s| s.data.len() * size_of::<i16>())
            .sum()
    }
}

/// A zone of the user multisample: a [`Zone`] with its gain and its round robin group.
#[derive(Debug, Clone, PartialEq)]
pub struct UserZone {
    /// The keys, the velocities, the root, the tune and the sample.
    pub zone: Zone,
    /// The linear gain.
    pub gain: f32,
    /// The round robin group.
    pub group: u8,
}

/// The user multisample of a plugin state: the samples of its zones.
///
/// The main thread makes it at a state load (it reads the files) and gives
/// it to the audio thread.
#[derive(Debug, Default)]
pub struct UserBank {
    /// The sample data, one for each zone.
    pub samples: Vec<Sample>,
    /// The zones that loaded.
    pub zones: Vec<UserZone>,
    /// The problems of the load, for people (a missing file).
    pub problems: Vec<String>,
}

impl UserBank {
    /// Read the samples of the zones of `map`. A zone whose file does not
    /// load is left out (see [`UserBank::problems`]).
    pub fn load(map: &ZoneMap) -> Self {
        let mut bank = Self::default();
        for def in &map.zones {
            let sample = match (&def.data, &def.file) {
                (Some(data), _) => Ok(Sample {
                    data: data.frames.clone(),
                    rate: data.rate,
                    looped: None,
                }),
                (None, Some(file)) => read_wav(Path::new(file)),
                (None, None) => Err(format!("zone {} has no sample", def.name)),
            };
            let mut sample = match sample {
                Ok(sample) if !sample.data.is_empty() && sample.rate > 0.0 => sample,
                Ok(_) => {
                    bank.problems.push(format!("{}: no audio", def.name));
                    continue;
                }
                Err(problem) => {
                    bank.problems.push(problem);
                    continue;
                }
            };
            if let Some((start, end)) = def.looped {
                let (start, end) = (start as usize, end as usize);
                if end > start + 1 && end <= sample.data.len() {
                    sample.looped = Some((start, end));
                }
            }
            bank.zones.push(UserZone {
                zone: Zone {
                    root: def.root,
                    keys: def.keys,
                    velocities: def.velocities,
                    tune_cents: def.tune,
                    sample: bank.samples.len(),
                },
                gain: 10.0_f32.powf(def.gain / 20.0),
                group: def.group,
            });
            bank.samples.push(sample);
        }
        bank
    }

    /// Find the zone for a key and a velocity (1 to 127). The `count`-th
    /// note (from 0) plays the round robin group at place `count` modulo
    /// the number of groups with a fitting zone. Without a fitting zone the
    /// zone with the nearest root plays.
    pub fn pick(&self, key: u8, velocity: u8, count: u32) -> Option<&UserZone> {
        let fits = |z: &&UserZone| {
            (z.zone.keys.0..=z.zone.keys.1).contains(&key)
                && (z.zone.velocities.0..=z.zone.velocities.1).contains(&velocity)
        };
        // The groups with a fitting zone, as bits: no allocation.
        let groups = self
            .zones
            .iter()
            .filter(fits)
            .fold(0_u32, |bits, z| bits | 1 << z.group.min(31));
        if groups == 0 {
            return self.zones.iter().min_by_key(|z| z.zone.root.abs_diff(key));
        }
        let place = count % groups.count_ones();
        let group = (0..32)
            .filter(|g| groups & (1 << g) != 0)
            .nth(place as usize)
            .unwrap_or(0);
        self.zones
            .iter()
            .filter(fits)
            .find(|z| u32::from(z.group) == group)
    }
}

/// Read a WAV file (integer or float, any number of channels) as one channel.
pub fn read_wav(path: &Path) -> Result<Sample, String> {
    let context = |e: hound::Error| format!("{}: {e}", path.display());
    let mut reader = hound::WavReader::open(path).map_err(context)?;
    let spec = reader.spec();
    let channels = usize::from(spec.channels.max(1));
    let interleaved: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader.samples::<f32>().collect::<Result<_, _>>(),
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1_i64 << (spec.bits_per_sample - 1)) as f32;
            reader
                .samples::<i32>()
                .map(|s| s.map(|v| v as f32 * scale))
                .collect::<Result<_, _>>()
        }
    }
    .map_err(context)?;
    let data = interleaved
        .chunks(channels)
        .map(|frame| to_i16(frame.iter().sum::<f32>() / channels as f32))
        .collect();
    Ok(Sample {
        data,
        rate: spec.sample_rate as f32,
        looped: None,
    })
}

/// The windowed sinc table of the interpolation: [`PHASES`] + 1 rows of [`TAPS`] taps.
fn sinc_table() -> &'static [[f32; TAPS]] {
    static TABLE: OnceLock<Vec<[f32; TAPS]>> = OnceLock::new();
    TABLE.get_or_init(|| {
        // The cutoff is a little below half the sample rate: the transition band of 8 taps.
        const CUTOFF: f64 = 0.9;
        (0..=PHASES)
            .map(|phase| {
                let fraction = phase as f64 / PHASES as f64;
                let mut row = [0.0; TAPS];
                for (tap, weight) in row.iter_mut().enumerate() {
                    // The distance from the read point to input frame `tap`.
                    let x = tap as f64 - (HALF_TAPS as f64 - 1.0) - fraction;
                    let sinc = if x.abs() < 1e-9 {
                        CUTOFF
                    } else {
                        (PI * CUTOFF * x).sin() / (PI * x)
                    };
                    // A Blackman window over the taps.
                    let w = (x + HALF_TAPS as f64) / TAPS as f64;
                    let window = 0.42 - 0.5 * (TAU * w).cos() + 0.08 * (2.0 * TAU * w).cos();
                    *weight = (sinc * window) as f32;
                }
                // A gain of 1 for a constant signal at each phase.
                let sum: f32 = row.iter().sum();
                row.iter_mut().for_each(|w| *w /= sum);
                row
            })
            .collect()
    })
}

/// Make the interpolation table before the first note, outside the audio thread.
pub fn prepare_interpolation() {
    sinc_table();
}

/// A player of one sample with a variable speed (the pitch).
#[derive(Debug, Clone, Copy, Default)]
pub struct SamplePlayer {
    /// The read position in frames of the file.
    position: f64,
    /// Tells if the player plays.
    active: bool,
}

impl SamplePlayer {
    /// Start at the first frame.
    pub fn start(&mut self) {
        self.position = 0.0;
        self.active = true;
    }

    /// Tell if the player plays: a one-shot sample stops at its end.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Stop at once.
    pub fn stop(&mut self) {
        self.active = false;
    }

    /// Give the next output frame and move the position by `step` frames of the file.
    ///
    /// The read uses an 8-tap windowed sinc. In a loop, the taps after the loop
    /// end read from the loop start, so the loop has no step in the signal.
    pub fn next(&mut self, sample: &Sample, step: f64) -> f32 {
        if !self.active {
            return 0.0;
        }
        let whole = self.position.floor();
        let fraction = self.position - whole;
        let row = &sinc_table()[(fraction * PHASES as f64) as usize];
        let base = whole as i64 - (HALF_TAPS as i64 - 1);
        let mut out = 0.0;
        for (tap, weight) in row.iter().enumerate() {
            out += weight * frame(sample, base + tap as i64);
        }
        self.position += step;
        match sample.looped {
            Some((start, end)) if self.position >= end as f64 => {
                let length = (end - start) as f64;
                self.position = start as f64 + (self.position - start as f64) % length;
            }
            None if self.position >= sample.data.len() as f64 => self.active = false,
            _ => {}
        }
        out
    }
}

/// The gain from an `i16` frame to a value from -1 to 1.
const FROM_I16: f32 = 1.0 / 32_768.0;

/// Give the nearest `i16` frame for a value from -1 to 1. Louder values clip.
pub fn to_i16(value: f32) -> i16 {
    (value * 32_768.0).round().clamp(-32_768.0, 32_767.0) as i16
}

/// Give frame `index` of a sample: 0 outside the data, and the loop data after the loop end.
fn frame(sample: &Sample, index: i64) -> f32 {
    let index = match sample.looped {
        Some((start, end)) if index >= end as i64 => {
            start as i64 + (index - start as i64) % (end - start) as i64
        }
        _ => index,
    };
    usize::try_from(index)
        .ok()
        .and_then(|i| sample.data.get(i))
        .map_or(0.0, |v| f32::from(*v) * FROM_I16)
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;

    use super::*;

    fn sine(frames: usize, cycle: usize) -> Vec<i16> {
        (0..frames)
            .map(|i| to_i16((TAU * (i % cycle) as f32 / cycle as f32).sin()))
            .collect()
    }

    #[test]
    fn i16_frames_keep_the_value() {
        for value in [-1.0, -0.5, 0.0, 0.25, 0.999] {
            assert!((f32::from(to_i16(value)) * FROM_I16 - value).abs() < 1.0 / 32_768.0);
        }
        assert_eq!(to_i16(2.0), i16::MAX);
    }

    #[test]
    fn interpolation_keeps_a_sine() {
        let sample = Sample {
            data: sine(4_800, 48),
            rate: 48_000.0,
            looped: None,
        };
        let mut player = SamplePlayer::default();
        player.start();
        // Half speed: the read points are between the frames.
        let out: Vec<f32> = (0..4_000).map(|_| player.next(&sample, 0.5)).collect();
        let error = out[100..3_000]
            .iter()
            .enumerate()
            .map(|(i, x)| (x - (TAU * (i + 100) as f32 * 0.5 / 48.0).sin()).abs())
            .fold(0.0, f32::max);
        assert!(error < 0.01, "{error}");
    }

    #[test]
    fn one_shot_stops_at_its_end_and_loop_continues() {
        let mut sample = Sample {
            data: sine(480, 48),
            rate: 48_000.0,
            looped: None,
        };
        let mut player = SamplePlayer::default();
        player.start();
        for _ in 0..240 {
            player.next(&sample, 2.0);
        }
        assert!(!player.is_active());
        sample.looped = Some((96, 480));
        player.start();
        let out: Vec<f32> = (0..2_000).map(|_| player.next(&sample, 1.0)).collect();
        assert!(player.is_active());
        // The loop is whole cycles: no step at the loop end.
        let largest_step = out[10..]
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        assert!(largest_step < 0.14, "{largest_step}");
    }

    #[test]
    fn zone_search_uses_keys_velocities_and_the_nearest_root() {
        let mut bank = SampleBank::default();
        let zone = |root, keys, velocities| Zone {
            root,
            keys,
            velocities,
            tune_cents: 0.0,
            sample: 0,
        };
        bank.zones[0] = vec![
            zone(40, (0, 50), (1, 100)),
            zone(60, (51, 127), (1, 100)),
            zone(62, (51, 127), (101, 127)),
        ];
        assert_eq!(bank.zone(0, 45, 80).map(|z| z.root), Some(40));
        assert_eq!(bank.zone(0, 70, 80).map(|z| z.root), Some(60));
        assert_eq!(bank.zone(0, 70, 120).map(|z| z.root), Some(62));
        // No loud zone for low keys: the nearest loud root.
        assert_eq!(bank.zone(0, 30, 120).map(|z| z.root), Some(62));
        assert_eq!(bank.zone(1, 30, 120), None);
    }

    #[test]
    fn user_zones_play_velocity_layers_and_round_robin_groups() {
        use sounder_core::zones::{EmbeddedSample, ZoneDef};
        let zone = |name: &str, velocities, group| ZoneDef {
            name: name.into(),
            data: Some(EmbeddedSample {
                rate: 48_000.0,
                frames: vec![1; 100],
            }),
            keys: (36, 40),
            velocities,
            group,
            ..ZoneDef::default()
        };
        let map = ZoneMap {
            zones: vec![
                zone("soft", (1, 64), 0),
                zone("loud a", (65, 127), 0),
                zone("loud b", (65, 127), 1),
                ZoneDef {
                    file: Some("/no/such/file.wav".into()),
                    data: None,
                    ..zone("missing", (1, 127), 0)
                },
            ],
        };
        let bank = UserBank::load(&map);
        assert_eq!((bank.zones.len(), bank.problems.len()), (3, 1));
        let sample_of = |velocity, count| bank.pick(38, velocity, count).map(|z| z.zone.sample);
        assert_eq!(sample_of(30, 0), Some(0));
        assert_eq!(sample_of(30, 1), Some(0));
        assert_eq!(
            [0, 1, 2, 3].map(|count| sample_of(100, count)),
            [Some(1), Some(2), Some(1), Some(2)]
        );
        // No zone has the key: the nearest root plays.
        assert!(bank.pick(90, 100, 0).is_some());
        assert!(UserBank::default().pick(60, 100, 0).is_none());
    }

    #[test]
    fn source_sample_folder_loads_all_multisamples() {
        let dir = sample_folder().expect("the source tree has the samples");
        let bank = SampleBank::load(&dir);
        assert!(bank.problems.is_empty(), "{:?}", bank.problems);
        for (name, zones) in MULTISAMPLES.iter().zip(&bank.zones) {
            assert!(!zones.is_empty(), "{name} has no zones");
            for zone in zones {
                let sample = &bank.samples[zone.sample];
                assert!(!sample.data.is_empty(), "{name}");
                assert!((zone.keys.0..=zone.keys.1).contains(&zone.root), "{name}");
            }
        }
    }
}
