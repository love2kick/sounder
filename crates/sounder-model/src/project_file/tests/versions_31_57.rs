//! Files of the format versions 31 to 57.

use super::*;

/// Before version 32 the bands of an EQ had smaller frequency ranges. An EQ
/// keeps them if a modulator, a MIDI controller or a key moves a frequency.
#[test]
fn old_eq_ranges_stay_only_for_moved_frequencies_of_version_31_files() {
    let mut project = Project::new();
    let master = ChannelTarget::Master;
    let ids = [(); 5].map(|()| {
        project
            .add_device(master, DeviceKind::Eq, vec![90.0])
            .unwrap()
    });
    let lfo = project
        .add_device(master, DeviceKind::Lfo, Vec::new())
        .unwrap();
    let mut modulate = |id, index| {
        let target = AutomationTarget::Device(id, index);
        project.set_modulation(lfo, target, Some(0.3)).unwrap();
    };
    modulate(ids[0], 2);
    modulate(ids[1], 1);
    let (mut file, _) = ProjectFile::new(&project, transport(), None);
    file.midi_map = vec![MidiMapping {
        channel: 0,
        controller: 20,
        target: crate::LearnTarget::Device(ids[2], 8),
    }];
    file.key_map = vec![KeyMapping {
        key: "F5".to_owned(),
        target: crate::LearnTarget::Device(ids[4], 0),
    }];
    let text = file.to_text().unwrap();
    let flags = |text: &str| {
        let read = ProjectFile::from_text(text).unwrap();
        assert_eq!(read.version, FORMAT_VERSION);
        let project = read.into_project(None).project;
        let flags = ids.map(|id| project.device(id).unwrap().old_ranges);
        (project, flags)
    };
    assert!(!text.contains("old_ranges"), "{text}");
    assert_eq!(flags(&text).1, [false; 5]);

    let old = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 31");
    let (loaded, old_flags) = flags(&old);
    assert_eq!(old_flags, [true, false, true, false, true]);
    assert_eq!(loaded.device(ids[0]).unwrap().params, [90.0]);
    // The new file keeps the ranges.
    let (file, _) = ProjectFile::new(&loaded, transport(), None);
    assert_eq!(flags(&file.to_text().unwrap()).1, old_flags);
}

/// Version 33 adds the device kind Distortion: a file of version 32 with
/// an Overdrive opens with no change.
#[test]
fn a_distortion_round_trips_and_a_version_32_file_does_not_change() {
    let kinds = |kinds: &[DeviceKind]| {
        let mut project = Project::new();
        for kind in kinds {
            (project.add_device(ChannelTarget::Master, *kind, vec![3.0, 0.5])).unwrap();
        }
        let (file, _) = ProjectFile::new(&project, transport(), None);
        (project, file.to_text().unwrap())
    };
    let read = |text: &str| {
        let file = ProjectFile::from_text(text).unwrap();
        assert_eq!(file.version, FORMAT_VERSION);
        file.into_project(None).project
    };
    let (project, text) = kinds(&[DeviceKind::Overdrive, DeviceKind::Distortion]);
    assert_eq!(
        read(&text).devices(ChannelTarget::Master),
        project.devices(ChannelTarget::Master)
    );

    let (project, text) = kinds(&[DeviceKind::Overdrive, DeviceKind::Eq]);
    let old = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 32");
    assert_ne!(old, text);
    assert_eq!(
        read(&old).devices(ChannelTarget::Master),
        project.devices(ChannelTarget::Master)
    );
}

/// Version 34 adds 32 values to a distortion: one of version 33 keeps its
/// 51 values. The engine and the first edit give the others their defaults.
#[test]
fn a_distortion_of_version_33_keeps_its_values() {
    let old_values: Vec<f32> = (0..51).map(|n| n as f32).collect();
    let mut project = Project::new();
    for values in [old_values.clone(), vec![0.5; 83]] {
        (project.add_device(ChannelTarget::Master, DeviceKind::Distortion, values)).unwrap();
    }
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let text = file.to_text().unwrap();
    let old = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 33");
    assert_ne!(old, text);
    for text in [text, old] {
        let file = ProjectFile::from_text(&text).unwrap();
        assert_eq!(file.version, FORMAT_VERSION);
        let read = file.into_project(None).project;
        let devices = read.devices(ChannelTarget::Master).unwrap();
        assert_eq!(devices[0].params, old_values);
        assert_eq!(devices[1].params, [0.5; 83]);
    }
}

