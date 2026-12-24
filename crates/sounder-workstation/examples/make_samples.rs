//! Make the sample set of Workstation: the WAV files and the sample map `map.txt`.
//!
//! Usage:
//!
//! ```text
//! make_samples --list                      # print the source files to download
//! make_samples <SOURCE_DIR> <DRUM_DIR> <OUT_DIR>
//! ```
//!
//! `SOURCE_DIR` has the files of the VSCO 2 Community Edition (CC0) at their
//! paths in that set. `DRUM_DIR` is `demo/audio/drums` (CC0, see
//! `demo/SOURCES.md`). `scripts/workstation-samples.sh` downloads the files and
//! runs this tool. The other multisamples are synthesized here.
//!
//! The tool changes the recorded files: one channel (the mean of the
//! channels), 44.1 kHz, 16 bit, the silence at the start removed, a shorter
//! length with a fade-out, and for sustained sounds a loop with a crossfade in
//! the data. Each recorded file gets its own gain: its peak is at -1 dBFS
//! (the soft piano layer 6 dB lower). The recordings have very different
//! levels from file to file. All synthesized files of one multisample, and
//! all drums, get one gain: the loudest peak is at -1 dBFS.

use std::f64::consts::{PI, TAU};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use sounder_io::import::{ImportOptions, ImportedSource, import_audio_file};

/// The sample rate of all output files.
const RATE: u32 = 44_100;

/// The peak of the loudest file of a multisample, in dBFS.
const PEAK_DB: f64 = -1.0;

/// How a recorded or synthesized sound ends.
#[derive(Clone, Copy)]
enum Shape {
    /// A one-shot sound of at most this many seconds, with a fade-out.
    Shot(f64),
    /// A sustained sound: a loop that starts at `start` seconds and is `length` seconds long.
    Loop { start: f64, length: f64 },
}

/// One velocity layer of a recorded multisample.
struct Layer {
    multisample: &'static str,
    /// The slug for the file names.
    slug: &'static str,
    /// The velocity range (1 to 127).
    velocity: (u8, u8),
    /// The source files (paths in the source folder) and their root keys.
    files: Vec<(String, u8)>,
    shape: Shape,
    /// The level of the layer: the peak of each file in dB below [`PEAK_DB`].
    level_db: f64,
}

/// One zone of the sample map.
struct Zone {
    multisample: &'static str,
    file: String,
    root: u8,
    keys: (u8, u8),
    velocity: (u8, u8),
    /// The pitch of the file above the root key in cents.
    ///
    /// Synthesized cycles have a whole number of frames, so their pitch is a little off.
    tune_cents: f64,
    /// The loop start and end in frames.
    looped: Option<(usize, usize)>,
}

/// One sound of a multisample before the gain: the data and its zone.
struct Sound {
    data: Vec<f64>,
    zone: Zone,
    /// For a recorded file: its own peak level in dB below [`PEAK_DB`]. `None`: one gain for the multisample.
    own_level_db: Option<f64>,
}

/// Give the MIDI key of a note name with C3 = 60 (the names of most VSCO files).
fn key_c3(name: &str) -> u8 {
    key_from_name(name, 2)
}

/// Give the MIDI key of a note name with C4 = 60.
fn key_c4(name: &str) -> u8 {
    key_from_name(name, 1)
}

fn key_from_name(name: &str, octave_offset: i32) -> u8 {
    let bytes = name.as_bytes();
    let base = match bytes[0] {
        b'C' => 0,
        b'D' => 2,
        b'E' => 4,
        b'F' => 5,
        b'G' => 7,
        b'A' => 9,
        b'B' => 11,
        other => panic!("not a note name: {}", other as char),
    };
    let (sharp, rest) = if bytes.get(1) == Some(&b'#') {
        (1, &name[2..])
    } else {
        (0, &name[1..])
    };
    let octave: i32 = rest.parse().expect("an octave number");
    (12 * (octave + octave_offset) + base + sharp) as u8
}

