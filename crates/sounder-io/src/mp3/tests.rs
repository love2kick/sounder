use std::fs::File;

use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::{MetadataOptions, StandardTag};

use super::*;
use sounder_test_dir::TestDir;

fn dir(name: &str) -> TestDir {
    TestDir::new(&format!("mp3-{name}"))
}

/// A stereo test signal: two tones and a beat of noise bursts.
fn signal(frames: usize, rate: u32) -> Vec<f32> {
    let mut noise = 1_u32;
    (0..frames)
        .flat_map(|n| {
            let t = n as f32 / rate as f32;
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let burst = if n % (rate as usize / 4) < 2_000 {
                (noise >> 8) as f32 / (1 << 24) as f32 - 0.5
            } else {
                0.0
            };
            let a = 0.3 * (std::f32::consts::TAU * 220.0 * t).sin();
            let b = 0.2 * (std::f32::consts::TAU * 1_760.0 * t).sin();
            [a + 0.3 * burst, b + 0.3 * burst]
        })
        .collect()
}

/// The decoded samples (interleaved), the channels, the rate and the
/// standard tags of a file, with symphonia as in the importer.
fn decode(path: &Path) -> (Vec<f32>, usize, u32, Vec<StandardTag>) {
    let mut hint = Hint::new();
    hint.with_extension("mp3");
    let stream = MediaSourceStream::new(
        Box::new(File::open(path).unwrap()),
        MediaSourceStreamOptions::default(),
    );
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            stream,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .unwrap();
    let tags = format
        .metadata()
        .skip_to_latest()
        .map(|r| r.media.tags.iter().filter_map(|t| t.std.clone()).collect())
        .unwrap_or_default();
    let track = format.default_track(TrackType::Audio).unwrap();
    let Some(CodecParameters::Audio(params)) = track.codec_params.clone() else {
        panic!("no audio track");
    };
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .unwrap();
    let (mut samples, mut channels, mut rate) = (Vec::new(), 0, 0);
    let mut buffer = Vec::new();
    while let Ok(Some(packet)) = format.next_packet() {
        let decoded = decoder.decode(&packet).unwrap();
        channels = decoded.spec().channels().count();
        rate = decoded.spec().rate();
        buffer.resize(decoded.samples_interleaved(), 0.0);
        decoded.copy_to_slice_interleaved(&mut buffer);
        samples.extend_from_slice(&buffer);
    }
    (samples, channels, rate, tags)
}

fn rms(samples: &[f32]) -> f32 {
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

fn export(path: &Path, settings: &Mp3Settings, samples: &[f32], rate: u32) {
    let mut export = Mp3Export::create(path, settings, rate, 2).unwrap();
    // Blocks of the size of a render block, as in an export.
    for block in samples.chunks(1_024) {
        export.write(block).unwrap();
    }
    export.finish().unwrap();
}

#[test]
fn mp3_is_gapless_and_keeps_the_level_and_the_tags() {
    let dir = dir("gapless");
    let path = dir.join("mix.mp3");
    let frames = 3 * 44_100 + 777;
    let input = signal(frames, 44_100);
    let settings = Mp3Settings {
        bitrate: Mp3Bitrate::Cbr320,
        tags: Mp3Tags {
            title: "Neon Ümlaut".into(),
            artist: "Sounder".into(),
            album: String::new(),
            bpm: Some(174),
            key: Some("F#m".into()),
        },
    };
    export(&path, &settings, &input, 44_100);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "no temporary file");
    let (output, channels, rate, tags) = decode(&path);
    assert_eq!((channels, rate), (2, 44_100));
    // The Info frame gives the delay and the padding: the exact length.
    assert_eq!(output.len(), input.len());
    // The samples line up: the difference is the coding noise only.
    let error: Vec<f32> = output.iter().zip(&input).map(|(o, i)| o - i).collect();
    let snr = 20.0 * (rms(&input) / rms(&error)).log10();
    assert!(snr > 20.0, "signal to noise {snr:.1} dB");
    let level = 20.0 * (rms(&output) / rms(&input)).log10();
    assert!(level.abs() < 0.1, "level change {level:.2} dB");
    let peak = output.iter().fold(0.0_f32, |p, s| p.max(s.abs()));
    assert!(peak < 1.0, "peak {peak}");

    let text = |t: &StandardTag| match t {
        StandardTag::TrackTitle(s) => Some(("title", s.to_string())),
        StandardTag::Artist(s) => Some(("artist", s.to_string())),
        StandardTag::Album(s) => Some(("album", s.to_string())),
        StandardTag::Bpm(b) => Some(("bpm", b.to_string())),
        StandardTag::InitialKey(s) => Some(("key", s.to_string())),
        _ => None,
    };
    let mut found: Vec<_> = tags.iter().filter_map(text).collect();
    found.sort();
    assert_eq!(
        found,
        [
            ("artist", "Sounder".to_owned()),
            ("bpm", "174".to_owned()),
            ("key", "F#m".to_owned()),
            ("title", "Neon Ümlaut".to_owned()),
        ]
    );
}