/// Version 35 adds the types of the reverb: one of version 34 keeps its 5
/// values. The automation of Size, the modulator of Damping and the
/// controller of Mix keep their place and their range.
#[test]
fn a_reverb_of_version_34_keeps_its_values_and_its_controls() {
    use crate::automation::AutomationLane;
    let master = ChannelTarget::Master;
    let old_values = vec![0.8, 0.3, 1.0, 0.02, 0.4];
    let mut new_values = old_values.clone();
    new_values.extend([
        2.0, 3.5, 0.2, 0.7, 0.25, 0.0, 1.0, 250.0, 6e3, 20.0, 2e4, 0.5,
    ]);
    let mut project = Project::new();
    let [old, _] = [&old_values, &new_values]
        .map(|values| (project.add_device(master, DeviceKind::Reverb, values.clone())).unwrap());
    let lfo = (project.add_device(master, DeviceKind::Lfo, Vec::new())).unwrap();
    let damping = AutomationTarget::Device(old, 1);
    project.set_modulation(lfo, damping, Some(0.3)).unwrap();
    let points = [(0.0, 0.2), (960.0, 0.9)];
    let points = points.map(|(tick, value)| AutomationPoint::new(tick, value));
    let mut lane = AutomationLane::new(AutomationTarget::Device(old, 0));
    lane.envelope = Envelope::new(points.to_vec());
    project.song_mut().master_automation.push(lane);
    let (mut file, _) = ProjectFile::new(&project, transport(), None);
    file.midi_map = vec![MidiMapping {
        channel: 0,
        controller: 20,
        target: crate::LearnTarget::Device(old, 4),
    }];
    let text = file.to_text().unwrap();
    let earlier = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 34");
    assert_ne!(earlier, text);
    for text in [text, earlier] {
        let read = ProjectFile::from_text(&text).unwrap();
        assert_eq!(read.version, FORMAT_VERSION);
        assert_eq!(read.midi_map, file.midi_map);
        let read = read.into_project(None).project;
        let devices = read.devices(master).unwrap();
        assert_eq!(devices, project.devices(master).unwrap());
        assert_eq!(devices[0].params, old_values);
        assert!(devices.iter().all(|device| !device.old_ranges));
        let lanes = &read.song().master_automation;
        assert_eq!(lanes, &project.song().master_automation);
    }
}

/// Version 36 adds the functions of the loop of the delay: one of version 35
/// keeps its 7 values. The automation of Feedback, the modulator of Time
/// and the controller of Mix keep their place and their range.
#[test]
fn a_delay_of_version_35_keeps_its_values_and_its_controls() {
    use crate::automation::AutomationLane;
    let master = ChannelTarget::Master;
    let old_values = vec![0.0, 0.2, 0.6, 1.0, 200.0, 4e3, 0.4];
    let mut new_values = old_values.clone();
    new_values.extend([1.0, 1.5, 0.7, 1.0, 0.4, 0.3, 0.8, 0.5, 1.0, 1.0, 0.6]);
    let mut project = Project::new();
    let [old, _] = [&old_values, &new_values]
        .map(|values| (project.add_device(master, DeviceKind::Delay, values.clone())).unwrap());
    let lfo = (project.add_device(master, DeviceKind::Lfo, Vec::new())).unwrap();
    let time = AutomationTarget::Device(old, 1);
    project.set_modulation(lfo, time, Some(0.3)).unwrap();
    let points = [(0.0, 0.2), (960.0, 0.9)];
    let points = points.map(|(tick, value)| AutomationPoint::new(tick, value));
    let mut lane = AutomationLane::new(AutomationTarget::Device(old, 2));
    lane.envelope = Envelope::new(points.to_vec());
    project.song_mut().master_automation.push(lane);
    let (mut file, _) = ProjectFile::new(&project, transport(), None);
    file.midi_map = vec![MidiMapping {
        channel: 0,
        controller: 20,
        target: crate::LearnTarget::Device(old, 6),
    }];
    let text = file.to_text().unwrap();
    let earlier = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 35");
    assert_ne!(earlier, text);
    for text in [text, earlier] {
        let read = ProjectFile::from_text(&text).unwrap();
        assert_eq!(read.version, FORMAT_VERSION);
        assert_eq!(read.midi_map, file.midi_map);
        let read = read.into_project(None).project;
        let devices = read.devices(master).unwrap();
        assert_eq!(devices, project.devices(master).unwrap());
        assert_eq!(devices[0].params, old_values);
        let lanes = &read.song().master_automation;
        assert_eq!(lanes, &project.song().master_automation);
    }
}

