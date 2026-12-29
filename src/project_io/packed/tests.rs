//! Tests of the packed project: the way there and back, the paths of the sender, and files that
//! want to do harm.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use sounder_model::notes::{LastEdits, ProjectNote};
use sounder_model::project_file::ProjectFile;
use sounder_model::session::Quantization;
use sounder_model::{
    AudioTimelineClip, ChannelTarget, ClipModel, ClipParams, ClipSource, DeviceKind, PluginFormat,
    PluginRef, Project, TimelineContent, TransportFile,
};
use sounder_test_dir::TestDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use super::*;

/// Give a project with an audio clip of each file.
fn song(files: &[PathBuf]) -> PackSource {
    let mut project = Project::new();
    let track = project.add_track("Drums");
    for file in files {
        let audio = AudioTimelineClip::new(ClipModel {
            source: ClipSource::placeholder(48_000),
            sample_rate: 48_000,
            params: ClipParams::full(4_800, 0.0, 48_000.0),
        });
        let content = TimelineContent::Audio(audio);
        let clip = project.add_clip(track, "hit", Some(file.clone()), content);
        clip.expect("the track is there");
    }
    PackSource {
        project,
        transport: TransportFile {
            tempo: 120.0,
            numerator: 4,
            denominator: 4,
            loop_start: 0.0,
            loop_end: 3_840.0,
            loop_enabled: false,
            metronome: false,
            launch_quantization: Quantization::Bar,
        },
        midi_map: Vec::new(),
        key_map: Vec::new(),
        notes: Vec::new(),
        last_edits: None,
        folder: None,
        home: None,
    }
}

/// Write `data` to a new file below `dir`.
fn write(dir: &Path, name: &str, data: &[u8]) -> PathBuf {
    let path = dir.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, data).unwrap();
    path
}

fn request(path: PathBuf) -> PackRequest {
    PackRequest {
        path,
        skip_missing: false,
        replace: false,
    }
}

fn pack_now(source: PackSource, path: PathBuf) -> Result<Packed, String> {
    pack(source, &request(path), &ExportProgress::default())
}

fn unpack_now(path: &Path, folder: &Path) -> Result<Unpacked, String> {
    unpack(path, folder, &ExportProgress::default())
}

/// Give the names in the folder `dir`, sorted.
fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = (fs::read_dir(dir).unwrap())
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Give the names and the bytes of the files in a packed project.
fn content(path: &Path) -> Vec<(String, Vec<u8>)> {
    let mut zip = ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    let mut files = Vec::new();
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).unwrap();
        let mut data = Vec::new();
        entry.read_to_end(&mut data).unwrap();
        files.push((entry.name().unwrap().into_owned(), data));
    }
    files
}

/// Give the text of the project in a packed project.
fn text_of(path: &Path) -> String {
    let files = content(path);
    let project = files
        .into_iter()
        .find(|(name, _)| name.ends_with(".sounder"));
    String::from_utf8(project.expect("a project").1).unwrap()
}

