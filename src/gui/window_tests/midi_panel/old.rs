//! Window tests of the MIDI effects of old project files: their lists of values are short.

use super::*;

/// The values of an old MIDI effect: other ones than the defaults.
const OLD: [&[f32]; 6] = [
    &[2.0, 3.0, 2.0, 0.6, 1.0, 0.3],
    &[3.0, 7.0, 0.0],
    &[2.0, 1.0],
    &[4.0, 0.8],
    &[20.0, 100.0, 0.1],
    &[0.4, 5.0, 1.0],
];

/// Save the song, cut the values of its MIDI effect to `values` and open it again.
fn open_old(harness: &mut Window, id: DeviceId, values: &[f32]) {
    let controller = controller_mut(harness);
    let folder = sounder_test_dir::TestDir::new("old_midi_effect");
    let file = folder.join("Song.sounder");
    controller.save_project(Some(file.clone())).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    let kind = controller.project().device(id).unwrap().kind;
    let device = text.find(&format!("kind: {kind:?},")).unwrap();
    let list = "params: [";
    let start = device + text[device..].find(list).unwrap() + list.len();
    let end = start + text[start..].find(']').unwrap();
    let old: Vec<String> = values.iter().map(|value| format!("{value:?}")).collect();
    let version = sounder_model::project_file::FORMAT_VERSION;
    let old = format!("{}{}{}", &text[..start], old.join(", "), &text[end..]);
    let old = old.replacen(&format!("version: {version}"), "version: 49", 1);
    std::fs::write(&file, old).unwrap();
    controller.open_project(&file).unwrap();
    assert_eq!(controller.project().device(id).unwrap().params, values);
    frames(harness, 4);
}

/// An old file opens with the old values. The new ones have their defaults, and the first edit of
/// one of them keeps the others.
#[test]
fn an_old_song_has_the_defaults_of_the_new_values() {
    for (case, old) in CASES.iter().zip(OLD) {
        let track = NewTrack::Midi(None);
        let (mut harness, id) =
            device_window(case.kind, case.picture, super::super::SIZE, track, |_| {});
        open_old(&mut harness, id, old);
        let last = case.infos.len() - 1;
        let info = &case.infos[last];
        let new = if info.default == info.max {
            info.min
        } else {
            info.max
        };
        edit(&mut harness, id, &[(last, new)]);
        frames(&mut harness, 2);
        let mut wanted = defaults(case.infos);
        wanted[..old.len()].copy_from_slice(old);
        wanted[last] = new;
        assert_eq!(values(&harness, id), wanted, "{:?}", case.kind);
        undo(&mut harness);
        assert_eq!(values(&harness, id), old, "{:?}", case.kind);
        control(&harness, case.picture);
    }
}