/// Version 39 adds the shape of the impulse and the tone to the convolution
/// reverb: one of version 38 keeps its 4 values and its file. The automation of
/// Wet, the modulator of Pre-delay and the controller of Dry keep their
/// place and their range.
#[test]
fn a_convolution_reverb_of_version_38_keeps_its_values_and_its_controls() {
    use crate::automation::AutomationLane;
    let master = ChannelTarget::Master;
    let old_values = vec![1.0, 40.0, 0.8, 0.5];
    let mut new_values = old_values.clone();
    new_values.extend([
        0.1, 0.6, 0.05, 0.3, 1.5, -6.0, 200.0, 3.0, 5e3, 80.0, 9e3, 0.7, 0.4,
    ]);
    let mut project = Project::new();
    let [old, _] = [&old_values, &new_values].map(|values| {
        (project.add_device(master, DeviceKind::Convolution, values.clone())).unwrap()
    });
    project.device_mut(old).unwrap().impulse = Some(PathBuf::from("/ir/hall.wav"));
    let lfo = (project.add_device(master, DeviceKind::Lfo, Vec::new())).unwrap();
    let pre_delay = AutomationTarget::Device(old, 1);
    project.set_modulation(lfo, pre_delay, Some(0.3)).unwrap();
    let points = [(0.0, 0.2), (960.0, 0.9)];
    let points = points.map(|(tick, value)| AutomationPoint::new(tick, value));
    let mut lane = AutomationLane::new(AutomationTarget::Device(old, 3));
    lane.envelope = Envelope::new(points.to_vec());
    project.song_mut().master_automation.push(lane);
    let (mut file, _) = ProjectFile::new(&project, transport(), None);
    file.midi_map = vec![MidiMapping {
        channel: 0,
        controller: 20,
        target: crate::LearnTarget::Device(old, 2),
    }];
    let text = file.to_text().unwrap();
    let earlier = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 38");
    assert_ne!(earlier, text);
    for text in [text, earlier] {
        let read = ProjectFile::from_text(&text).unwrap();
        assert_eq!(read.version, FORMAT_VERSION);
        assert_eq!(read.midi_map, file.midi_map);
        let read = read.into_project(None).project;
        let devices = read.devices(master).unwrap();
        assert_eq!(devices, project.devices(master).unwrap());
        assert_eq!(devices[0].params, old_values);
        let lanes = &read.song().master_automation;
        assert_eq!(lanes, &project.song().master_automation);
    }
}

