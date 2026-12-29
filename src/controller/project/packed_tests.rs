//! Tests of the packed project and of "Collect and save" with the running program parts.

use std::fs;
use std::path::{Path, PathBuf};

use sounder_core::zones::decode_zones;
use sounder_model::ChannelTarget;
use sounder_test_dir::TestDir;

use crate::controller::mods::ModOwner;
use crate::controller::{Controller, InstrumentChoice, NewTrack, NoticeKind, offline_controller};
use crate::project_io::PackRequest;
use sounder_plugin::Owner;

/// Give a song with a running Workstation that has a zone of a file in `dir`, and an impulse file.
fn song(dir: &Path) -> (Controller, ModOwner) {
    crate::controller::register_builtin_synths();
    let mut c = offline_controller();
    c.stop_autosave();
    c.set_plugin_catalog(sounder_plugin::catalog::scan(
        &[],
        &sounder_plugin::catalog::Scanner::InProcess,
        None,
        false,
    ));
    let choice = InstrumentChoice::Plugin(sounder_workstation::ID.into());
    let track = c.add_track(NewTrack::Midi(Some(choice)), None).unwrap();
    drop(c.compile_graph(48_000));
    let kick = Path::new(env!("CARGO_MANIFEST_DIR")).join("demo/audio/drums/kick.wav");
    let sounds = dir.join("sounds");
    fs::create_dir(&sounds).unwrap();
    for name in ["zone.wav", "hall.wav"] {
        fs::copy(&kick, sounds.join(name)).unwrap();
    }
    let owner = ModOwner::Track(track);
    c.add_zone_files(owner, &[sounds.join("zone.wav")], 60)
        .unwrap();
    let kind = sounder_engine::DeviceKind::Convolution;
    let reverb = (c.project).add_device(ChannelTarget::Master, kind, Vec::new());
    c.project.device_mut(reverb.unwrap()).unwrap().impulse = Some(sounds.join("hall.wav"));
    (c, owner)
}

fn zone_file(c: &Controller, owner: ModOwner) -> PathBuf {
    let zones = c.zones(owner).unwrap().zones;
    zones[0].file.clone().expect("a file").into()
}

fn request(path: PathBuf) -> PackRequest {
    PackRequest {
        path,
        skip_missing: false,
        replace: false,
    }
}

/// Take the last notice.
fn last_notice(c: &mut Controller) -> (NoticeKind, String) {
    let notice = c.take_notices().pop().expect("a notice");
    (notice.kind, notice.text)
}

/// D233: the files of the zones go along, and the running plugin plays the copies: the next save
/// does not bring the old paths back.
#[test]
fn a_collect_takes_the_zones_of_a_running_workstation() {
    let dir = TestDir::new("collect-zones");
    let (mut c, owner) = song(&dir);
    let saved = c.collect_and_save(dir.join("set/song")).unwrap();
    let copy = dir.join("set").join("audio").join("zone.wav");
    assert!(copy.is_file());
    assert_eq!(zone_file(&c, owner), copy);
    let ModOwner::Track(track) = owner else {
        panic!("a track");
    };
    let live = c.plugins.live_state(Owner::Instrument(track)).unwrap();
    let live = decode_zones(&String::from_utf8_lossy(&live));
    assert_eq!(live.zones[0].file.as_deref(), copy.to_str());
    c.save_project(None).unwrap();
    let text = fs::read_to_string(saved).unwrap();
    assert!(!text.contains("sounds"), "{text}");

    // The project works without the old files, also in another place.
    fs::remove_dir_all(dir.join("sounds")).unwrap();
    fs::rename(dir.join("set"), dir.join("moved")).unwrap();
    let (mut other, _) = song(&dir);
    other.open_project(&dir.join("moved/song.sounder")).unwrap();
    let missing: Vec<_> = other.project().files();
    assert!(missing.iter().all(|file| file.is_file()), "{missing:?}");
}

#[test]
fn a_packed_project_opens_and_the_song_does_not_change() {
    let dir = TestDir::new("pack-song");
    let (mut c, owner) = song(&dir);
    c.save_project(Some(dir.join("song"))).unwrap();
    let text = c.project_file_text();
    let before = (c.history_depth(), zone_file(&c, owner));
    c.take_notices();
    c.start_pack(request(dir.join("gift"))).unwrap();
    assert!(c.pack_progress().is_some());
    assert!(c.start_pack(request(dir.join("two"))).is_err());
    c.wait_pack(false);
    let (kind, told) = last_notice(&mut c);
    assert_eq!(kind, NoticeKind::Info, "{told}");
    assert!(
        told.contains("2 audio file(s)") && !told.contains("needs"),
        "{told}"
    );
    assert_eq!(c.pack_progress(), None);
    assert_eq!((c.history_depth(), zone_file(&c, owner)), before);
    assert_eq!(c.project_file_text(), text);
    assert!(!c.is_dirty() && !dir.join("two.zip").exists());

    fs::remove_dir_all(dir.join("sounds")).unwrap();
    c.start_unpack(dir.join("gift.zip"), dir.to_path_buf())
        .unwrap();
    c.wait_pack(false);
    let project = c.take_unpacked().expect("a project");
    assert_eq!(project, dir.join("gift").join("gift.sounder"));
    assert_eq!(c.take_unpacked(), None);
    let id = c.file.id;
    c.open_project(&project).unwrap();
    assert_ne!(c.file.id, id, "the versions of two projects never mix");
    let audio = dir.join("gift").join("audio");
    assert_eq!(zone_file(&c, owner), audio.join("zone.wav"));
    assert_eq!(c.project().impulse_files(), [audio.join("hall.wav")]);
    assert!(c.missing_files().is_empty());
}

#[test]
fn an_error_and_a_stop_of_sounder_leave_no_file() {
    let dir = TestDir::new("pack-stop");
    let (mut c, _) = song(&dir);
    fs::remove_file(dir.join("sounds/hall.wav")).unwrap();
    c.start_pack(request(dir.join("gift"))).unwrap();
    c.wait_pack(false);
    let (kind, told) = last_notice(&mut c);
    assert_eq!(kind, NoticeKind::Error);
    assert!(told.contains("hall.wav"), "{told}");
    c.start_unpack(dir.join("no.zip"), dir.to_path_buf())
        .unwrap();
    c.wait_pack(false);
    assert_eq!(last_notice(&mut c).0, NoticeKind::Error);
    assert_eq!(c.take_unpacked(), None);
    let skip = PackRequest {
        skip_missing: true,
        ..request(dir.join("gift"))
    };
    c.start_pack(skip).unwrap();
    // The stop cancels the work, or the work was faster and the file is complete.
    c.shutdown();
    let left: Vec<_> = fs::read_dir(&dir).unwrap().flatten().collect();
    assert!(
        left.iter()
            .all(|f| !f.file_name().to_string_lossy().ends_with(".tmp"))
    );
}