/// The recorded layers and their source files.
fn layers() -> Vec<Layer> {
    let notes = |names: &[&str], path: &dyn Fn(&str) -> String, key: fn(&str) -> u8| {
        names.iter().map(|n| (path(n), key(n))).collect::<Vec<_>>()
    };
    let piano = |dyn_: u8| {
        (0..=44)
            .step_by(4)
            .map(|i: u8| {
                let key = if i == 44 { 108 } else { 21 + 2 * i };
                (
                    format!("Keys/Upright Piano/Player_dyn{dyn_}_rr1_{i:03}.wav"),
                    key,
                )
            })
            .collect()
    };
    vec![
        Layer {
            multisample: "Piano",
            slug: "piano_mf",
            velocity: (1, 100),
            files: piano(2),
            shape: Shape::Shot(2.5),
            level_db: -6.0,
        },
        Layer {
            multisample: "Piano",
            slug: "piano_f",
            velocity: (101, 127),
            files: piano(3),
            shape: Shape::Shot(2.5),
            level_db: 0.0,
        },
        Layer {
            multisample: "Strings",
            slug: "strings",
            velocity: (1, 127),
            files: notes(
                &["G2", "B2", "D3", "F#3", "A3", "C4", "E4", "G4", "B4", "D5"],
                &|n| format!("Strings/Violin Section/susVib/VlnEns_susVib_{n}_v2.wav"),
                key_c3,
            ),
            shape: Shape::Loop {
                start: 0.5,
                length: 0.9,
            },
            level_db: 0.0,
        },
        Layer {
            multisample: "Cello",
            slug: "cello",
            velocity: (1, 127),
            files: notes(
                &["C1", "G1", "D2", "A2", "E3", "B3", "F4"],
                &|n| format!("Strings/Cello Section/susvib/susvib_{n}_v3_1.wav"),
                key_c3,
            ),
            shape: Shape::Loop {
                start: 0.5,
                length: 0.9,
            },
            level_db: 0.0,
        },
        Layer {
            multisample: "Trumpet",
            slug: "trumpet",
            velocity: (1, 127),
            files: notes(
                &["F2", "A2", "C3", "D#3", "G3", "A#3", "D4", "F4", "A4", "C5"],
                &|n| format!("Brass/Trumpet/sus/Sum_SHTrumpet_sus_{n}_v3_rr1.wav"),
                key_c3,
            ),
            shape: Shape::Loop {
                start: 0.4,
                length: 0.6,
            },
            level_db: 0.0,
        },
        Layer {
            multisample: "Horn",
            slug: "horn",
            velocity: (1, 127),
            files: notes(
                &["C1", "D#1", "G1", "A#1", "D2", "F2", "A2", "C3"],
                &|n| format!("Brass/F Horn/sus/MOHorn_sus_{n}_v2_1.wav"),
                key_c3,
            ),
            shape: Shape::Loop {
                start: 0.5,
                length: 0.7,
            },
            level_db: 0.0,
        },
        Layer {
            multisample: "Flute",
            slug: "flute",
            velocity: (1, 127),
            files: notes(
                &["C3", "E3", "A3", "C4", "E4", "A4", "C5", "E5", "A5", "C6"],
                &|n| format!("Woodwinds/Flute/susNV/LDFlute_susNV_{n}_v1_1.wav"),
                key_c3,
            ),
            shape: Shape::Loop {
                start: 0.4,
                length: 0.7,
            },
            level_db: 0.0,
        },
        Layer {
            multisample: "Harp",
            slug: "harp",
            velocity: (1, 127),
            files: notes(
                &["B1", "F2", "C3", "G3", "D4", "A4", "E5", "B5", "F6"],
                &|n| format!("Strings/Harp/KSHarp_{n}_mf.wav"),
                key_c4,
            ),
            shape: Shape::Shot(2.0),
            level_db: 0.0,
        },
        Layer {
            multisample: "Marimba",
            slug: "marimba",
            velocity: (1, 127),
            files: notes(
                &["F1", "C2", "G2", "B2", "F3", "C4", "G4", "B4", "F5", "C6"],
                &|n| format!("Percussion/Marimba/Marimba_hit_Outrigger_{n}_loud_01.wav"),
                key_c3,
            ),
            shape: Shape::Shot(1.0),
            level_db: 0.0,
        },
        Layer {
            multisample: "Glockenspiel",
            slug: "glock",
            velocity: (1, 127),
            files: notes(
                &["G4", "C5", "G5", "C6", "G6", "C7"],
                &|n| format!("Percussion/Glock/glock_medium_{n}.wav"),
                key_c3,
            ),
            shape: Shape::Shot(1.5),
            level_db: 0.0,
        },
    ]
}