/// Version 40 adds four values to the compressor and to the glue compressor: a
/// device of version 39 keeps its 8 values. The automation of the makeup,
/// the modulator of the threshold and the controller of Mix keep their place.
#[test]
fn the_compressors_of_version_39_keep_their_values_and_their_controls() {
    use crate::automation::AutomationLane;
    let master = ChannelTarget::Master;
    let old_values = [
        vec![-24.0, 3.0, 0.005, 0.2, 6.0, 6.0, 0.0, 0.8],
        vec![-18.0, 1.0, 3.0, 1.0, 4.0, 60.0, 1.0, 0.5],
    ];
    let new_values = [
        [1.0, 1.0, 150.0, 5e3].as_slice(),
        [12.0, 1.0, 80.0, 9e3].as_slice(),
    ];
    let mut project = Project::new();
    let kinds = [DeviceKind::Compressor, DeviceKind::Glue];
    let mut old = Vec::new();
    for (kind, values) in kinds.into_iter().zip(&old_values) {
        old.push(project.add_device(master, kind, values.clone()).unwrap());
    }
    for (n, kind) in kinds.into_iter().enumerate() {
        let values = [&old_values[n], new_values[n]].concat();
        project.add_device(master, kind, values).unwrap();
    }
    let lfo = (project.add_device(master, DeviceKind::Lfo, Vec::new())).unwrap();
    let mut midi_map = Vec::new();
    for id in old {
        let threshold = AutomationTarget::Device(id, 0);
        project.set_modulation(lfo, threshold, Some(0.3)).unwrap();
        let points = [(0.0, 0.0), (960.0, 6.0)];
        let points = points.map(|(tick, value)| AutomationPoint::new(tick, value));
        let mut lane = AutomationLane::new(AutomationTarget::Device(id, 4));
        lane.envelope = Envelope::new(points.to_vec());
        project.song_mut().master_automation.push(lane);
        midi_map.push(MidiMapping {
            channel: 0,
            controller: 20 + midi_map.len() as u8,
            target: crate::LearnTarget::Device(id, 7),
        });
    }
    let (mut file, _) = ProjectFile::new(&project, transport(), None);
    file.midi_map = midi_map;
    let text = file.to_text().unwrap();
    let earlier = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 39");
    assert_ne!(earlier, text);
    for text in [text, earlier] {
        let read = ProjectFile::from_text(&text).unwrap();
        assert_eq!(read.version, FORMAT_VERSION);
        assert_eq!(read.midi_map, file.midi_map);
        let read = read.into_project(None).project;
        let devices = read.devices(master).unwrap();
        assert_eq!(devices, project.devices(master).unwrap());
        assert_eq!([0, 1].map(|n| devices[n].params.clone()), old_values);
        let lanes = &read.song().master_automation;
        assert_eq!(lanes, &project.song().master_automation);
    }
}

/// Version 41 adds 15 values to the multiband compressor: a device of version
/// 40 keeps its 14 values. The automation of Attack, the modulator of a
/// threshold and the controller of Output keep their place.
#[test]
fn the_multiband_compressor_of_version_40_keeps_its_values_and_its_controls() {
    use crate::automation::AutomationLane;
    let master = ChannelTarget::Master;
    let old_values = vec![
        300.0, 2e3, -40.0, 6.0, 3.0, -30.0, 2.0, -2.0, -45.0, 12.0, 1.0, 0.002, 0.08, -3.0,
    ];
    let new_values = [
        0.5, 2.0, -45.0, 4.0, 1.0, 1.0, -40.0, 2.0, 0.2, 0.4, -50.0, 3.0, 9.0, -65.0, 0.7,
    ];
    let mut project = Project::new();
    let kind = DeviceKind::Multiband;
    let id = (project.add_device(master, kind, old_values.clone())).unwrap();
    let all = [&old_values[..], &new_values].concat();
    project.add_device(master, kind, all).unwrap();
    let lfo = (project.add_device(master, DeviceKind::Lfo, Vec::new())).unwrap();
    let threshold = AutomationTarget::Device(id, 2);
    project.set_modulation(lfo, threshold, Some(0.3)).unwrap();
    let mut lane = AutomationLane::new(AutomationTarget::Device(id, 11));
    let points = [(0.0, 0.01), (960.0, 0.05)];
    let points = points.map(|(tick, value)| AutomationPoint::new(tick, value));
    lane.envelope = Envelope::new(points.to_vec());
    project.song_mut().master_automation.push(lane);
    let (mut file, _) = ProjectFile::new(&project, transport(), None);
    file.midi_map = vec![MidiMapping {
        channel: 0,
        controller: 20,
        target: crate::LearnTarget::Device(id, 13),
    }];
    let text = file.to_text().unwrap();
    let earlier = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 40");
    assert_ne!(earlier, text);
    for text in [text, earlier] {
        let read = ProjectFile::from_text(&text).unwrap();
        assert_eq!(read.version, FORMAT_VERSION);
        assert_eq!(read.midi_map, file.midi_map);
        let read = read.into_project(None).project;
        let devices = read.devices(master).unwrap();
        assert_eq!(devices, project.devices(master).unwrap());
        assert_eq!(devices[0].params, old_values);
        let lanes = &read.song().master_automation;
        assert_eq!(lanes, &project.song().master_automation);
    }
}

