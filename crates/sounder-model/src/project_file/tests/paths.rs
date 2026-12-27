//! The paths of the files next to the project.

use super::*;

/// D96: a file in a folder next to the project folder keeps a path with
/// `..`: the project opens after a move of both folders.
#[test]
fn a_file_next_to_the_project_folder_has_a_relative_path() {
    let mut project = Project::new();
    project.add_audio_track(
        "Drums",
        Some(PathBuf::from("/music/audio/drums.wav")),
        audio_clip(1_000, 0.0),
    );
    let (file, _) = ProjectFile::new(&project, transport(), Some(Path::new("/music/song")));
    let text = file.to_text().unwrap();
    assert!(text.contains("\"../audio/drums.wav\""), "{text}");
    let moved = Path::new("/home/other/music/song");
    let loaded = ProjectFile::from_text(&text)
        .unwrap()
        .into_project(Some(moved));
    assert_eq!(
        loaded.files,
        [PathBuf::from("/home/other/music/audio/drums.wav")]
    );
}

#[test]
fn the_sample_zones_of_a_plugin_state_get_relative_paths() {
    use sounder_core::zones::{ZoneDef, ZoneMap, decode_zones, replace_zones};
    let base = &absolute("/music/song");
    let kick = absolute("/music/drums/kick.wav");
    let map = ZoneMap {
        zones: vec![ZoneDef {
            file: Some(kick.to_str().unwrap().into()),
            ..ZoneDef::default()
        }],
    };
    let state = replace_zones("sounder-synth 1\n", &map).into_bytes();
    let plugin = PluginRef {
        id: "org.sounder.workstation".into(),
        name: "Workstation".into(),
        vendor: "Sounder".into(),
        version: "1.0.0".into(),
        params: Vec::new(),
        state: Some(state.clone()),
        favorites: Vec::new(),
        isolated: false,
        format: Default::default(),
    };
    let mut project = Project::new();
    let track = project.add_midi_track(
        "Sampler",
        Some(InstrumentModel {
            kind: InstrumentKind::Plugin,
            params: Vec::new(),
            samples: Vec::new(),
            plugin: Some(plugin),
            rack: None,
            pad_chains: Vec::new(),
            zones: Vec::new(),
            mods: Default::default(),
            waves: Default::default(),
            route: Default::default(),
            patch: None,
            compare: None,
        }),
    );
    let (file, _) = ProjectFile::new(&project, transport(), Some(base));
    let saved = file.tracks[0].instrument.as_ref().unwrap();
    let saved = saved.plugin.as_ref().unwrap().state.as_deref().unwrap();
    let saved = decode_zones(std::str::from_utf8(saved).unwrap());
    assert_eq!(saved.zones[0].file.as_deref(), Some("../drums/kick.wav"));
    let loaded = ProjectFile::from_text(&file.to_text().unwrap())
        .unwrap()
        .into_project(Some(base))
        .project;
    let instrument = loaded.track(track).unwrap().instrument.as_ref().unwrap();
    assert_eq!(instrument.plugin.as_ref().unwrap().state, Some(state));
}

#[test]
fn paths_in_project_folder_are_relative() {
    let base = Path::new("/projects/song");
    assert_eq!(
        relative_path(&base.join("audio/a.wav"), Some(base)),
        PathBuf::from("audio/a.wav")
    );
    assert_eq!(
        relative_path(Path::new("/samples/b.wav"), Some(base)),
        absolute("/samples/b.wav")
    );
    assert_eq!(
        relative_path(Path::new("/samples/b.wav"), None),
        absolute("/samples/b.wav")
    );
    // D96: a file next to the project folder gets a path with `..`.
    assert_eq!(
        relative_path(Path::new("/projects/audio/kick.wav"), Some(base)),
        PathBuf::from("../audio/kick.wav")
    );
    assert_eq!(
        relative_path(Path::new("/projects/song/../audio/kick.wav"), Some(base)),
        PathBuf::from("../audio/kick.wav")
    );
    assert_eq!(
        resolve_path(Path::new("../audio/kick.wav"), Some(base)),
        PathBuf::from("/projects/audio/kick.wav")
    );
    assert_eq!(
        resolve_path(Path::new("./audio/../a.wav"), Some(base)),
        base.join("a.wav")
    );
    assert_eq!(
        resolve_path(Path::new("audio/a.wav"), Some(base)),
        base.join("audio/a.wav")
    );
    assert_eq!(
        resolve_path(Path::new("/x/a.wav"), Some(base)),
        PathBuf::from("/x/a.wav")
    );
}

#[test]
fn clip_without_file_gives_warning() {
    let mut project = Project::new();
    let track = project.add_track("t");
    let id = project.new_clip_id();
    let clip = TimelineClip {
        color: None,
        id,
        name: "take".into(),
        file: None,
        content: TimelineContent::Audio(AudioTimelineClip::new(audio_clip(10, 0.0))),
        envelopes: Vec::new(),
    };
    project.insert_clip(track, clip);
    let (file, warnings) = ProjectFile::new(&project, transport(), None);
    assert_eq!(warnings.len(), 1);
    assert!(file.tracks[0].clips.is_empty());
}