/// The drum files of the demo and their keys (General MIDI drum map).
const DRUMS: [(&str, u8); 8] = [
    ("kick.wav", 36),
    ("rim.wav", 37),
    ("snare.wav", 38),
    ("clap.wav", 39),
    ("hat_closed.wav", 42),
    ("hat_open.wav", 46),
    ("crash.wav", 49),
    ("ride.wav", 51),
];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--list") {
        for layer in layers() {
            for (file, _) in &layer.files {
                println!("{file}");
            }
        }
        return Ok(());
    }
    let [source, drums, out] = args.as_slice() else {
        return Err("usage: make_samples --list | <SOURCE_DIR> <DRUM_DIR> <OUT_DIR>".into());
    };
    let (source, drums, out) = (Path::new(source), Path::new(drums), PathBuf::from(out));
    std::fs::create_dir_all(&out)?;
    let options = ImportOptions {
        sample_rate: RATE,
        cache_dir: std::env::temp_dir().join("sounder-make-samples"),
        stream_threshold: u64::MAX,
    };

    let mut groups: Vec<Vec<Sound>> = Vec::new();
    let mut current: Option<&'static str> = None;
    for layer in layers() {
        if current != Some(layer.multisample) {
            groups.push(Vec::new());
            current = Some(layer.multisample);
        }
        let roots: Vec<u8> = layer.files.iter().map(|(_, root)| *root).collect();
        for (index, (file, root)) in layer.files.iter().enumerate() {
            let data = read_mono(&source.join(file), &options)?;
            check_pitch(file, &data, *root);
            let (data, looped) = shape_sound(trim_start(&data), layer.shape);
            groups.last_mut().expect("a group").push(Sound {
                data,
                own_level_db: Some(layer.level_db),
                zone: Zone {
                    multisample: layer.multisample,
                    file: format!("{}_{root}.wav", layer.slug),
                    root: *root,
                    keys: key_range(&roots, index),
                    velocity: layer.velocity,
                    tune_cents: 0.0,
                    looped,
                },
            });
        }
    }
    groups.extend(synthesized());
    groups.push(
        DRUMS
            .iter()
            .map(|(file, key)| {
                let data = read_mono(&drums.join(file), &options)?;
                let (data, looped) = shape_sound(trim_start(&data), Shape::Shot(2.0));
                Ok(Sound {
                    data,
                    own_level_db: None,
                    zone: Zone {
                        multisample: "Drum Kit",
                        file: format!("drum_{key}.wav"),
                        root: *key,
                        keys: (*key, *key),
                        velocity: (1, 127),
                        tune_cents: 0.0,
                        looped,
                    },
                })
            })
            .collect::<Result<Vec<_>, Box<dyn std::error::Error>>>()?,
    );

    let mut map = String::from(
        "# Workstation sample map, made by examples/make_samples.rs. Do not edit.\n\
         # zone, multisample, file, root, low key, high key, low velocity, high velocity,\n\
         # tune (the pitch of the file above the root key) in cents, loop start, loop end\n\
         # (frames, -1 for no loop). The fields have tabs between them.\n",
    );
    let mut bytes = 0;
    for group in &groups {
        let peak = |data: &[f64]| data.iter().fold(0.0_f64, |p, x| p.max(x.abs())).max(1e-9);
        let group_peak = group.iter().map(|s| peak(&s.data)).fold(0.0, f64::max);
        for sound in group {
            let gain = match sound.own_level_db {
                Some(level) => 10.0_f64.powf((PEAK_DB + level) / 20.0) / peak(&sound.data),
                None => 10.0_f64.powf(PEAK_DB / 20.0) / group_peak,
            };
            let z = &sound.zone;
            write_wav(&out.join(&z.file), &sound.data, gain)?;
            bytes += sound.data.len() * 2;
            let (start, end) = z.looped.map_or((-1, -1), |(s, e)| (s as i64, e as i64));
            writeln!(
                map,
                "zone\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.3}\t{start}\t{end}",
                z.multisample,
                z.file,
                z.root,
                z.keys.0,
                z.keys.1,
                z.velocity.0,
                z.velocity.1,
                z.tune_cents
            )?;
        }
    }
    std::fs::write(out.join("map.txt"), map)?;
    println!(
        "{} files, {:.1} MB of audio",
        groups.iter().map(Vec::len).sum::<usize>(),
        bytes as f64 / 1e6
    );
    Ok(())
}

