//! Window tests of phase 249: the window "Packed project", and the open of a packed project.

use sounder_test_dir::TestDir;

use super::support::*;
use super::*;
use crate::controller::{DeviceChoice, NewTrack};

/// Give the result of a file dialog to the window.
fn choose(harness: &mut Harness<'static, SounderApp>, file: PathBuf, target: DialogTarget) {
    let ctx = harness.ctx.clone();
    let state = harness.state_mut();
    let mut live = state.controller.take().expect("the window runs");
    let mut actions = Vec::new();
    state.dialog_done(&ctx, &mut live, (Some(vec![file]), target), &mut actions);
    state.controller = Some(live);
    assert!(actions.is_empty(), "{actions:?}");
}

/// Open the window from the File menu and wait for the facts.
fn open_pack(harness: &mut Harness<'static, SounderApp>) {
    click_exact(harness, "File");
    frames(harness, 3);
    click_label(harness, "Pack into one file…");
    wait_for(harness, "the facts", |h| shows_text(h, "Audio files: "));
}

#[test]
fn the_window_packs_the_song_and_opens_it_again() {
    let dir = TestDir::new("window-pack");
    let (mut harness, _) = midi_window();
    let song = dir.join("song.sounder");
    let live = controller_mut(&mut harness);
    live.save_project(Some(song.clone())).unwrap();
    open_pack(&mut harness);
    assert!(shows_text(&harness, "Audio files: 0"));
    assert!(!shows_text(&harness, "Missing audio files"));
    let button = rects_of(&harness, "Choose the file…")[0];
    let screen = harness.ctx.content_rect();
    assert!(screen.contains_rect(button));
    click_exact(&mut harness, "Close");
    frames(&mut harness, 2);
    assert!(!harness.state().file.pack.open);

    let target = DialogTarget::PackProject {
        name: "song".into(),
        skip_missing: false,
    };
    let zip = dir.join("gift.zip");
    choose(&mut harness, zip.clone(), target);
    wait_for(&mut harness, "the file", |h| {
        controller(h).pack_progress().is_none() && shows_text(h, "Packed the project")
    });
    assert!(zip.is_file());

    // The project opens at once if nothing is unsaved.
    let tracks = controller(&harness).project().tracks().len();
    let target = DialogTarget::PackedFolder(zip.clone());
    choose(&mut harness, dir.to_path_buf(), target);
    let gift = dir.join("gift").join("gift.sounder");
    wait_for(&mut harness, "the project", |h| {
        controller(h).project_path() == Some(&gift)
    });
    assert_eq!(controller(&harness).project().tracks().len(), tracks);

    // With unsaved changes, the window asks first. The unpacked project stays.
    let live = controller_mut(&mut harness);
    live.add_track(NewTrack::Midi(None), None).unwrap();
    let target = DialogTarget::PackedFolder(zip);
    choose(&mut harness, dir.to_path_buf(), target);
    wait_for(&mut harness, "the question", |h| {
        shows_text(h, "Do not save")
    });
    assert_eq!(controller(&harness).project_path(), Some(gift.as_path()));
    click_exact(&mut harness, "Do not save");
    let second = dir.join("gift 2").join("gift.sounder");
    wait_for(&mut harness, "the second project", |h| {
        controller(h).project_path() == Some(&second)
    });
}

/// The missing files show before the write, and no text moves the buttons.
#[test]
fn the_window_names_the_missing_files() {
    let dir = TestDir::new("window-pack-missing");
    let (mut harness, _) = midi_window();
    open_pack(&mut harness);
    let close = rects_of(&harness, "Close")[0];
    click_exact(&mut harness, "Close");
    let live = controller_mut(&mut harness);
    let kick = Path::new(env!("CARGO_MANIFEST_DIR")).join("demo/audio/drums/kick.wav");
    let copy = dir.join("kick.wav");
    std::fs::copy(kick, &copy).unwrap();
    let track = live.add_track(NewTrack::Audio, None).unwrap();
    let choice = DeviceChoice::Builtin(sounder_engine::DeviceKind::Convolution);
    let target = ChannelTarget::Track(track);
    let reverb = live.insert_device(target, None, &choice).unwrap();
    live.set_impulse(reverb, Some(copy.clone())).unwrap();
    wait_for(&mut harness, "the impulse", |h| {
        !controller(h).project().impulse_files().is_empty()
    });
    std::fs::remove_file(&copy).unwrap();
    open_pack(&mut harness);
    assert!(shows_text(&harness, "Missing audio files: 1"));
    assert!(shows_text(&harness, "kick.wav"));
    assert_eq!(rects_of(&harness, "Close")[0].y_range(), close.y_range());
    let button = rects_of(&harness, "Pack without the missing files…");
    assert_eq!(button.len(), 1);
    // A click into the window gives it the Escape key.
    let text = rects_of(&harness, "Send it to another person, or keep it.")[0];
    click_at(&mut harness, text.center(), Modifiers::NONE);
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(!harness.state().file.pack.open);
}