/// Version 42 adds two values to the gate: a gate of version 41 keeps its 6
/// values. The automation of the range, the modulator of the threshold and
/// the controller of the release keep their place.
#[test]
fn the_gate_of_version_41_keeps_its_values_and_its_controls() {
    use crate::automation::AutomationLane;
    let master = ChannelTarget::Master;
    let old_values = vec![-30.0, 6.0, -40.0, 0.002, 0.03, 0.2];
    let mut project = Project::new();
    let id = (project.add_device(master, DeviceKind::Gate, old_values.clone())).unwrap();
    let all = [&old_values[..], &[150.0, 5e3]].concat();
    (project.add_device(master, DeviceKind::Gate, all)).unwrap();
    let lfo = (project.add_device(master, DeviceKind::Lfo, Vec::new())).unwrap();
    let threshold = AutomationTarget::Device(id, 0);
    project.set_modulation(lfo, threshold, Some(0.3)).unwrap();
    let mut lane = AutomationLane::new(AutomationTarget::Device(id, 2));
    let points = [(0.0, -80.0), (960.0, -10.0)];
    let points = points.map(|(tick, value)| AutomationPoint::new(tick, value));
    lane.envelope = Envelope::new(points.to_vec());
    project.song_mut().master_automation.push(lane);
    let (mut file, _) = ProjectFile::new(&project, transport(), None);
    file.midi_map = vec![MidiMapping {
        channel: 0,
        controller: 20,
        target: crate::LearnTarget::Device(id, 5),
    }];
    let text = file.to_text().unwrap();
    let earlier = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 41");
    assert_ne!(earlier, text);
    for (text, is_old) in [(text, false), (earlier, true)] {
        let read = ProjectFile::from_text(&text).unwrap();
        assert_eq!(read.version, FORMAT_VERSION);
        assert_eq!(read.midi_map, file.midi_map);
        let read = read.into_project(None).project;
        let mut devices = read.devices(master).unwrap().to_vec();
        // Version 56 marks the old gates.
        for gate in &mut devices[..2] {
            assert_eq!(std::mem::take(&mut gate.old_ranges), is_old);
        }
        assert_eq!(devices, project.devices(master).unwrap());
        assert_eq!(devices[0].params, old_values);
        let lanes = &read.song().master_automation;
        assert_eq!(lanes, &project.song().master_automation);
    }
}