/// Read an audio file as one channel at [`RATE`].
fn read_mono(path: &Path, options: &ImportOptions) -> Result<Vec<f64>, Box<dyn std::error::Error>> {
    let audio = import_audio_file(path, options).map_err(|e| format!("{}: {e}", path.display()))?;
    let ImportedSource::Memory(buffer) = audio.source else {
        return Err(format!("{}: not in memory", path.display()).into());
    };
    let channels: Vec<&[f32]> = (0..buffer.channel_count())
        .filter_map(|c| buffer.channel(c))
        .collect();
    Ok((0..buffer.frames())
        .map(|i| channels.iter().map(|c| f64::from(c[i])).sum::<f64>() / channels.len() as f64)
        .collect())
}

/// Remove the silence at the start. Keep 2 ms before the first sample above 1 % of the peak.
fn trim_start(data: &[f64]) -> &[f64] {
    let peak = data.iter().fold(0.0_f64, |p, x| p.max(x.abs()));
    let first = data.iter().position(|x| x.abs() > 0.01 * peak).unwrap_or(0);
    &data[first.saturating_sub(RATE as usize / 500)..]
}

/// Cut a sound to its shape. Give the data and the loop (start and end frame).
fn shape_sound(data: &[f64], shape: Shape) -> (Vec<f64>, Option<(usize, usize)>) {
    let rate = f64::from(RATE);
    match shape {
        Shape::Shot(seconds) => {
            let length = data.len().min((seconds * rate) as usize);
            let mut out = data[..length].to_vec();
            let fade = (length / 4).min((0.3 * rate) as usize);
            for i in 0..fade {
                let w = (i as f64 / fade as f64 * PI / 2.0).cos();
                out[length - fade + i] *= w * w;
            }
            (out, None)
        }
        Shape::Loop { start, length } => {
            let start = (start * rate) as usize;
            let end = (start + (length * rate) as usize).min(data.len());
            assert!(end > start + 1000, "the source is too short for the loop");
            (crossfade_loop(data, start, end), Some((start, end)))
        }
    }
}

/// Give `data[..end]` with a crossfade into the loop start in the last part of the loop.
///
/// After the crossfade, the end of the loop goes over into the data before
/// the loop start. The jump from `end` back to `start` continues that data,
/// so the loop has no click. Equal power, because the two parts are not in phase.
fn crossfade_loop(data: &[f64], start: usize, end: usize) -> Vec<f64> {
    let fade = ((end - start) / 3).min(start).min(RATE as usize / 6);
    let mut out = data[..end].to_vec();
    for i in 0..fade {
        let w = i as f64 / fade as f64 * PI / 2.0;
        out[end - fade + i] = data[end - fade + i] * w.cos() + data[start - fade + i] * w.sin();
    }
    out
}

/// Give the key range of zone `index` of a layer with these sorted root keys.
fn key_range(roots: &[u8], index: usize) -> (u8, u8) {
    let low = if index == 0 {
        0
    } else {
        (roots[index - 1] + roots[index]) / 2 + 1
    };
    let high = if index + 1 == roots.len() {
        127
    } else {
        (roots[index] + roots[index + 1]) / 2
    };
    (low, high)
}

