use super::*;
use crate::controller::offline_controller as controller;

/// LS-2 and LS-3: the gain follows the switch, and only a sound that starts is heard.
#[test]
fn a_preview_has_its_gain_and_is_heard_when_it_starts() {
    let mut c = controller();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("demo/audio/drums/kick.wav");
    let item = BrowserItem::Sample(path.clone());
    let wave = vec![vec![0.01; 48_000]];
    let buffer = Arc::new(AudioBuffer::new(48_000, wave));
    let level = PreviewLevel {
        loudness: Some(-22.0),
        peak: 0.01,
    };
    let sound = || Some((Arc::clone(&buffer), level));
    // Nobody asked for the file.
    c.play_preview(&path, sound());
    assert!(c.heard_item().is_none() && c.sent.is_empty());
    for (equal, gain, count) in [(true, level.gain(), 1), (false, 0.7, 2)] {
        c.set_preview_loudness(equal);
        c.preview(&item).unwrap();
        assert_eq!(c.heard_item().map_or(0, |(n, _)| n), count - 1, "it loads");
        c.play_preview(&path, sound());
        // A second result for the same request does not start the sound again.
        c.play_preview(&path, sound());
        assert_eq!(c.heard_item(), Some((count, &item)));
        assert_eq!(c.sent.len() as u64, count);
        let sent = c.sent.last().unwrap();
        assert!(sent.ends_with(&format!(", {gain:?})))")), "{sent}");
    }
    assert!((level.gain() - 1.995).abs() < 0.01);
    // A file that streams from disk is not heard.
    c.preview(&item).unwrap();
    c.play_preview(&path, None);
    assert_eq!(c.heard_item(), Some((2, &item)));
    assert_eq!(c.preview_file(), None);
}

/// D71 review: a preset of another instrument makes a new track with it and
/// keeps the instrument of the selected track.
#[test]
fn a_preset_of_another_instrument_gets_a_new_track() {
    let mut c = controller();
    let synth = c
        .add_track(
            NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth))),
            None,
        )
        .unwrap();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("presets/builtin.drums/Tight.sounderpreset");
    let kick = BrowserItem::Preset {
        device: "builtin.drums".into(),
        path,
    };
    c.use_item(&kick, Place::Track(synth)).unwrap();
    let kind = |c: &Controller, track| {
        c.project()
            .track(track)
            .unwrap()
            .instrument
            .as_ref()
            .unwrap()
            .kind
    };
    assert_eq!(kind(&c, synth), InstrumentKind::Synth);
    assert_eq!(c.project().tracks().len(), 2);
    assert_eq!(kind(&c, c.project().tracks()[1].id), InstrumentKind::Drums);
}

#[test]
fn instrument_goes_into_midi_track_or_new_track() {
    let mut c = controller();
    let audio = c.add_track(NewTrack::Audio, None).unwrap();
    let synth = InstrumentChoice::Builtin(InstrumentKind::Synth);
    let sampler = BrowserItem::Instrument(InstrumentChoice::Builtin(InstrumentKind::Sampler));
    // An audio track gets a new MIDI track after it.
    c.use_item(&BrowserItem::Instrument(synth), Place::Track(audio))
        .unwrap();
    let tracks = c.project().tracks();
    assert_eq!(tracks.len(), 2);
    let midi = tracks[1].id;
    assert!(tracks[1].is_midi());
    // The instrument itself takes the new one.
    c.use_item(&sampler, Place::Replace(Owner::Instrument(midi)))
        .unwrap();
    let kind = c
        .project()
        .track(midi)
        .unwrap()
        .instrument
        .as_ref()
        .unwrap()
        .kind;
    assert_eq!(kind, InstrumentKind::Sampler);
    assert_eq!(c.project().tracks().len(), 2);
    assert!(c.use_item(&sampler, Place::NewTrack).is_ok());
    assert_eq!(c.project().tracks().len(), 3);
    // A header, a row or a slot keeps the instrument and adds a track.
    let drums = BrowserItem::Instrument(InstrumentChoice::Builtin(InstrumentKind::Drums));
    for place in [
        Place::Track(midi),
        Place::Timeline(midi, 0.0),
        Place::Slot(midi, 0),
    ] {
        c.use_item(&drums, place).unwrap();
        let tracks = c.project().tracks();
        let kind = |track: usize| tracks[track].instrument.as_ref().unwrap().kind;
        assert_eq!(kind(1), InstrumentKind::Sampler);
        assert_eq!(kind(2), InstrumentKind::Drums);
    }
    // A MIDI track without an instrument gets it.
    let empty = c.add_track(NewTrack::Midi(None), None).unwrap();
    let count = c.project().tracks().len();
    c.use_item(&drums, Place::Track(empty)).unwrap();
    assert_eq!(c.project().tracks().len(), count);
    // A kit replaces another instrument only on the instrument.
    let kit = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let kit = BrowserItem::Kit(kit.join("demo/kits/electro.sounderkit"));
    let instrument = Place::Replace(Owner::Instrument(midi));
    c.use_item(&kit, instrument).unwrap();
    assert_eq!(c.project().tracks().len(), count);
    let track = c.project().track(midi).unwrap();
    assert_eq!(
        track.instrument.as_ref().unwrap().kind,
        InstrumentKind::Drums
    );
}