/// Version 43 adds 11 values to the saturator and 3 to the redux: the devices of
/// version 42 keep their 4 values and their automation. A saturator whose curve
/// something moves keeps the range of its 4 curves.
#[test]
fn the_saturator_and_the_redux_of_version_42_keep_their_values_and_controls() {
    use crate::automation::AutomationLane;
    let master = ChannelTarget::Master;
    let mut project = Project::new();
    let mut add = |kind, params: &[f32]| project.add_device(master, kind, params.to_vec());
    let old_values = [12.0, 3.0, -6.0, 0.6];
    let saturators = [(); 4].map(|()| add(DeviceKind::Saturator, &old_values).unwrap());
    let redux = add(DeviceKind::Redux, &[6.0, 9_000.0, 0.2, 0.7]).unwrap();
    let lfo = add(DeviceKind::Lfo, &[]).unwrap();
    // The curve of the first one, the drive of the second one.
    for (id, index) in saturators.into_iter().zip([1, 0]) {
        let target = AutomationTarget::Device(id, index);
        project.set_modulation(lfo, target, Some(0.3)).unwrap();
    }
    for (id, index, value) in [(saturators[3], 1, 2.0), (redux, 0, 4.0)] {
        let mut lane = AutomationLane::new(AutomationTarget::Device(id, index));
        lane.envelope = Envelope::new(vec![AutomationPoint::new(0.0, value)]);
        project.song_mut().master_automation.push(lane);
    }
    let (mut file, _) = ProjectFile::new(&project, transport(), None);
    file.midi_map = vec![MidiMapping {
        channel: 0,
        controller: 20,
        target: crate::LearnTarget::Device(saturators[2], 1),
    }];
    let text = file.to_text().unwrap();
    let earlier = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 42");
    assert_ne!(earlier, text);
    for (text, flags) in [(text, [false; 4]), (earlier, [true, false, true, false])] {
        let read = ProjectFile::from_text(&text).unwrap();
        assert_eq!(read.version, FORMAT_VERSION);
        assert_eq!(read.midi_map, file.midi_map);
        let read = read.into_project(None).project;
        let device = |id| read.device(id).unwrap();
        assert_eq!(saturators.map(|id| device(id).old_ranges), flags);
        assert!(saturators.iter().all(|id| device(*id).params == old_values));
        assert_eq!(device(redux).params, [6.0, 9_000.0, 0.2, 0.7]);
        assert!(!device(redux).old_ranges);
        let lanes = &read.song().master_automation;
        assert_eq!(lanes, &project.song().master_automation);
        // The flag stays in the next file.
        let (again, _) = ProjectFile::new(&read, transport(), None);
        let again = ProjectFile::from_text(&again.to_text().unwrap()).unwrap();
        let again = again.into_project(None).project;
        assert_eq!(
            saturators.map(|id| again.device(id).unwrap().old_ranges),
            flags
        );
    }
}

/// Version 44 adds 2 values to the filter and to the auto filter: the devices of version 43
/// keep their values and their automation. A device whose type something moves keeps
/// the range of its 4 types.
#[test]
fn the_filters_of_version_43_keep_their_values_and_controls() {
    use crate::automation::AutomationLane;
    let master = ChannelTarget::Master;
    let mut project = Project::new();
    let mut add = |kind, params: &[f32]| project.add_device(master, kind, params.to_vec());
    let short = [3.0, 700.0, 0.4, 0.8];
    let long = [
        2.0, 700.0, 0.4, 2.0, 4.0, 3.0, 5.0, 90.0, -1.0, 0.02, 0.3, 0.8,
    ];
    let (filter, auto) = (DeviceKind::Filter, DeviceKind::AutoFilter);
    let filters = [(); 3].map(|()| add(filter, &short).unwrap());
    let autos = [(); 3].map(|()| add(auto, &long).unwrap());
    let lfo = add(DeviceKind::Lfo, &[]).unwrap();
    // The type of the first ones, the cutoff of the second ones.
    for [first, second, third] in [filters, autos] {
        for (id, index) in [(first, 0), (second, 1)] {
            let target = AutomationTarget::Device(id, index);
            project.set_modulation(lfo, target, Some(0.3)).unwrap();
        }
        let mut lane = AutomationLane::new(AutomationTarget::Device(third, 0));
        lane.envelope = Envelope::new(vec![AutomationPoint::new(0.0, 2.0)]);
        project.song_mut().master_automation.push(lane);
    }
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let text = file.to_text().unwrap();
    let earlier = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 43");
    assert_ne!(earlier, text);
    for (text, is_kept) in [(text, false), (earlier, true)] {
        let read = ProjectFile::from_text(&text).unwrap();
        assert_eq!(read.version, FORMAT_VERSION);
        let read = read.into_project(None).project;
        for (ids, params) in [(filters, &short[..]), (autos, &long[..])] {
            let devices = ids.map(|id| read.device(id).unwrap());
            assert_eq!(devices.map(|d| d.old_ranges), [is_kept, false, false]);
            assert!(devices.iter().all(|device| device.params == params));
        }
        let lanes = &read.song().master_automation;
        assert_eq!(lanes, &project.song().master_automation);
        // The flag stays in the next file.
        let (again, _) = ProjectFile::new(&read, transport(), None);
        let again = ProjectFile::from_text(&again.to_text().unwrap()).unwrap();
        let again = again.into_project(None).project;
        assert_eq!(again.device(autos[0]).unwrap().old_ranges, is_kept);
    }
}