/// Print a warning if the pitch of a sound is not close to its root key.
fn check_pitch(file: &str, data: &[f64], root: u8) {
    let start = (data.len() / 4).min(RATE as usize / 2);
    let window = &data[start..(start + 8192).min(data.len())];
    let Some(frequency) = detect_pitch(window) else {
        println!("{file}: no pitch found (root {root})");
        return;
    };
    let key = 69.0 + 12.0 * (frequency / 440.0).log2();
    let error = key - f64::from(root);
    // Octave errors of the detector are common: only a part of a semitone counts.
    let cents = 100.0 * (error - error.round());
    let mark = if cents.abs() > 40.0 || error.abs() > 13.0 {
        "  <-- check"
    } else {
        ""
    };
    println!("{file}: root {root}, found {key:.2} ({error:+.2} semitones){mark}");
}

/// Find the fundamental frequency by the normalized autocorrelation.
fn detect_pitch(window: &[f64]) -> Option<f64> {
    let rate = f64::from(RATE);
    let (min_lag, max_lag) = ((rate / 2_000.0) as usize, (rate / 25.0) as usize);
    if window.len() < 2 * max_lag {
        return None;
    }
    let n = window.len() - max_lag;
    let energy: f64 = window[..n].iter().map(|x| x * x).sum();
    let mut best = (0, 0.0);
    for lag in min_lag..max_lag {
        let corr: f64 =
            (0..n).map(|i| window[i] * window[i + lag]).sum::<f64>() / energy.max(1e-12);
        // The first lag close to the best value: the fundamental, not a multiple of the period.
        if corr > best.1 * 1.02 {
            best = (lag, corr);
        }
    }
    (best.1 > 0.5).then_some(rate / best.0 as f64)
}

/// Write a 16-bit mono WAV file with the gain.
fn write_wav(path: &Path, data: &[f64], gain: f64) -> Result<(), Box<dyn std::error::Error>> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec)?;
    for x in data {
        writer.write_sample(((x * gain).clamp(-1.0, 1.0) * 32_767.0).round() as i16)?;
    }
    writer.finalize()?;
    Ok(())
}

/// A simple random number generator for the synthesized sounds (the same output at each run).
struct Random(u32);

impl Random {
    /// Give a number from -1 to 1.
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        f64::from(self.0) / f64::from(u32::MAX) * 2.0 - 1.0
    }
}

/// Give the frequency in Hz of a MIDI key.
fn frequency(key: f64) -> f64 {
    440.0 * ((key - 69.0) / 12.0).exp2()
}

/// Make the zones of a multisample from one sound for each root key.
fn multisample(
    name: &'static str,
    slug: &str,
    roots: &[u8],
    make: impl Fn(u8) -> (Vec<f64>, Option<(usize, usize)>, f64),
) -> Vec<Sound> {
    roots
        .iter()
        .enumerate()
        .map(|(index, root)| {
            let (data, looped, tune_cents) = make(*root);
            Sound {
                data,
                own_level_db: None,
                zone: Zone {
                    multisample: name,
                    file: format!("{slug}_{root}.wav"),
                    root: *root,
                    keys: key_range(roots, index),
                    velocity: (1, 127),
                    tune_cents,
                    looped,
                },
            }
        })
        .collect()
}