#[test]
fn each_bit_rate_gives_a_file_of_the_range_length() {
    let dir = dir("rates");
    let frames = 44_100 / 2 + 5;
    for rate in MP3_RATES {
        let input = signal(frames, rate);
        for bitrate in Mp3Bitrate::ALL {
            let path = dir.join(format!("{}-{rate}.mp3", bitrate.label()));
            let settings = Mp3Settings {
                bitrate,
                tags: Mp3Tags::default(),
            };
            export(&path, &settings, &input, rate);
            let (output, _, decoded_rate, _) = decode(&path);
            assert_eq!(decoded_rate, rate);
            assert_eq!(output.len(), input.len(), "{bitrate} at {rate} Hz");
        }
    }
    // A higher bit rate gives a larger file.
    let size = |label: &str| {
        fs::metadata(dir.join(format!("{label}-44100.mp3")))
            .unwrap()
            .len()
    };
    assert!(size("128") < size("192") && size("192") < size("320"));
}

#[test]
fn an_empty_render_gives_a_valid_file() {
    let dir = dir("empty");
    let path = dir.join("empty.mp3");
    export(&path, &Mp3Settings::default(), &[], 48_000);
    let (output, channels, _, _) = decode(&path);
    assert_eq!(channels, 2);
    assert!(output.is_empty());
}

#[test]
fn wrong_settings_and_a_stop_leave_no_file() {
    let dir = dir("errors");
    let path = dir.join("x.mp3");
    let settings = Mp3Settings::default();
    assert!(Mp3Export::create(&path, &settings, 96_000, 2).is_err());
    assert!(Mp3Export::create(&path, &settings, 44_100, 6).is_err());
    let mut export = Mp3Export::create(&path, &settings, 44_100, 2).unwrap();
    export.write(&signal(10_000, 44_100)).unwrap();
    drop(export);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
}

#[test]
fn tags_and_bit_rates_have_their_bytes_and_names() {
    assert_eq!(sync_safe(0x0FFF_FFFF), [0x7F; 4]);
    assert_eq!(sync_safe(200), [0, 0, 1, 0x48]);
    assert!(Mp3Tags::default().id3v2().is_empty());
    let tag = Mp3Tags {
        title: "A".into(),
        ..Mp3Tags::default()
    }
    .id3v2();
    assert_eq!(&tag[..10], b"ID3\x03\x00\x00\x00\x00\x00\x0C");
    assert_eq!(&tag[10..], b"TIT2\x00\x00\x00\x02\x00\x00\x00A");
    for bitrate in Mp3Bitrate::ALL {
        assert_eq!(Mp3Bitrate::parse(bitrate.label()), Some(bitrate));
    }
    assert_eq!(Mp3Bitrate::parse("V0"), Some(Mp3Bitrate::V0));
    assert_eq!(Mp3Bitrate::parse("24"), None);
    assert_eq!(Mp3Bitrate::Cbr320.to_string(), "320 kbps");
}