#[test]
fn effects_go_into_chains_and_replace_devices() {
    let mut c = controller();
    let audio = c.add_track(NewTrack::Audio, None).unwrap();
    let target = ChannelTarget::Track(audio);
    let eq = BrowserItem::Effect(DeviceChoice::Builtin(DeviceKind::Eq));
    let reverb = BrowserItem::Effect(DeviceChoice::Builtin(DeviceKind::Reverb));
    c.use_item(&eq, Place::Track(audio)).unwrap();
    c.use_item(&reverb, Place::Chain(target, Some(0))).unwrap();
    let kinds = |c: &Controller| -> Vec<DeviceKind> {
        c.project()
            .devices(target)
            .unwrap()
            .iter()
            .map(|d| d.kind)
            .collect()
    };
    assert_eq!(kinds(&c), [DeviceKind::Reverb, DeviceKind::Eq]);
    let eq_id = c.project().devices(target).unwrap()[1].id;
    let utility = BrowserItem::Effect(DeviceChoice::Builtin(DeviceKind::Utility));
    c.use_item(&utility, Place::Replace(Owner::Device(eq_id)))
        .unwrap();
    assert_eq!(kinds(&c), [DeviceKind::Reverb, DeviceKind::Utility]);
    // A MIDI effect on the empty area makes a MIDI track for it.
    let arp = BrowserItem::Effect(DeviceChoice::Builtin(DeviceKind::Arpeggiator));
    c.use_item(&arp, Place::NewTrack).unwrap();
    assert!(c.project().tracks()[1].is_midi());
    // A MIDI effect does not go on an audio track.
    assert!(c.use_item(&arp, Place::Track(audio)).is_err());
}

#[test]
fn effects_go_into_rack_chains_and_pad_chains() {
    let mut c = controller();
    let audio = c.add_track(NewTrack::Audio, None).unwrap();
    let rack = c
        .insert_device(
            ChannelTarget::Track(audio),
            None,
            &DeviceChoice::Builtin(DeviceKind::AudioRack),
        )
        .unwrap();
    c.add_rack_chain(sounder_model::RackOwner::Device(rack))
        .unwrap();
    let eq = BrowserItem::Effect(DeviceChoice::Builtin(DeviceKind::Eq));
    c.use_item(&eq, Place::RackChain(ChainRef::Rack(rack, 0), None))
        .unwrap();
    let chain = c.project().chain(ChainRef::Rack(rack, 0)).unwrap();
    assert_eq!(chain[0].kind, DeviceKind::Eq);
    // An effect on a pad goes into the chain of the pad.
    let drums = c
        .add_track(
            NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Drums))),
            None,
        )
        .unwrap();
    c.use_item(&eq, Place::Pad(drums, 3)).unwrap();
    let pad = c.project().chain(ChainRef::Pad(drums, 3)).unwrap();
    assert_eq!(pad[0].kind, DeviceKind::Eq);
    // A sample has no place in an effect rack chain.
    let sample = BrowserItem::Sample("kick.wav".into());
    assert!(
        c.use_item(&sample, Place::RackChain(ChainRef::Rack(rack, 0), None))
            .is_err()
    );
}

#[test]
fn preset_loads_into_hot_swap_target_or_new_device() {
    let mut c = controller();
    let root = sounder_test_dir::TestDir::new("browser-preset");
    let preset = sounder_model::PluginPreset {
        plugin_id: presets::builtin_id("reverb"),
        name: "Big".into(),
        state: Some(b"Size = 0.95\nMix = 0.5\n".to_vec()),
        rack: None,
        tags: Vec::new(),
    };
    let path = presets::save(&root, &preset).unwrap();
    let item = BrowserItem::Preset {
        device: presets::builtin_id("reverb"),
        path,
    };
    let audio = c.add_track(NewTrack::Audio, None).unwrap();
    let target = ChannelTarget::Track(audio);
    c.use_item(&item, Place::Track(audio)).unwrap();
    let device = &c.project().devices(target).unwrap()[0];
    assert_eq!(device.kind, DeviceKind::Reverb);
    assert_eq!(&device.params[..2], &[0.95, 0.5]);
    let id = device.id;
    assert_eq!(c.preset_name(Owner::Device(id)), Some("Big"));
    // The hot-swap of a reverb loads into it: no new device.
    c.set_device_param(id, 0, 0.1).unwrap();
    c.use_item(&item, Place::Replace(Owner::Device(id)))
        .unwrap();
    let devices = c.project().devices(target).unwrap();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].params[0], 0.95);
}

#[test]
fn samples_need_a_place_that_takes_audio() {
    let mut c = controller();
    let synth = c
        .add_track(
            NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth))),
            None,
        )
        .unwrap();
    let sample = BrowserItem::Sample(PathBuf::from("/no/such.wav"));
    assert!(c.use_item(&sample, Place::Track(synth)).is_err());
    let eq = c
        .insert_device(
            ChannelTarget::Track(synth),
            None,
            &DeviceChoice::Builtin(DeviceKind::Eq),
        )
        .unwrap();
    assert!(
        c.use_item(&sample, Place::Replace(Owner::Device(eq)))
            .is_err()
    );
    assert!(
        c.preview(&BrowserItem::Effect(DeviceChoice::Builtin(DeviceKind::Eq)))
            .is_err()
    );
}
