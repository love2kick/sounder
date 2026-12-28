//! The order of the steps of `migrate`.

use super::*;

/// A drum machine of version 5 whose pad 1 plays to a return track gets three kinds of changes
/// that need each other. The return track goes into a pad chain (version 6) before the marks for
/// the old ranges (32, 56), and the mutes (26) go in before the new pad values (31).
#[test]
fn the_steps_of_a_version_5_file_run_in_their_order() {
    let mut params = vec![0.0; DRUM_PARAMS_25];
    params[PAD_OUTPUT] = 1.0;
    let channel = "channel: (volume: 1.0, pan: 0.0, mute: false, solo: false)";
    let text = format!(
        r#"(format: "{FORMAT_NAME}", version: 5,
            transport: (tempo: 120.0, numerator: 4, denominator: 4, loop_start: 0.0, loop_end: 3840.0,
                loop_enabled: false, metronome: false, launch_quantization: Bar),
            master: (volume: 1.0, pan: 0.0, mute: false, solo: false),
            returns: [(id: 1, name: "FX", {channel}, devices: [
                (id: 4, kind: Eq, params: [], bypass: false),
                (id: 6, kind: Gate, params: [], bypass: false),
            ])],
            tracks: [(id: 2, name: "drums", midi: true, {channel},
                instrument: Some((kind: Drums, params: {params:?})))],
            midi_map: [(channel: 0, controller: 20, target: Device(4, 0))])"#
    );
    let file = ProjectFile::from_text(&text).unwrap();
    let marks = |devices: &[DeviceModel]| -> Vec<_> {
        let mark = |d: &DeviceModel| (d.id.0, d.kind, d.old_ranges);
        devices.iter().map(mark).collect()
    };
    // The controller moves the EQ of the return track, not its copy.
    assert_eq!(
        marks(&file.returns[0].devices),
        [(4, DeviceKind::Eq, true), (6, DeviceKind::Gate, true)]
    );
    let instrument = file.tracks[0].instrument.as_ref().unwrap();
    assert_eq!(
        marks(&instrument.pad_chains[0]),
        [(7, DeviceKind::Eq, false), (8, DeviceKind::Gate, true)]
    );
    // The mutes and the solos, then the end and the pitch envelope of each pad.
    params.extend([0.0; 32]);
    params.extend([1.0, 0.0, 0.1].repeat(16));
    assert_eq!(instrument.params, params);
}