/// Write a ZIP file with these entries.
fn zip_file(path: &Path, entries: &[(&str, &[u8])]) {
    let mut zip = ZipWriter::new(fs::File::create(path).unwrap());
    for (name, data) in entries {
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        zip.start_file(*name, options).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap();
}

/// Give the project text of a song with the one file `audio/a.wav`.
fn project_text() -> String {
    let source = song(&[PathBuf::from("/data/sounds/a.wav")]);
    let files = source.files();
    source.text(&files).unwrap().0
}

/// Check that an open of `path` gives an error with `words` and leaves nothing.
fn refuses(path: &Path, words: &str) {
    let dir = TestDir::new("packed-refused");
    let target = dir.join("target");
    fs::create_dir(&target).unwrap();
    let error = unpack_now(path, &target).expect_err(words);
    assert!(error.contains(words), "{words}: {error}");
    assert_eq!(names(&target), Vec::<String>::new(), "{words}");
    assert_eq!(names(&dir), ["target"], "{words}");
}

#[test]
fn a_packed_project_opens_in_another_folder_with_the_same_bytes() {
    let dir = TestDir::new("packed");
    let loud = write(&dir, "one/Hit.wav", &[1; 3_000_000]);
    let soft = write(&dir, "two/hit.wav", b"soft");
    let device = write(&dir, "two/con.wav", b"a name that Windows keeps");
    let source = song(&[loud.clone(), soft, device]);
    let facts = source.facts();
    assert_eq!((facts.files, facts.bytes), (3, 3_000_029));
    let packed = pack_now(source, dir.join("My song")).unwrap();
    assert_eq!(packed.path, dir.join("My song.zip"));
    assert_eq!(packed.facts, facts);
    assert_eq!(packed.size, fs::metadata(&packed.path).unwrap().len());
    assert_eq!(names(&dir), ["My song.zip", "one", "two"]);
    let files: Vec<String> = content(&packed.path).into_iter().map(|f| f.0).collect();
    assert_eq!(
        files,
        [
            "My song/My song.sounder",
            "My song/audio/Hit.wav",
            "My song/audio/hit-2.wav",
            "My song/audio/con_.wav",
        ]
    );

    // The original can go away: nothing of it is needed.
    fs::remove_dir_all(dir.join("one")).unwrap();
    fs::remove_dir_all(dir.join("two")).unwrap();
    let place = dir.join("place");
    fs::create_dir(&place).unwrap();
    let unpacked = unpack_now(&packed.path, &place).unwrap();
    assert_eq!(unpacked.project, place.join("My song/My song.sounder"));
    assert_eq!((unpacked.files, unpacked.missing.len()), (3, 0));
    let audio = place.join("My song/audio");
    assert_eq!(fs::read(audio.join("Hit.wav")).unwrap(), [1; 3_000_000]);
    assert_eq!(fs::read(audio.join("hit-2.wav")).unwrap(), b"soft");
    let text = fs::read_to_string(&unpacked.project).unwrap();
    let file = ProjectFile::from_text(&text).unwrap();
    let project = file.into_project(Some(&place.join("My song"))).project;
    let expected = ["Hit.wav", "hit-2.wav", "con_.wav"].map(|name| audio.join(name));
    assert_eq!(project.files(), expected);

    // A second open takes another folder and changes no file.
    fs::write(&unpacked.project, "my work").unwrap();
    let second = unpack_now(&packed.path, &place).unwrap();
    assert_eq!(second.project, place.join("My song 2/My song.sounder"));
    assert_eq!(fs::read(&unpacked.project).unwrap(), b"my work");
    assert_eq!(names(&place), ["My song", "My song 2"]);
}

#[test]
fn a_packed_project_has_no_path_of_the_sender() {
    let dir = TestDir::new("packed-private");
    let home = dir.join("someone");
    let hit = write(&home, "Music/Loops/hit.wav", b"x");
    let folder = home.join("Songs/Secret plan");
    let mut source = song(std::slice::from_ref(&hit));
    source.home = Some(home.clone());
    source.folder = Some(folder.clone());
    source.notes = vec![ProjectNote {
        id: 1,
        text: format!(
            "take from {} and \"{}\", old: /home/bob/x.wav, C:\\Users\\bob\\y.wav",
            hit.display(),
            folder.join("mix.wav").display()
        ),
        done: false,
        position: None,
        track: None,
        time: 5,
        by_agent: false,
    }];
    source.last_edits = Some(LastEdits {
        time: 5,
        names: vec![format!("Load {}", hit.display())],
    });
    let track = source.project.tracks()[0].id;
    source.project.track_mut(track).unwrap().name = format!("from {}", home.display());
    let id = sounder_model::project_file::ProjectId::new(77);
    let packed = pack_now(source, dir.join("song.zip")).unwrap();
    let text = text_of(&packed.path);
    for private in ["someone", "bob", "Songs", &*dir.to_string_lossy()] {
        let place = text
            .find(private)
            .map(|at| &text[at.saturating_sub(40)..at + 20]);
        assert_eq!(place, None, "{private}");
    }
    let file = ProjectFile::from_text(&text).unwrap();
    assert_eq!(file.id, None);
    assert!(
        file.notes[0]
            .text
            .starts_with("take from Loops/hit.wav and \"Secret plan")
    );
    assert_eq!(file.last_edits.unwrap().names, ["Load Loops/hit.wav"]);
    // The bytes of the file have no path too, for example in the names of the entries.
    let bytes = fs::read(&packed.path).unwrap();
    assert!(!bytes.windows(7).any(|part| part == b"someone"));

    // Each open gives an own ID.
    let ids = [0, 1].map(|_| {
        let project = unpack_now(&packed.path, &dir).unwrap().project;
        let text = fs::read_to_string(project).unwrap();
        ProjectFile::from_text(&text).unwrap().id.expect("an ID")
    });
    assert!(ids[0] != ids[1] && !ids.contains(&id));
}

#[test]
fn missing_files_stop_the_pack_until_the_person_agrees() {
    let dir = TestDir::new("packed-missing");
    let there = write(&dir, "there.wav", b"x");
    let gone = dir.join("gone.wav");
    let source = song(&[there, gone.clone()]);
    assert_eq!(source.facts().missing, std::slice::from_ref(&gone));
    let error = pack_now(source.clone(), dir.join("song.zip")).unwrap_err();
    assert!(error.contains(&*gone.to_string_lossy()), "{error}");
    assert_eq!(names(&dir), ["there.wav"]);
    let request = PackRequest {
        skip_missing: true,
        ..request(dir.join("song.zip"))
    };
    let packed = pack(source, &request, &ExportProgress::default()).unwrap();
    assert_eq!((packed.facts.files, packed.facts.missing), (1, vec![gone]));
    let unpacked = unpack_now(&packed.path, &dir).unwrap();
    let missing: PathBuf = ["audio", "gone.wav"].iter().collect();
    assert_eq!(unpacked.missing, [missing.display().to_string()]);
    assert_eq!(unpacked.files, 1);
}

#[test]
fn an_existing_file_changes_only_when_the_person_said_so() {
    let dir = TestDir::new("packed-exists");
    let old = write(&dir, "song.zip", b"old");
    let hit = write(&dir, "hit.wav", b"x");
    let source = song(&[hit]);
    let error = pack_now(source.clone(), old.clone()).unwrap_err();
    assert!(error.contains("exists already"), "{error}");
    // The name gets its extension: this is the same file.
    assert!(pack_now(source.clone(), dir.join("song")).is_err());
    assert_eq!(fs::read(&old).unwrap(), b"old");
    let request = PackRequest {
        replace: true,
        ..request(old.clone())
    };
    pack(source, &request, &ExportProgress::default()).unwrap();
    assert_eq!(content(&old).len(), 2);
    assert_eq!(names(&dir), ["hit.wav", "song.zip"]);
}

#[test]
fn a_cancel_leaves_no_file() {
    let dir = TestDir::new("packed-cancel");
    let hit = write(&dir, "hit.wav", &[7; 100_000]);
    let source = song(&[hit]);
    let stopped = ExportProgress::default();
    stopped.cancel();
    let result = pack(source.clone(), &request(dir.join("song")), &stopped);
    assert_eq!(result, Err(PACK_CANCELLED.to_owned()));
    assert_eq!(names(&dir), ["hit.wav"]);
    let packed = pack_now(source, dir.join("song")).unwrap().path;
    let result = unpack(&packed, &dir, &stopped);
    assert_eq!(result, Err(PACK_CANCELLED.to_owned()));
    assert_eq!(names(&dir), ["hit.wav", "song.zip"]);
}

/// Only plugins of other makers are in the list, with a mark for a state that has a path.
#[test]
fn the_facts_name_the_plugins_of_other_makers() {
    let plugin = |id: &str, name: &str, state: &str| PluginRef {
        id: id.into(),
        name: name.into(),
        vendor: "Maker".into(),
        version: String::new(),
        params: Vec::new(),
        state: Some(state.as_bytes().to_vec()),
        favorites: Vec::new(),
        isolated: false,
        format: PluginFormat::Clap,
    };
    let mut source = song(&[]);
    for plugin in [
        plugin("x.reverb", "Big", "size 3"),
        plugin("x.sampler", "Loops", "file /home/bob/loop.wav"),
        plugin(sounder_fm6::ID, "FM", "/home/bob"),
    ] {
        let kind = DeviceKind::Plugin;
        let id = (source.project).add_device(ChannelTarget::Master, kind, Vec::new());
        source.project.device_mut(id.unwrap()).unwrap().plugin = Some(plugin);
    }
    let facts = source.facts();
    assert_eq!(facts.plugins, ["Big (Maker, CLAP)", "Loops (Maker, CLAP)"]);
    assert_eq!(facts.plugins_with_paths, ["Loops (Maker, CLAP)"]);
    let dir = TestDir::new("packed-plugins");
    let packed = pack_now(source, dir.join("song")).unwrap();
    let unpacked = unpack_now(&packed.path, &dir).unwrap();
    assert_eq!(unpacked.plugins, facts.plugins);
}

#[test]
fn names_that_leave_the_folder_or_are_not_safe_are_refused() {
    let dir = TestDir::new("packed-names");
    let path = dir.join("bad.zip");
    let text = project_text();
    let project = ("Song/Song.sounder", text.as_bytes());
    for name in [
        "../evil.wav",
        "Song/../../evil.wav",
        "Song/./evil.wav",
        "/evil.wav",
        "//server/share/evil.wav",
        "C:/evil.wav",
        "C:evil.wav",
        "Song\\..\\evil.wav",
        "Song/audio/evil.wav:stream",
        "Song/CON",
        "Song/audio/nul.wav",
        "Song/COM1.wav",
        "Song/end.",
        "Song/end ",
        "Song/a\u{1}b.wav",
    ] {
        zip_file(&path, &[project, (name, b"x")]);
        refuses(&path, "is not safe");
    }
    zip_file(
        &path,
        &[
            project,
            ("Song/audio/A.wav", b"1"),
            ("Song/audio/a.wav", b"2"),
        ],
    );
    refuses(&path, "upper and lower case");
}

#[test]
fn links_are_refused() {
    let dir = TestDir::new("packed-links");
    let path = dir.join("bad.zip");
    let mut zip = ZipWriter::new(fs::File::create(&path).unwrap());
    let options = SimpleFileOptions::default();
    zip.start_file("Song/Song.sounder", options).unwrap();
    zip.write_all(project_text().as_bytes()).unwrap();
    zip.add_symlink("Song/audio", "/tmp", options).unwrap();
    zip.finish().unwrap();
    refuses(&path, "is a link");
}

/// The names in the archive are good, but the project asks for a file of the computer.
#[test]
fn a_project_with_files_outside_its_folder_is_refused() {
    let dir = TestDir::new("packed-outside");
    let path = dir.join("bad.zip");
    let text = project_text();
    assert!(text.contains("\"audio/a.wav\""), "{text}");
    for file in ["../a.wav", "audio/../../a.wav", "/etc/hosts"] {
        let text = text.replace("audio/a.wav", file);
        zip_file(&path, &[("Song/Song.sounder", text.as_bytes())]);
        refuses(&path, "outside of its folder");
    }
}

/// Replace the size of the entry `name` in the list of the ZIP file at `path`.
fn tell_size(path: &Path, name: &str, size: u32) {
    let mut bytes = fs::read(path).unwrap();
    // The last place of the name is in the list at the end, 46 bytes after the start of its
    // row. The size is at byte 24 of the row.
    let at = bytes
        .windows(name.len())
        .rposition(|part| part == name.as_bytes());
    let row = at.unwrap() - 46;
    assert_eq!(&bytes[row..row + 4], b"PK\x01\x02");
    bytes[row + 24..row + 28].copy_from_slice(&size.to_le_bytes());
    fs::write(path, bytes).unwrap();
}

#[test]
fn too_many_and_too_large_files_are_refused() {
    let dir = TestDir::new("packed-large");
    let path = dir.join("bad.zip");
    let text = project_text();
    let entries = [
        ("Song/Song.sounder", text.as_bytes()),
        ("Song/audio/a.wav", &[5; 1_000]),
    ];
    zip_file(&path, &entries);
    tell_size(&path, "Song/audio/a.wav", 4_000_000_000);
    refuses(&path, "4.0 GB unpacked. The limit");
    // The list tells a small size, but there is more.
    zip_file(&path, &entries);
    tell_size(&path, "Song/audio/a.wav", 10);
    refuses(&path, "is damaged");
    zip_file(&path, &entries);
    tell_size(&path, "Song/Song.sounder", 10);
    refuses(&path, "its project file is damaged");

    let names: Vec<String> = (0..=10_000).map(|n| format!("Song/{n}.wav")).collect();
    let many: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b""[..])).collect();
    zip_file(&path, &many);
    refuses(&path, "The limit is 10000");
}