/// Version 46 adds 4 values to the grain delay and 6 to the filter delay: the devices of
/// version 45 keep their values and their automation.
#[test]
fn the_delays_of_version_45_keep_their_values_and_controls() {
    let short = [2.0, 0.3, 0.1, 9.0, 7.0, 0.5, 0.4];
    let long: [f32; 19] = std::array::from_fn(|n| n as f32 / 20.0);
    assert_short_devices_stay(
        45,
        [
            (DeviceKind::GrainDelay, &short),
            (DeviceKind::FilterDelay, &long),
        ],
    );
}

/// Version 48 adds 6 values to beat repeat and 68 to the time shaper: the devices of
/// version 47 keep their values and their automation.
#[test]
fn the_time_effects_of_version_47_keep_their_values_and_controls() {
    let repeat = [1.0, 3.0, 2.0, 7.0, 0.5, 0.25, 1.0, -6.0, 2.0];
    let shaper: [f32; 40] = std::array::from_fn(|n| n as f32 / 40.0);
    assert_short_devices_stay(
        47,
        [
            (DeviceKind::BeatRepeat, &repeat),
            (DeviceKind::TimeShaper, &shaper),
        ],
    );
}

/// Version 50 adds 39 values to the vocoder: a vocoder of version 49 keeps its values and its
/// automation.
#[test]
fn the_vocoder_of_version_49_keeps_its_values_and_controls() {
    let values = [2.0, 3.0, 90.0, 9_000.0, 0.3, 0.01, 0.2, 6.0, 0.5];
    assert_short_devices_stay(49, [(DeviceKind::Vocoder, &values)]);
}

/// Check that a file of `version` keeps devices with less values than now, and the
/// automation of their last value.
fn assert_short_devices_stay<const N: usize>(version: u32, devices: [(DeviceKind, &[f32]); N]) {
    use crate::automation::AutomationLane;
    let mut project = Project::new();
    let ids = devices.map(|(kind, params)| {
        let id = project.add_device(ChannelTarget::Master, kind, params.to_vec());
        (id.unwrap(), params)
    });
    for (id, params) in ids {
        let target = AutomationTarget::Device(id, params.len() - 1);
        let mut lane = AutomationLane::new(target);
        lane.envelope = Envelope::new(vec![AutomationPoint::new(0.0, 0.5)]);
        project.song_mut().master_automation.push(lane);
    }
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let text = file.to_text().unwrap();
    let earlier = text.replace(
        &format!("version: {FORMAT_VERSION}"),
        &format!("version: {version}"),
    );
    assert_ne!(earlier, text);
    let read = ProjectFile::from_text(&earlier).unwrap();
    assert_eq!(read.version, FORMAT_VERSION);
    let read = read.into_project(None).project;
    for (id, params) in ids {
        let device = read.device(id).unwrap();
        assert_eq!((&device.params[..], device.old_ranges), (params, false));
    }
    let lanes = &read.song().master_automation;
    assert_eq!(lanes, &project.song().master_automation);
}

