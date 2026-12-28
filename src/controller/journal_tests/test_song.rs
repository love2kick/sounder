//! The song of the journal: one track of each kind, with clips, slots, devices and a rack.

use std::path::{Path, PathBuf};
use std::time::Duration;

use sounder_model::{
    ChannelTarget, ClipId, DeviceId, DeviceKind, InstrumentKind, Note, RackOwner, ReturnId, TrackId,
};
use sounder_plugin::catalog::{self, Scanner};
use sounder_test_dir::TestDir;

use crate::controller::{
    ClipRef, Controller, DeviceChoice, InstrumentChoice, NewTrack, offline_controller,
    register_builtin_synths,
};

/// The length of a bar and of a beat in ticks.
pub(super) const BAR: f64 = 3_840.0;
pub(super) const BEAT: f64 = 960.0;

/// The IDs of the test song.
pub(super) struct Parts {
    /// A track with the first synth, two MIDI clips of a bar and a clip in slot 1.
    pub(super) synth: TrackId,
    pub(super) midi: [ClipId; 2],
    /// A track with a drum machine.
    pub(super) drums: TrackId,
    /// An audio track with two clips that follow each other and a clip in slot 1.
    pub(super) audio: TrackId,
    pub(super) clips: [ClipId; 2],
    /// A track with Synth v2.
    pub(super) synth2: TrackId,
    /// Tracks with Supernova and Workstation.
    pub(super) nova: TrackId,
    pub(super) zones: TrackId,
    /// A track with a sampler.
    pub(super) sampler: TrackId,
    /// A track with an instrument rack of two chains.
    pub(super) rack: TrackId,
    /// A track with a Sounder Patch.
    pub(super) patch: TrackId,
    pub(super) fx: ReturnId,
    /// The devices of the audio track.
    pub(super) eq: DeviceId,
    pub(super) distortion: DeviceId,
    pub(super) lfo: DeviceId,
    pub(super) convolution: DeviceId,
    /// An EQ in an effect rack at the end of the audio track.
    pub(super) racked: DeviceId,
    pub(super) effect_rack: DeviceId,
    /// Short audio files.
    pub(super) loops: [PathBuf; 2],
    pub(super) folder: PathBuf,
}

/// The song, its folder and its parts.
pub(super) struct TestSong {
    pub(super) c: Controller,
    pub(super) folder: TestDir,
    pub(super) parts: Parts,
}

/// Write a WAV file: `seconds` with a click at each half of a second, and a saw below it.
fn write_loop(path: &Path, seconds: i32) {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec).unwrap();
    for frame in 0..48_000 * seconds {
        let click = if frame % 24_000 < 500 { 8 } else { 1 };
        let sample = (frame * 200 % 3_000 - 1_500) * click;
        writer.write_sample(sample as i16).unwrap();
    }
    writer.finalize().unwrap();
}

/// Give a note of half a beat.
pub(super) fn note(start: f64, pitch: u8) -> Note {
    Note::new(start, BEAT / 2.0, pitch, 100)
}

impl TestSong {
    pub(super) fn new() -> Self {
        let folder = TestDir::new("edit-journal");
        std::fs::create_dir_all(&folder).unwrap();
        register_builtin_synths();
        let mut c = offline_controller();
        c.set_plugin_catalog(catalog::scan(&[], &Scanner::InProcess, None, false));
        c.save_project(Some(folder.join("journal"))).unwrap();
        let loops = [("loop_1.wav", 2), ("loop_2.wav", 1)].map(|(name, seconds)| {
            let path = folder.join(name);
            write_loop(&path, seconds);
            path
        });

        let midi =
            |c: &mut Controller, choice| c.add_track(NewTrack::Midi(Some(choice)), None).unwrap();
        let builtin = InstrumentChoice::Builtin;
        let plugin = |id: &str| InstrumentChoice::Plugin(id.to_owned());
        let synth = midi(&mut c, builtin(InstrumentKind::Synth));
        let drums = midi(&mut c, builtin(InstrumentKind::Drums));
        let audio = c.add_track(NewTrack::Audio, None).unwrap();
        let synth2 = midi(&mut c, builtin(InstrumentKind::Synth2));
        let nova = midi(&mut c, plugin(sounder_supernova::ID));
        let zones = midi(&mut c, plugin(sounder_workstation::ID));
        let sampler = midi(&mut c, builtin(InstrumentKind::Sampler));
        let rack = midi(&mut c, builtin(InstrumentKind::Rack));
        let patch = midi(&mut c, builtin(InstrumentKind::Patch));
        let fx = c.add_return("Echo");
        c.add_scenes_until(4);

        let midi_clips = [0.0, BAR].map(|start| {
            let clip = c.insert_timeline_midi_clip(synth, start, BAR).unwrap();
            let notes = vec![note(0.0, 60), note(BEAT, 64), note(BEAT * 2.25, 67)];
            c.set_notes(ClipRef::Timeline(clip), notes, "Notes")
                .unwrap();
            clip
        });
        for track in [synth, drums] {
            c.insert_midi_clip(track, 0, Some(1)).unwrap();
            let notes = vec![note(0.0, 36), note(BEAT * 2.0, 38)];
            c.set_notes(ClipRef::Slot(track, 0), notes, "Notes")
                .unwrap();
        }
        c.add_clip_from_file(audio, loops[0].clone(), 0.0).unwrap();
        assert!(c.wait_for_imports(Duration::from_secs(60)));
        c.add_clip_from_file(audio, loops[1].clone(), BAR).unwrap();
        c.load_into_slot(loops[1].clone(), audio, 0, true).unwrap();
        assert!(c.wait_for_imports(Duration::from_secs(60)));
        c.load_sample(sampler, 0, loops[1].clone()).unwrap();
        assert!(c.wait_for_imports(Duration::from_secs(60)));

        let mut device = |kind| {
            let choice = DeviceChoice::Builtin(kind);
            c.insert_device(ChannelTarget::Track(audio), None, &choice)
                .unwrap()
        };
        let eq = device(DeviceKind::Eq);
        let distortion = device(DeviceKind::Distortion);
        let lfo = device(DeviceKind::Lfo);
        let convolution = device(DeviceKind::Convolution);
        let racked = device(DeviceKind::Eq);
        let effect_rack = c.group_into_rack(racked).unwrap();
        c.add_rack_chain(RackOwner::Instrument(rack)).unwrap();
        for (chain, kind) in [InstrumentKind::Synth, InstrumentKind::Patch]
            .into_iter()
            .enumerate()
        {
            c.set_chain_instrument(rack, chain, Some(kind)).unwrap();
        }

        let clips = c.project().track(audio).unwrap().clips.iter();
        let clips: Vec<ClipId> = clips.map(|clip| clip.id).collect();
        let parts = Parts {
            synth,
            midi: midi_clips,
            drums,
            audio,
            clips: clips.try_into().unwrap(),
            synth2,
            nova,
            zones,
            sampler,
            rack,
            patch,
            fx,
            eq,
            distortion,
            lfo,
            convolution,
            racked,
            effect_rack,
            loops,
            folder: folder.to_path_buf(),
        };
        c.end_edit();
        c.take_notices();
        Self { c, folder, parts }
    }
}