#[test]
fn a_cut_or_damaged_file_leaves_no_project() {
    let dir = TestDir::new("packed-damaged");
    let hit = write(&dir, "hit.wav", &[7; 50_000]);
    let path = pack_now(song(&[hit]), dir.join("song")).unwrap().path;
    let good = fs::read(&path).unwrap();
    for length in [
        0,
        10,
        1_000,
        good.len() / 2,
        good.len() - 30,
        good.len() - 1,
    ] {
        fs::write(&path, &good[..length]).unwrap();
        refuses(&path, "a part of the file is missing");
    }
    let mut bytes = good.clone();
    let audio = good.windows(100).position(|part| part == [7; 100]).unwrap();
    bytes[audio + 20_000] = 8;
    fs::write(&path, &bytes).unwrap();
    refuses(&path, "hit.wav is damaged");
    let mut bytes = good;
    bytes[200] ^= 0x55;
    fs::write(&path, bytes).unwrap();
    refuses(&path, "project file");
}

#[test]
fn a_file_that_is_no_packed_project_is_refused() {
    let dir = TestDir::new("packed-other");
    let path = dir.join("other.zip");
    let text = project_text();
    fs::write(&path, "RIFF").unwrap();
    refuses(&path, "no packed project");
    zip_file(&path, &[("Song/a.wav", b"x")]);
    refuses(&path, "one project file");
    let text = text.as_bytes();
    zip_file(&path, &[("a.sounder", text), ("b.sounder", text)]);
    refuses(&path, "one project file");
    zip_file(&path, &[("a.sounder", b"no project")]);
    refuses(&path, "Cannot open");
    refuses(&dir.join("not there.zip"), "Cannot open");
}

