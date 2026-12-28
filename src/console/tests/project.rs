//! The project, the export and the paths.

use sounder_io::export::{FileType, WavFormat};
use sounder_io::mp3::Mp3Bitrate;

use crate::project_io::ExportContent;

use super::*;

#[test]
fn reads_project_commands() {
    assert_eq!(
        parse("save"),
        Ok(Some(ConsoleCommand::Project(ProjectCommand::Save(None))))
    );
    assert_eq!(
        parse("save /tmp/my song.sounder"),
        Ok(Some(ConsoleCommand::Project(ProjectCommand::Save(Some(
            PathBuf::from("/tmp/my song.sounder")
        )))))
    );
    assert_eq!(
        parse("open \"/a b/x.sounder\""),
        Ok(Some(ConsoleCommand::Project(ProjectCommand::Open(
            PathBuf::from("/a b/x.sounder")
        ))))
    );
    assert!(parse("open").is_err());
    assert_eq!(
        parse("new"),
        Ok(Some(ConsoleCommand::Project(ProjectCommand::New)))
    );
    assert_eq!(
        parse("relink 2 /x/y.wav"),
        Ok(Some(ConsoleCommand::Project(ProjectCommand::Relink(
            2,
            PathBuf::from("/x/y.wav")
        ))))
    );
    assert!(parse("relink 0 /x").is_err());
    assert!(parse("saveas x").is_err());
}

#[test]
fn reads_export_options_and_path() {
    let Ok(Some(ConsoleCommand::Project(ProjectCommand::Export(request)))) =
        parse("export 16 loop tail=0.5 stems /tmp/a b.wav")
    else {
        panic!("export must parse");
    };
    assert_eq!(request.format, WavFormat::Int16);
    assert_eq!(request.range, ExportRange::Loop);
    assert_eq!(request.tail_seconds, 0.5);
    assert_eq!(request.content, ExportContent::Stems);
    assert_eq!(request.path, PathBuf::from("/tmp/a b.wav"));

    let Ok(Some(ConsoleCommand::Project(ProjectCommand::Export(request)))) =
        parse("export 16 5-8 dither session /tmp/x.flac")
    else {
        panic!("export must parse");
    };
    assert_eq!(request.range, ExportRange::Bars(5, 8));
    assert!(request.dither);
    assert_eq!(request.file_type, FileType::Flac);
    assert_eq!(request.content, ExportContent::SessionClips);
    assert!(parse("export 32f x.flac").is_err());

    let Ok(Some(ConsoleCommand::Project(ProjectCommand::Export(request)))) =
        parse("export mix.wav")
    else {
        panic!("export must parse");
    };
    assert_eq!(request.format, WavFormat::Int24);
    assert_eq!(request.range, ExportRange::Arrangement);
    assert_eq!(request.tail_seconds, DEFAULT_EXPORT_TAIL);
    assert_eq!(request.content, ExportContent::Mix);
    assert!(!request.dither);
    assert!(parse("export 24").is_err());
    assert!(parse("export tail=99 x.wav").is_err());
}

#[test]
fn reads_mp3_export_options() {
    let Ok(Some(ConsoleCommand::Project(ProjectCommand::Export(request)))) =
        parse(r#"export mp3 320 "/tmp/my song.mp3""#)
    else {
        panic!("export must parse");
    };
    assert_eq!(request.file_type, FileType::Mp3);
    assert_eq!(request.mp3.bitrate, Mp3Bitrate::Cbr320);
    assert_eq!(request.mp3.sample_rate, 44_100);
    assert_eq!(request.path, PathBuf::from("/tmp/my song.mp3"));

    let Ok(Some(ConsoleCommand::Project(ProjectCommand::Export(request)))) =
        parse(r#"export v0 48k stems artist="The Band" album=Demo title="A b" /tmp/mix"#)
    else {
        panic!("export must parse");
    };
    assert_eq!(request.file_type, FileType::Mp3);
    assert_eq!(request.mp3.bitrate, Mp3Bitrate::V0);
    assert_eq!(request.mp3.sample_rate, 48_000);
    assert_eq!(request.content, ExportContent::Stems);
    assert_eq!(
        (request.mp3.artist.as_str(), request.mp3.album.as_str()),
        ("The Band", "Demo")
    );
    assert_eq!(request.mp3.title, "A b");
    assert_eq!(request.path, PathBuf::from("/tmp/mix"));

    let Ok(Some(ConsoleCommand::Project(ProjectCommand::Export(request)))) = parse("export x.mp3")
    else {
        panic!("export must parse");
    };
    assert_eq!(request.file_type, FileType::Mp3);
    assert_eq!(request.mp3.margin_db, 0.0);
    // D118: a margin under the encoder.
    let Ok(Some(ConsoleCommand::Project(ProjectCommand::Export(request)))) =
        parse("export margin=0.5 x.mp3")
    else {
        panic!("export must parse");
    };
    assert_eq!(request.mp3.margin_db, 0.5);
    assert!(parse("export margin=9 x.mp3").is_err());
    let Ok(Some(ConsoleCommand::Project(ProjectCommand::Export(request)))) =
        parse("export lufs=-8.5 tp=-0.5 x.mp3")
    else {
        panic!("export must parse");
    };
    let target = request.target.unwrap();
    assert_eq!((target.lufs, target.true_peak), (-8.5, -0.5));
    for wrong in [
        "export tp=-1 x.wav",
        "export lufs=9 x.wav",
        "export lufs=loud x.wav",
        "export lufs=-9 session x.wav",
        "export lufs=-9 margin=1 x.mp3",
    ] {
        assert!(parse(wrong).is_err(), "{wrong}");
    }
    assert!(parse("export margin=1 x.wav").is_err());
    assert!(parse("export 192 x.wav").is_err());
    assert!(parse("export wav 48k x").is_err());
    // D126: the error tells why WAV takes no sample rate.
    let error = parse("export wav 24 48k x.wav").unwrap_err();
    assert!(error.contains("sample rate of the audio engine"), "{error}");
    assert!(HELP.contains("MP3 only"));
}

#[test]
fn path_commands_take_quoted_paths_like_export() {
    // D125: `exportsong "PATH"` kept the quotes in the path.
    assert_eq!(
        parse(r#"exportsong "/tmp/my song.mid""#),
        Ok(Some(ConsoleCommand::Notes(NotesCommand::ExportSong(
            "/tmp/my song.mid".into()
        ))))
    );
    assert_eq!(
        parse("exportsong /tmp/my song.mid"),
        Ok(Some(ConsoleCommand::Notes(NotesCommand::ExportSong(
            "/tmp/my song.mid".into()
        ))))
    );
    assert!(matches!(
        parse(r#"kit 2 "/tmp/a kit.sounderkit""#),
        Ok(Some(ConsoleCommand::Drums(DrumCommand::LoadKit(_, path)))) if path == std::path::Path::new("/tmp/a kit.sounderkit")
    ));
}
