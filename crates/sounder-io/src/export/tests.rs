use super::*;
use sounder_test_dir::TestDir;

fn dir(name: &str) -> TestDir {
    TestDir::new(&format!("export-{name}"))
}

const SIGNAL: [f32; 6] = [0.0, 0.5, -0.5, 1.0, -1.5, 0.25];

#[test]
fn each_format_has_its_header_and_values() {
    let dir = dir("formats");
    for format in WavFormat::ALL {
        let path = dir.join(format!("{}.wav", format.label()));
        let mut export = WavExport::create(&path, format, 44_100, 2).unwrap();
        export.write(&SIGNAL).unwrap();
        export.finish().unwrap();

        let mut reader = hound::WavReader::open(&path).unwrap();
        let spec = reader.spec();
        assert_eq!((spec.sample_rate, spec.channels), (44_100, 2));
        assert_eq!(reader.duration(), 3);
        let values: Vec<f32> = match format {
            WavFormat::Int16 => {
                assert_eq!(
                    (spec.bits_per_sample, spec.sample_format),
                    (16, hound::SampleFormat::Int)
                );
                reader
                    .samples::<i32>()
                    .map(|s| s.unwrap() as f32 / 32_767.0)
                    .collect()
            }
            WavFormat::Int24 => {
                assert_eq!(
                    (spec.bits_per_sample, spec.sample_format),
                    (24, hound::SampleFormat::Int)
                );
                reader
                    .samples::<i32>()
                    .map(|s| s.unwrap() as f32 / 8_388_607.0)
                    .collect()
            }
            WavFormat::Float32 => {
                assert_eq!(
                    (spec.bits_per_sample, spec.sample_format),
                    (32, hound::SampleFormat::Float)
                );
                reader.samples::<f32>().map(Result::unwrap).collect()
            }
        };
        // Integer formats clamp -1.5 to -1. Float keeps it.
        let expected: Vec<f32> = SIGNAL
            .iter()
            .map(|&s| {
                if format == WavFormat::Float32 {
                    s
                } else {
                    s.clamp(-1.0, 1.0)
                }
            })
            .collect();
        for (value, expected) in values.iter().zip(&expected) {
            assert!(
                (value - expected).abs() < 1e-4,
                "{format}: {value} != {expected}"
            );
        }
    }
}

#[test]
fn unfinished_export_leaves_no_file() {
    let dir = dir("unfinished");
    let path = dir.join("mix.wav");
    let mut export = WavExport::create(&path, WavFormat::Int16, 48_000, 2).unwrap();
    export.write(&SIGNAL).unwrap();
    drop(export);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
}

fn decode(path: &Path) -> (usize, Vec<f32>) {
    let options = crate::import::ImportOptions {
        sample_rate: 44_100,
        cache_dir: sounder_test_dir::process_dir().join("cache"),
        stream_threshold: u64::MAX,
    };
    let audio = crate::import::import_audio_file(path, &options).unwrap();
    let crate::import::ImportedSource::Memory(buffer) = audio.source else {
        panic!("the file is not in memory");
    };
    (audio.channels, buffer.channel(0).unwrap().to_vec())
}

#[test]
fn flac_export_decodes_to_the_same_values() {
    let dir = dir("flac");
    let path = dir.join("mix.flac");
    // Two full blocks of 4096 frames and a short last block.
    let signal: Vec<f32> = (0..8_292)
        .flat_map(|n| {
            let s = (n as f32 * 0.05).sin() * 0.5;
            [s, -s]
        })
        .collect();
    let mut export = AudioExport::create(
        &path,
        FileType::Flac,
        WavFormat::Int24,
        false,
        &Mp3Settings::default(),
        44_100,
        2,
    )
    .unwrap();
    export.write(&signal).unwrap();
    export.finish().unwrap();
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    let (channels, left) = decode(&path);
    assert_eq!(channels, 2);
    assert_eq!(left.len(), 8_292);
    for (n, value) in left.iter().enumerate() {
        assert!((value - signal[2 * n]).abs() < 1e-5, "frame {n}");
    }
    assert!(
        FlacExport::create(&path, WavFormat::Float32, false, 44_100, 2).is_err(),
        "FLAC has no float samples"
    );
}

/// Phase 135: a hit after silence and full-scale noise lost blocks.
#[test]
fn loud_noise_in_a_24_bit_flac_file_keeps_all_blocks() {
    let dir = dir("flac-loud");
    for (index, level) in [0.4, 0.7, 1.0].into_iter().enumerate() {
        let path = dir.join(format!("{index}.flac"));
        let mut state = 0x1234_5678_u32;
        let signal: Vec<f32> = (0..2 * 20_000)
            .map(|n| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                let noise = state as f32 / u32::MAX as f32 * 2.0 - 1.0;
                if n < 9_000 { 0.0 } else { noise * level }
            })
            .collect();
        let mut export = FlacExport::create(&path, WavFormat::Int24, false, 44_100, 2).unwrap();
        export.write(&signal);
        export.finish().unwrap();
        // Noise does not get smaller, but not much larger either.
        assert!(fs::metadata(&path).unwrap().len() < 6 * 20_000 + 1_000);
        let (_, left) = decode(&path);
        assert_eq!(left.len(), 20_000);
        for (n, value) in left.iter().enumerate() {
            assert!((value - signal[2 * n]).abs() < 1e-6, "{level}, frame {n}");
        }
    }
}

#[test]
fn dither_adds_noise_of_one_step() {
    let mut dither = Dither::new();
    let values: Vec<f32> = (0..10_000).map(|_| dither.next()).collect();
    assert!(values.iter().all(|v| (-1.0..=1.0).contains(v)));
    let mean = values.iter().sum::<f32>() / values.len() as f32;
    assert!(mean.abs() < 0.02);
    // Silence stays near silence: at most one step.
    let mut dither = Dither::new();
    for _ in 0..1_000 {
        assert!(to_int(0.0, 16, dither.next()).abs() <= 1);
    }
    // A level of half a step: dither makes the mean right, rounding gives 0 or 1 always.
    let half = 0.5 / 32_767.0;
    let mut dither = Dither::new();
    let mean = (0..20_000)
        .map(|_| to_int(half, 16, dither.next()) as f32)
        .sum::<f32>()
        / 20_000.0;
    assert!((mean - 0.5).abs() < 0.05, "mean {mean}");
}

#[test]
fn file_types_parse_their_extensions() {
    for file_type in FileType::ALL {
        assert_eq!(FileType::parse(file_type.extension()), Some(file_type));
    }
    assert_eq!(
        FileType::of_path(Path::new("a/b.FLAC")),
        Some(FileType::Flac)
    );
    assert_eq!(FileType::of_path(Path::new("a/b.MP3")), Some(FileType::Mp3));
    assert_eq!(FileType::of_path(Path::new("a/b.ogg")), None);
}

#[test]
fn formats_parse_their_labels() {
    for format in WavFormat::ALL {
        assert_eq!(WavFormat::parse(format.label()), Some(format));
    }
    assert_eq!(WavFormat::parse("32"), Some(WavFormat::Float32));
    assert_eq!(WavFormat::parse("8"), None);
}