/// A person can pack a folder again with the system. Files that the project does not use, for
/// example programs, do not come out.
#[test]
fn only_the_files_of_the_project_come_out() {
    let dir = TestDir::new("packed-extra");
    let path = dir.join("again.zip");
    let text = project_text();
    zip_file(
        &path,
        &[
            ("run.sh", b"#!/bin/sh"),
            ("Song/setup.exe", b"MZ"),
            ("__MACOSX/._Song.sounder", b"\0"),
            ("Song/Song.sounder", text.as_bytes()),
            ("Song/audio/a.wav", b"sound"),
            ("Song/audio/b.wav", b"not used"),
        ],
    );
    let place = dir.join("place");
    fs::create_dir(&place).unwrap();
    let unpacked = unpack_now(&path, &place).unwrap();
    assert_eq!(unpacked.files, 1);
    assert_eq!(names(&place), ["Song"]);
    assert_eq!(names(&place.join("Song")), ["Song.sounder", "audio"]);
    assert_eq!(names(&place.join("Song/audio")), ["a.wav"]);
    // Without a folder in the file, the project gets one.
    zip_file(
        &path,
        &[("Song.sounder", text.as_bytes()), ("audio/a.wav", b"sound")],
    );
    let unpacked = unpack_now(&path, &place).unwrap();
    assert_eq!(unpacked.project, place.join("Song 2/Song.sounder"));
    assert_eq!(unpacked.files, 1);
}