/// Make a periodic sound for root `root` from harmonic amplitudes, as a loop of whole cycles.
///
/// `amplitude(k)` gives the amplitude of harmonic `k` (1 is the fundamental
/// of the cycle). `pitch_harmonic` is the harmonic that has the pitch of the
/// root key (2 for an organ with a 16-foot stop). The harmonics stop below
/// 18 kHz at half an octave above the root, so the zone has no aliasing.
/// Give the data, the loop and the tune in cents: the cycle length is a whole
/// number of frames, so the pitch is a little different from the key.
fn periodic(
    root: u8,
    pitch_harmonic: f64,
    amplitude: &dyn Fn(usize) -> f64,
) -> (Vec<f64>, Option<(usize, usize)>, f64) {
    let rate = f64::from(RATE);
    let base = frequency(f64::from(root)) / pitch_harmonic;
    // Enough cycles for a loop of at least 2048 frames: the tune error is then below 1 cent.
    let cycles = (2048.0 * base / rate).ceil().max(1.0);
    let length = (cycles * rate / base).round() as usize;
    let exact = cycles * rate / length as f64;
    let top = 18_000.0 / 2.0_f64.powf(0.5);
    let harmonics: Vec<(f64, f64)> = (1..)
        .map(|k| (k as f64, amplitude(k)))
        .take_while(|(k, _)| k * exact < top)
        .filter(|(_, a)| *a != 0.0)
        .collect();
    let data: Vec<f64> = (0..length)
        .map(|i| {
            let phase = TAU * exact * i as f64 / rate;
            harmonics.iter().map(|(k, a)| a * (k * phase).sin()).sum()
        })
        .collect();
    (data, Some((0, length)), 1200.0 * (exact / base).log2())
}