/// LS-15: the notes and the last edits are in the file. A version 37 file has none, and
/// a file without them has the same text as before.
#[test]
fn notes_round_trip_and_version_37_files_have_none() {
    let mut project = Project::new();
    let track = project.add_track("Bass");
    let (mut file, _) = ProjectFile::new(&project, transport(), None);
    let plain = file.to_text().unwrap();
    assert!(!plain.contains("notes:") && !plain.contains("last_edits"));
    let old = plain.replace(&format!("version: {FORMAT_VERSION}"), "version: 37");
    assert_ne!(old, plain);
    let read = ProjectFile::from_text(&old).unwrap();
    assert_eq!(read.version, FORMAT_VERSION);
    let loaded = read.into_project(None);
    assert!(loaded.notes.is_empty() && loaded.last_edits.is_none());

    let note = ProjectNote {
        id: 1,
        text: "хэт \"inf\" слишком громко, NaN \\".into(),
        done: false,
        position: Some(122_880.0),
        track: Some(track),
        time: 1_766_617_800,
        by_agent: true,
    };
    let done = ProjectNote {
        id: 2,
        done: true,
        position: None,
        track: None,
        by_agent: false,
        ..note.clone()
    };
    file.notes = vec![note, done];
    file.last_edits = Some(LastEdits {
        time: 1_766_617_800,
        names: vec!["Quantize clip Amen".into(), "Move clip".into()],
    });
    let read = ProjectFile::from_text(&file.to_text().unwrap()).unwrap();
    assert_eq!(read, file);
    let loaded = read.into_project(None);
    assert_eq!(loaded.notes, file.notes);
    assert_eq!(loaded.last_edits, file.last_edits);
}

/// RP-9: the marks of the modulators are in the file. A version 36 file gets
/// them in the order of the chain, also in racks, returns and the master.
#[test]
fn modulator_marks_round_trip_and_version_36_files_get_them_in_order() {
    let mut project = Project::new();
    let track = ChannelTarget::Track(project.add_track("t"));
    let ret = ChannelTarget::Return(project.add_return("r"));
    let mut ids = Vec::new();
    for kind in [DeviceKind::Lfo, DeviceKind::Lfo, DeviceKind::StepModulator] {
        ids.push(project.add_device(track, kind, vec![0.0; 4]).unwrap());
    }
    project
        .group_device(ids[0], DeviceKind::AudioRack, Vec::new())
        .unwrap();
    for channel in [ret, ChannelTarget::Master] {
        ids.push(
            project
                .add_device(channel, DeviceKind::Lfo, Vec::new())
                .unwrap(),
        );
    }
    let names = |project: &Project, ids: &[crate::DeviceId]| -> Vec<String> {
        let name = |id: &crate::DeviceId| project.device(*id).unwrap().name().into_owned();
        ids.iter().map(name).collect()
    };
    let load = |text: &str| {
        let read = ProjectFile::from_text(text).unwrap();
        assert_eq!(read.version, FORMAT_VERSION);
        read.into_project(None).project
    };
    project.remove_device(ids[2]);
    ids.remove(2);
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let read = load(&file.to_text().unwrap());
    assert_eq!(names(&read, &ids), ["LFO 1", "LFO 2", "LFO 1", "LFO 1"]);
    for id in &ids {
        assert_eq!(read.device(*id), project.device(*id));
    }

    // The old file has no marks. The chain comes before the racks, as the old names did.
    let mut old = file;
    visit_file_devices(&mut old, &mut |device| device.modulator = None);
    let text = old
        .to_text()
        .unwrap()
        .replace(&format!("version: {FORMAT_VERSION}"), "version: 36");
    assert!(!text.contains("modulator:"), "{text}");
    let read = load(&text);
    assert_eq!(names(&read, &ids), ["LFO 2", "LFO 1", "LFO 1", "LFO 1"]);
    let colors = [ids[0], ids[1]].map(|id| read.device(id).unwrap().modulator.unwrap().color);
    assert_eq!(colors, [1, 0]);

    // Two equal marks in a damaged file: the older device keeps its mark.
    let mut twins = ProjectFile::new(&project, transport(), None).0;
    let mark = project.device(ids[0]).unwrap().modulator;
    visit_file_devices(&mut twins, &mut |device| {
        device.modulator = device.modulator.and(mark);
    });
    let read = load(&twins.to_text().unwrap());
    assert_eq!(names(&read, &ids[..2]), ["LFO 1", "LFO 2"]);
}