/// Sounder never waits for a temporary file of another Sounder, and never deletes it.
#[test]
fn a_file_in_the_way_stays() {
    let dir = TestDir::new("packed-way");
    let name = format!(".song.zip.{}.tmp", std::process::id());
    let other = write(&dir, &name, b"other");
    let error = pack_now(song(&[]), dir.join("song")).unwrap_err();
    assert!(error.contains("is in the way"), "{error}");
    assert_eq!(fs::read(other).unwrap(), b"other");
}

#[test]
fn sizes_are_short() {
    for (bytes, text) in [
        (0, "0 KB"),
        (1, "1 KB"),
        (999_600, "1.0 MB"),
        (123_456_789, "123.5 MB"),
        (4_200_000_000, "4.2 GB"),
    ] {
        assert_eq!(size_text(bytes), text);
    }
}

/// The 64-bit form of ZIP. The source file has holes, so only the two copies need the disk.
#[test]
#[ignore = "writes 9 GB"]
fn a_file_over_4_gb_goes_through() {
    let dir = TestDir::new("packed-4gb");
    let size = 4_400_000_000;
    let long = dir.join("long.wav");
    let file = fs::File::create(&long).unwrap();
    file.set_len(size).unwrap();
    let small = write(&dir, "small.wav", b"after the long file");
    let packed = pack_now(song(&[long, small]), dir.join("song")).unwrap();
    assert!(packed.size > size);
    let unpacked = unpack_now(&packed.path, &dir).unwrap();
    let audio = unpacked.project.with_file_name("audio");
    assert_eq!(fs::metadata(audio.join("long.wav")).unwrap().len(), size);
    let small = fs::read(audio.join("small.wav")).unwrap();
    assert_eq!(small, b"after the long file");
}