/// The synthesized multisamples.
fn synthesized() -> Vec<Vec<Sound>> {
    let wave_roots: Vec<u8> = (24..=108).step_by(6).collect();
    let organ = |stops: [f64; 9]| {
        // The footages 16, 8, 5 1/3, 4, 2 2/3, 2, 1 3/5, 1 1/3 and 1 as harmonics of the 16-foot stop.
        const HARMONICS: [usize; 9] = [1, 2, 3, 4, 6, 8, 10, 12, 16];
        move |k: usize| {
            HARMONICS
                .iter()
                .position(|h| *h == k)
                .map_or(0.0, |i| stops[i])
        }
    };
    let full = organ([0.8, 1.0, 0.6, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    let bright = organ([0.0, 1.0, 0.0, 0.7, 0.5, 0.6, 0.0, 0.0, 0.4]);
    vec![
        multisample("Organ", "organ", &wave_roots, |r| periodic(r, 2.0, &full)),
        multisample("Bright Organ", "organ_bright", &wave_roots, |r| {
            periodic(r, 2.0, &bright)
        }),
        multisample("Choir", "choir", &[45, 51, 57, 63, 69, 75], choir),
        multisample("Bell", "bell", &[48, 56, 64, 72, 80, 88, 96], bell),
        multisample("Pick Bass", "bass", &[28, 34, 40, 46, 52], pick_bass),
        multisample("Saw", "saw", &wave_roots, |r| {
            periodic(r, 1.0, &|k| 1.0 / k as f64)
        }),
        multisample("Square", "square", &wave_roots, |r| {
            periodic(r, 1.0, &|k| if k % 2 == 1 { 1.0 / k as f64 } else { 0.0 })
        }),
        multisample("Pulse", "pulse", &wave_roots, |r| {
            // A pulse with a width of 25 %: harmonic k has the amplitude sin(k pi / 4) / k.
            periodic(r, 1.0, &|k| (k as f64 * PI / 4.0).sin() / k as f64)
        }),
        multisample("Sine", "sine", &wave_roots, |r| {
            periodic(r, 1.0, &|k| f64::from(k == 1))
        }),
        multisample("Noise", "noise", &[60], |_| {
            let mut random = Random(7);
            let data: Vec<f64> = (0..RATE as usize).map(|_| random.next()).collect();
            let (data, looped) = shape_sound(
                &data,
                Shape::Loop {
                    start: 0.2,
                    length: 0.7,
                },
            );
            (data, looped, 0.0)
        }),
    ]
}

/// A choir "aah": five singers with small detune and vibrato, and the formants of the vowel.
fn choir(root: u8) -> (Vec<f64>, Option<(usize, usize)>, f64) {
    const FORMANTS: [(f64, f64, f64); 3] = [
        (730.0, 90.0, 1.0),
        (1_090.0, 110.0, 0.5),
        (2_440.0, 160.0, 0.25),
    ];
    let rate = f64::from(RATE);
    let mut random = Random(u32::from(root) * 7_919 + 1);
    let length = (2.0 * rate) as usize;
    let mut data = vec![0.0; length];
    for _ in 0..5 {
        let f0 = frequency(f64::from(root) + 0.08 * random.next());
        let vibrato_rate = 5.0 + 0.6 * random.next();
        let vibrato_phase = PI * random.next();
        let harmonics: Vec<(f64, f64, f64)> = (1..)
            .map(|k| k as f64)
            .take_while(|k| k * f0 < 8_000.0)
            .map(|k| {
                let f = k * f0;
                let formant: f64 = FORMANTS
                    .iter()
                    .map(|(center, width, gain)| gain / (1.0 + ((f - center) / width).powi(2)))
                    .sum();
                (k, (formant + 0.02) / k.sqrt(), PI * random.next())
            })
            .collect();
        let mut phase = 0.0;
        for (i, out) in data.iter_mut().enumerate() {
            let t = i as f64 / rate;
            // Vibrato of 12 cents.
            let f = f0 * (0.12 / 12.0 * (TAU * vibrato_rate * t + vibrato_phase).sin()).exp2();
            phase += TAU * f / rate;
            *out += harmonics
                .iter()
                .map(|(k, a, p)| a * (k * phase + p).sin())
                .sum::<f64>();
        }
    }
    let (data, looped) = shape_sound(
        &data,
        Shape::Loop {
            start: 0.4,
            length: 1.2,
        },
    );
    (data, looped, 0.0)
}

/// A bell: inharmonic partials that decay at different rates (after J.-C. Risset).
fn bell(root: u8) -> (Vec<f64>, Option<(usize, usize)>, f64) {
    const PARTIALS: [(f64, f64, f64); 9] = [
        (0.56, 1.0, 1.0),
        (0.92, 0.67, 0.9),
        (1.0, 1.0, 0.65),
        (1.19, 1.8, 0.55),
        (1.7, 2.67, 0.33),
        (2.0, 1.67, 0.35),
        (2.74, 1.46, 0.25),
        (3.0, 1.33, 0.2),
        (3.76, 1.33, 0.15),
    ];
    let rate = f64::from(RATE);
    let f0 = frequency(f64::from(root));
    // High bells ring shorter.
    let decay = 3.0 * (2.0_f64).powf(-(f64::from(root) - 60.0) / 24.0);
    let length = (2.0 * rate) as usize;
    let data: Vec<f64> = (0..length)
        .map(|i| {
            let t = i as f64 / rate;
            PARTIALS
                .iter()
                .filter(|(ratio, _, _)| ratio * f0 < 18_000.0)
                .map(|(ratio, amp, time)| {
                    amp * (-t / (decay * time)).exp() * (TAU * ratio * f0 * t).sin()
                })
                .sum()
        })
        .collect();
    let (data, looped) = shape_sound(&data, Shape::Shot(2.0));
    (data, looped, 0.0)
}

/// A picked bass string (Karplus-Strong). The loop delay is a whole number of frames.
fn pick_bass(root: u8) -> (Vec<f64>, Option<(usize, usize)>, f64) {
    let rate = f64::from(RATE);
    let wanted = frequency(f64::from(root));
    // The two-point mean in the loop adds half a frame of delay.
    let delay = (rate / wanted - 0.5).round() as usize;
    let exact = rate / (delay as f64 + 0.5);
    let mut random = Random(u32::from(root) + 99);
    let mut line: Vec<f64> = (0..delay).map(|_| random.next()).collect();
    // A soft pick: low-pass the start noise.
    for _ in 0..3 {
        for i in 1..delay {
            line[i] = 0.5 * (line[i] + line[i - 1]);
        }
    }
    let length = (1.5 * rate) as usize;
    let mut data = Vec::with_capacity(length);
    let mut previous = 0.0;
    for i in 0..length {
        let current = line[i % delay];
        let next = 0.996 * 0.5 * (current + previous);
        previous = current;
        line[i % delay] = next;
        data.push(current);
    }
    let (data, looped) = shape_sound(&data, Shape::Shot(1.5));
    (data, looped, 1200.0 * (exact / wanted).log2())
}
