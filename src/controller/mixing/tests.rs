use super::*;

#[test]
fn live_tracks_are_the_tracks_that_a_change_can_reach() {
    let mut project = Project::new();
    let kick = project.add_track("Kick");
    let bass = project.add_track("Bass");
    let lead = project.add_track("Lead");
    let pad = project.add_track("Pad");
    let group = project.add_group("Keys", 4, &[pad]);
    let comp = project
        .add_device(
            ChannelTarget::Track(bass),
            DeviceKind::Compressor,
            Vec::new(),
        )
        .unwrap();
    project
        .set_sidechain(
            comp,
            Some(Sidechain {
                track: kick,
                tap: sounder_model::Tap::PostMixer,
            }),
        )
        .unwrap();
    let mut kick_live = live_tracks(&project, kick);
    kick_live.sort();
    // The bass ducks on the kick: a kick change reaches the bass.
    assert_eq!(kick_live, vec![kick, bass]);
    // A bass change plays the kick that it ducks on, with the drum group
    // of the kick and the other drums of that group.
    let snare = project.add_track("Snare");
    let drums = project.add_group("Drums", 0, &[kick, snare]);
    let mut bass_live = live_tracks(&project, bass);
    bass_live.sort();
    assert_eq!(bass_live, vec![kick, bass, snare, drums]);
    assert_eq!(live_tracks(&project, lead), vec![lead]);
    // A change inside a group plays with the group and its members.
    let mut pad_live = live_tracks(&project, pad);
    pad_live.sort();
    assert_eq!(pad_live, vec![pad, group]);
    let rest = rest_project(&project, &kick_live);
    assert!(rest.track(lead).is_some() && rest.track(kick).is_none());
    let live = live_project(&project, &[lead], None);
    assert_eq!(live.tracks().len(), 1);
    // A stem keeps only the tracks that feed it.
    let stem = stem_project(&project, Stem::Track(bass));
    assert!(stem.track(kick).is_some() && stem.track(lead).is_none());
}

#[test]
fn render_project_keeps_only_the_track_signal() {
    let mut project = Project::new();
    let a = project.add_track("A");
    let b = project.add_track("B");
    let c = project.add_track("C");
    let group = project.add_group("G", 0, &[b, c]);
    let comp = project
        .add_device(ChannelTarget::Track(a), DeviceKind::Compressor, Vec::new())
        .unwrap();
    project
        .set_sidechain(
            comp,
            Some(Sidechain {
                track: group,
                tap: sounder_model::Tap::PostMixer,
            }),
        )
        .unwrap();
    project.add_return("FX");
    let render = render_project(&project, a, RenderMode::Bounce);
    let track = render.track(a).unwrap();
    assert_eq!(track.routing.output, None);
    assert!(!track.channel.solo && !track.channel.mute);
    // The side-chain group and its members play into a muted group
    // track: no solo, so their taps after the mixer keep their signal.
    let sink = render
        .track(group)
        .unwrap()
        .routing
        .output
        .expect("the sink");
    assert_eq!(render.track(b).unwrap().routing.output, Some(group));
    assert!(render.track(sink).unwrap().channel.mute);
    assert!(render.tracks().iter().all(|t| !t.channel.solo));
    assert!(render.returns()[0].channel.mute);
}

/// D91: a render plays only the tracks that feed the track (members,
/// side-chain sources, audio and MIDI inputs), not the whole song.
#[test]
fn render_project_keeps_only_the_tracks_that_feed_the_track() {
    let mut project = Project::new();
    let a = project.add_track("A");
    let kick = project.add_track("Kick");
    let other = project.add_track("Other");
    let source = project.add_track("Source");
    let comp = project
        .add_device(ChannelTarget::Track(a), DeviceKind::Compressor, Vec::new())
        .unwrap();
    project
        .set_sidechain(
            comp,
            Some(Sidechain {
                track: kick,
                tap: sounder_model::Tap::PostMixer,
            }),
        )
        .unwrap();
    project.track_mut(a).unwrap().midi_input.track = Some(source);
    let render = render_project(&project, a, RenderMode::Freeze);
    assert!(render.track(a).is_some());
    assert!(render.track(kick).is_some(), "the side-chain source plays");
    assert!(render.track(source).is_some(), "the MIDI source plays");
    assert!(render.track(other).is_none(), "an unrelated track does not");
}

/// D91: "Freeze all MIDI tracks" renders more than one track at a time
/// and tells its progress.
#[test]
fn freeze_all_renders_tracks_at_the_same_time_and_tells_the_progress() {
    let (mut c, a, b) = midi_setup();
    c.freeze_all_midi().unwrap();
    assert_eq!(c.renders_running(), 2, "both tracks render at once");
    let progress = c.render_progress().expect("a batch runs");
    assert_eq!((progress.done, progress.total), (0, 2));
    assert!(c.is_track_rendering(a) && c.is_track_rendering(b));
    wait_render(&mut c);
    assert!(c.render_progress().is_none());
    assert!(c.is_frozen(a) && c.is_frozen(b));
}

#[test]
fn routing_error_changes_nothing_and_group_undo_works() {
    let mut controller = crate::controller::offline_controller();
    let a = controller
        .add_track(crate::controller::NewTrack::Audio, None)
        .unwrap();
    let group = controller.group_tracks(&[a]).unwrap();
    let label = controller.history.undo_label().map(str::to_owned);
    assert!(controller.set_track_output(group, Some(a)).is_err());
    assert_eq!(controller.history.undo_label().map(str::to_owned), label);
    assert_eq!(
        controller.project().track(a).unwrap().routing.output,
        Some(group)
    );
    controller.undo().unwrap();
    assert!(controller.project().track(group).is_none());
    assert_eq!(controller.project().track(a).unwrap().routing.output, None);
}

#[test]
fn unfreeze_gives_back_the_original_and_save_keeps_the_freeze() {
    let mut controller = crate::controller::offline_controller();
    let original = controller
        .add_track(crate::controller::NewTrack::Audio, None)
        .unwrap();
    controller.rename_track(original, "Lead").unwrap();
    let channel = ChannelTarget::Track(original);
    controller.set_lanes_folded(channel, true).unwrap();
    let model = controller.project().track(original).unwrap().clone();
    // Freeze without the render: the frozen track replaces the original.
    let frozen = controller.put_render_track(&model, 0, RenderMode::Freeze);
    assert_eq!(frozen, original);
    let folded = |c: &Controller| c.project().track(original).unwrap().lanes_folded;
    assert!(
        folded(&controller),
        "the freeze keeps the strip of the lanes"
    );
    controller.set_lanes_folded(channel, false).unwrap();
    controller
        .set_channel(
            ChannelTarget::Track(frozen),
            sounder_engine::ChannelParam::Volume(0.5),
        )
        .unwrap();
    let saved = controller.project_to_save();
    assert_eq!(
        saved.frozen_originals().len(),
        1,
        "the file keeps the freeze"
    );
    assert_eq!(saved.frozen_original(original).unwrap().name, "Lead");
    assert!(controller.is_frozen(frozen));
    controller.unfreeze(frozen).unwrap();
    assert!(controller.project().track(original).is_some());
    assert!(!controller.is_frozen(frozen));
    assert!(!folded(&controller), "the unfreeze keeps the last state");
    assert_eq!(
        controller.project().track(original).unwrap().channel.volume,
        0.5
    );
}

/// Give a controller with the tracks 0 to 5: track 0 is a group of 1 and 2,
/// track 3 is a group of 4. Track 5 is free.
fn two_groups() -> (Controller, Vec<TrackId>) {
    use crate::controller::{NewTrack, offline_controller};

    let mut c = offline_controller();
    let mut add = |name: &str| {
        let id = c.add_track(NewTrack::Audio, None).unwrap();
        c.rename_track(id, name).unwrap();
        id
    };
    let [kick, snare, bass, free] = ["Kick", "Snare", "Bass", "Free"].map(&mut add);
    let drums = c.group_tracks(&[kick, snare]).unwrap();
    c.rename_track(drums, "Drums").unwrap();
    let low = c.group_tracks(&[bass]).unwrap();
    c.rename_track(low, "Low").unwrap();
    (c, vec![drums, kick, snare, low, bass, free])
}

/// The order of the tracks as places in `ids`.
fn order(c: &Controller, ids: &[TrackId]) -> Vec<usize> {
    let place = |t: &TrackModel| ids.iter().position(|id| *id == t.id).unwrap();
    c.project().tracks().iter().map(place).collect()
}

#[test]
fn a_drop_changes_the_place_and_the_group_in_one_undo_step() {
    let (mut c, ids) = two_groups();
    let [drums, kick, _, low, _, free] = ids[..] else {
        unreachable!()
    };
    let into = TrackDrop {
        index: 2,
        group: Some(drums),
    };
    let plan = c.plan_track_drop(free, into).unwrap();
    assert!(plan.doing.ends_with("into the group Drums"), "{plan:?}");
    let text = c.drop_track(free, into).unwrap();
    assert_eq!(text, Some(plan.done));
    assert_eq!(order(&c, &ids), [0, 1, 5, 2, 3, 4]);
    assert_eq!(c.project().group_of(free), Some(drums));
    c.undo().unwrap();
    assert_eq!(order(&c, &ids), [0, 1, 2, 3, 4, 5]);
    assert_eq!(c.project().group_of(free), None);
    // The same place out of the group: only the output changes.
    let out = TrackDrop {
        index: 1,
        group: None,
    };
    let text = c.drop_track(kick, out).unwrap().unwrap();
    assert!(text.ends_with("moved out of the group Drums"), "{text}");
    assert_eq!(order(&c, &ids), [0, 1, 2, 3, 4, 5]);
    assert_eq!(c.project().track(kick).unwrap().routing.output, None);
    c.undo().unwrap();
    // Nothing changes: no undo step.
    let same = TrackDrop {
        index: 1,
        group: Some(drums),
    };
    assert_eq!(c.drop_track(kick, same).unwrap(), None);
    // A group goes with all its tracks, also into another group.
    let nested = TrackDrop {
        index: 4,
        group: Some(low),
    };
    c.drop_track(drums, nested).unwrap();
    assert_eq!(order(&c, &ids), [3, 0, 1, 2, 4, 5]);
    assert!(c.project().is_inside(kick, low));
    assert_eq!(c.project().group_of(kick), Some(drums));
}

#[test]
fn a_drop_keeps_or_names_a_chosen_output_and_refuses_loops() {
    let (mut c, ids) = two_groups();
    let [drums, kick, snare, low, _, free] = ids[..] else {
        unreachable!()
    };
    // The snare plays through the kick track, inside the group: a move in the group
    // keeps this output.
    c.set_track_output(snare, Some(kick)).unwrap();
    let inside = TrackDrop {
        index: 1,
        group: Some(drums),
    };
    c.drop_track(snare, inside).unwrap();
    let output = |c: &Controller| c.project().track(snare).unwrap().routing.output;
    assert_eq!(output(&c), Some(kick));
    // Another group takes the output, and the text names the old one.
    let other = TrackDrop {
        index: 5,
        group: Some(low),
    };
    let text = c.drop_track(snare, other).unwrap().unwrap();
    assert!(text.contains("Low. Its output was"), "{text}");
    assert!(text.contains("Kick"), "{text}");
    assert_eq!(output(&c), Some(low));
    // A group into itself.
    let own = TrackDrop {
        index: 1,
        group: Some(drums),
    };
    let error = c.drop_track(drums, own).unwrap_err();
    assert!(error.contains("into itself"), "{error}");
    // A track that takes the sound of the group.
    let input = AudioInput {
        track: drums,
        tap: Default::default(),
    };
    c.set_audio_input(free, Some(input)).unwrap();
    let before = order(&c, &ids);
    let error = c.drop_track(free, own).unwrap_err();
    assert!(error.contains("takes a signal"), "{error}");
    assert_eq!(order(&c, &ids), before);
    assert_eq!(c.project().group_of(free), None);
}

/// Give a controller with track A and track B. A compressor on B takes
/// its side-chain from A.
fn sidechain_setup() -> (Controller, TrackId, TrackId, DeviceId) {
    use crate::controller::{DeviceChoice, NewTrack, offline_controller};

    let mut controller = offline_controller();
    let a = controller.add_track(NewTrack::Audio, None).unwrap();
    let b = controller.add_track(NewTrack::Audio, None).unwrap();
    let comp = controller
        .insert_device(
            ChannelTarget::Track(b),
            None,
            &DeviceChoice::Builtin(DeviceKind::Compressor),
        )
        .unwrap();
    let sidechain = Sidechain {
        track: a,
        tap: sounder_model::Tap::PostFx,
    };
    controller.set_sidechain(comp, Some(sidechain)).unwrap();
    (controller, a, b, comp)
}

fn sidechain_of(controller: &Controller, comp: DeviceId) -> Option<TrackId> {
    controller
        .project()
        .device(comp)
        .and_then(|d| d.sidechain)
        .map(|s| s.track)
}

#[test]
fn freeze_save_and_unfreeze_keep_the_sidechain() {
    // D35: the swap of a frozen track was a remove and an insert, and the
    // remove cleared the side-chains that point to the track.
    let (mut controller, a, _, comp) = sidechain_setup();
    let source = controller.project().track(a).unwrap().clone();
    controller.checkpoint("Freeze", None);
    let frozen = controller.put_render_track(&source, 0, RenderMode::Freeze);
    assert!(controller.is_frozen(frozen));
    assert_eq!(sidechain_of(&controller, comp), Some(frozen));
    let saved = controller.project_to_save();
    assert_eq!(
        saved
            .device(comp)
            .and_then(|d| d.sidechain)
            .map(|s| s.track),
        Some(source.id)
    );
    controller.unfreeze(frozen).unwrap();
    assert_eq!(sidechain_of(&controller, comp), Some(source.id));
}

#[test]
fn undo_of_a_freeze_forgets_the_frozen_track() {
    // D36: the frozen tracks were outside the undo history.
    let (mut controller, a, _, _) = sidechain_setup();
    let source = controller.project().track(a).unwrap().clone();
    controller.checkpoint("Freeze", None);
    let frozen = controller.put_render_track(&source, 0, RenderMode::Freeze);
    controller.undo().unwrap();
    assert!(!controller.is_frozen(frozen));
    controller.redo().unwrap();
    assert!(controller.is_frozen(frozen));
    controller.undo().unwrap();
    assert!(controller.project_to_save().track(a).is_some());
    // A new track can get the next ID: it is not frozen.
    let new = controller
        .add_track(crate::controller::NewTrack::Audio, None)
        .unwrap();
    assert!(!controller.is_frozen(new));
    // A new project has no frozen tracks.
    controller.redo().unwrap_err();
    let source = controller.project().track(a).unwrap().clone();
    let frozen = controller.put_render_track(&source, 0, RenderMode::Freeze);
    controller.new_project();
    let new = controller
        .add_track(crate::controller::NewTrack::Audio, None)
        .unwrap();
    assert_eq!(new, frozen, "the IDs start again");
    assert!(!controller.is_frozen(new));
}

/// Give a controller with one MIDI track of the default synth and an EQ
/// with a cut. The track has two clips of one bar with a note: at bar 1
/// and at bar 5.
fn two_clip_setup() -> (Controller, TrackId) {
    use crate::controller::{ClipRef, NewTrack, offline_controller};
    use sounder_model::Note;

    let mut c = offline_controller();
    let synth = crate::controller::InstrumentChoice::Builtin(sounder_model::InstrumentKind::Synth2);
    let a = c.add_track(NewTrack::Midi(Some(synth)), None).unwrap();
    for start in [0.0, 15_360.0] {
        let clip = c.insert_timeline_midi_clip(a, start, 3840.0).unwrap();
        c.set_notes(
            ClipRef::Timeline(clip),
            vec![Note::new(0.0, 1920.0, 60, 100)],
            "Notes",
        )
        .unwrap();
    }
    let eq = c
        .insert_device(
            ChannelTarget::Track(a),
            None,
            &crate::controller::DeviceChoice::Builtin(DeviceKind::Eq),
        )
        .unwrap();
    c.set_device_param(eq, 1, -12.0).unwrap();
    (c, a)
}

/// Render the mix and give its left channel.
fn mix_samples(c: &mut Controller, name: &str) -> Vec<f32> {
    mix_frames(c, name).into_iter().step_by(2).collect()
}

/// Render the mix of the arrangement of the controller to a 32-bit float
/// WAV file and give its stereo samples.
pub(super) fn mix_frames(c: &mut Controller, name: &str) -> Vec<f32> {
    let dir = sounder_test_dir::TestDir::new(name);
    let path = dir.join("mix.wav");
    let request = ExportRequest {
        path: path.clone(),
        file_type: sounder_io::export::FileType::Wav,
        format: sounder_io::export::WavFormat::Float32,
        dither: false,
        range: ExportRange::Arrangement,
        tail_seconds: 3.0,
        content: ExportContent::Mix,
        mp3: Default::default(),
        target: None,
    };
    let task = c.export_task(request, Arc::new(project_io::ExportProgress::default()));
    task().unwrap();
    let mut reader = hound::WavReader::open(&path).unwrap();
    reader.samples::<f32>().map(Result::unwrap).collect()
}

/// D-4: an export and a freeze follow the pad mutes, and the export tells
/// about them, also when the track is frozen. The mute of an old audio does
/// not stay: after the unfreeze the pad plays again.
#[test]
fn exports_and_freezes_follow_the_pad_mutes_and_the_export_tells_them() {
    use crate::controller::{ClipRef, InstrumentChoice, NewTrack, offline_controller};
    use sounder_model::{InstrumentKind, Note};
    let mut c = offline_controller();
    let drums = InstrumentChoice::Builtin(InstrumentKind::Drums);
    let track = c.add_track(NewTrack::Midi(Some(drums)), None).unwrap();
    let clip = c.insert_timeline_midi_clip(track, 0.0, 3840.0).unwrap();
    // The kick on beat 1, the snare on beat 3.
    let notes = vec![
        Note::new(0.0, 240.0, 36, 100),
        Note::new(1920.0, 240.0, 38, 100),
    ];
    c.set_notes(ClipRef::Timeline(clip), notes, "Notes")
        .unwrap();
    let hits = |c: &mut Controller, name: &str| {
        let out = mix_samples(c, name);
        [0, 48_000].map(|at| out[at..at + 6_000].iter().any(|s| s.abs() > 0.01))
    };
    assert_eq!(hits(&mut c, "pads-all"), [true, true]);
    assert_eq!(project_io::silent_pads_warning(c.project()), None);
    c.set_pad_mute(track, 0, true).unwrap();
    assert_eq!(hits(&mut c, "pads-mute"), [false, true]);
    c.set_pad_mute(track, 0, false).unwrap();
    c.set_pad_solo(track, 0, true).unwrap();
    assert_eq!(hits(&mut c, "pads-solo"), [true, false]);
    c.render_track(track, RenderMode::Freeze).unwrap();
    wait_render(&mut c);
    assert!(c.is_frozen(track), "{:?}", c.take_notices());
    assert_eq!(hits(&mut c, "pads-frozen"), [true, false]);
    let warning = project_io::silent_pads_warning(c.project()).unwrap();
    assert!(warning.contains("(pad 1 soloed)"), "{warning}");
    c.unfreeze(track).unwrap();
    c.clear_pad_mutes(track).unwrap();
    assert_eq!(hits(&mut c, "pads-clear"), [true, true]);
}

/// Phase 93: a freeze makes the track an audio track with one audio clip
/// in the place of each MIDI clip, the clip and its tail, with no audio
/// over the empty bars, and the mix sounds the same.
#[test]
fn a_freeze_puts_one_audio_clip_in_the_place_of_each_midi_clip() {
    let (mut c, a) = two_clip_setup();
    let before = mix_samples(&mut c, "midi");
    c.render_track(a, RenderMode::Freeze).unwrap();
    wait_render(&mut c);
    assert!(c.is_frozen(a), "{:?}", c.take_notices());
    let tempo = c.settings.tempo;
    let track = c.project().track(a).unwrap();
    assert!(!track.is_midi());
    assert!(track.devices.is_empty(), "the effects are in the audio");
    let places: Vec<(f64, f64)> = track
        .clips
        .iter()
        .map(|clip| (clip.start(), clip.end(tempo)))
        .collect();
    assert_eq!(places.len(), 2, "{places:?}");
    assert_eq!(places[0].0, 0.0);
    assert_eq!(places[1].0, 15_360.0);
    for (start, end) in &places {
        // The clip and a release tail, far less than the 3 empty bars.
        assert!(
            end - start >= 3830.0 && end - start < 3840.0 + 1920.0,
            "{places:?}"
        );
    }
    let after = mix_samples(&mut c, "frozen");
    let length = before.len().min(after.len());
    assert!(length > 48_000 * 8, "both renders have the song");
    let peak = before.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
    let error = before[..length]
        .iter()
        .zip(&after[..length])
        .fold(0.0_f32, |m, (a, b)| m.max((a - b).abs()));
    assert!(peak > 0.01, "the song has sound");
    assert!(
        error < peak * 1e-4,
        "the frozen track sounds the same: error {error}, peak {peak}"
    );
}

/// D94: a freeze writes one short file for each clip and its tail. The
/// clips load into memory, and each has a waveform overview with the
/// peaks of its audio: the note at the clip start, silence at the end.
#[test]
fn a_frozen_clip_has_its_own_file_in_memory_and_an_overview_with_its_peaks() {
    let (mut c, a) = two_clip_setup();
    c.render_track(a, RenderMode::Freeze).unwrap();
    wait_render(&mut c);
    let track = c.project().track(a).unwrap();
    let mut files = Vec::new();
    for clip in &track.clips {
        let sounder_model::TimelineContent::Audio(audio) = &clip.content else {
            panic!("an audio clip");
        };
        assert!(
            matches!(audio.clip.source, sounder_model::ClipSource::Memory(_)),
            "a frozen clip is in memory"
        );
        assert_eq!(audio.clip.params.source_start, 0, "its own file");
        let file = clip.file.clone().unwrap();
        assert!(file.exists());
        files.push(file);
        let peaks = crate::overview::Peaks::of_source(&audio.clip.source).unwrap();
        assert!(peaks.max(0, 24_000) > 0.01, "the note is in the overview");
        let frames = audio.clip.params.source_end;
        assert!(peaks.max(frames - 256, 256) < 0.01, "the tail ends");
    }
    assert_eq!(files.len(), 2);
    assert_ne!(files[0], files[1], "one file for each clip");
    // The long render of the track is gone.
    let renders = std::fs::read_dir(files[0].parent().unwrap())
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let stem = files[0].file_stem().unwrap().to_string_lossy().into_owned();
            stem.strip_suffix("-1")
                .is_some_and(|s| name == format!("{s}.wav"))
        })
        .count();
    assert_eq!(renders, 0, "no long render stays");
    // Transpose and reverse work on a frozen clip (D78).
    let first = track.clips[0].id;
    c.set_clip_reverse(first, true).unwrap();
}

/// Phase 93: a frozen audio clip is a normal audio clip: a split cuts it.
#[test]
fn a_frozen_clip_can_be_cut_and_the_unfreeze_gives_the_midi_back() {
    let (mut c, a) = two_clip_setup();
    c.render_track(a, RenderMode::Freeze).unwrap();
    wait_render(&mut c);
    let first = c.project().track(a).unwrap().clips[0].id;
    c.split_clip(first, 1920.0).unwrap();
    assert_eq!(c.project().track(a).unwrap().clips.len(), 3);
    c.unfreeze(a).unwrap();
    let track = c.project().track(a).unwrap();
    assert!(track.is_midi());
    let starts: Vec<f64> = track.clips.iter().map(|clip| clip.start()).collect();
    assert_eq!(starts, [0.0, 15_360.0]);
    assert!(
        track
            .clips
            .iter()
            .all(|clip| matches!(clip.content, sounder_model::TimelineContent::Midi(_)))
    );
}

/// Tick the controller until the renders and their imports end.
pub(in crate::controller) fn wait_render(controller: &mut Controller) {
    let start = Instant::now();
    while controller.is_rendering() || controller.importer.pending() > 0 {
        controller.tick();
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "the render hangs"
        );
        thread::sleep(Duration::from_millis(5));
    }
    controller.tick();
}

/// Give a controller with two MIDI tracks of the default synth. Each has
/// a timeline clip of one bar with a note. Track A also has a session
/// clip and a volume lane.
fn midi_setup() -> (Controller, TrackId, TrackId) {
    use crate::controller::{ClipRef, NewTrack, offline_controller};
    use sounder_model::{AutomationOwner, Note};

    let mut c = offline_controller();
    let a = c.add_track(NewTrack::Midi(None), None).unwrap();
    let b = c.add_track(NewTrack::Midi(None), None).unwrap();
    c.add_scene("Scene");
    for track in [a, b] {
        let clip = c.insert_timeline_midi_clip(track, 0.0, 3840.0).unwrap();
        c.set_notes(
            ClipRef::Timeline(clip),
            vec![Note::new(0.0, 1920.0, 60, 100)],
            "Notes",
        )
        .unwrap();
    }
    c.insert_midi_clip(a, 0, Some(1)).unwrap();
    c.set_notes(
        ClipRef::Slot(a, 0),
        vec![Note::new(0.0, 960.0, 64, 100)],
        "Notes",
    )
    .unwrap();
    let owner = AutomationOwner::of_channel(ChannelTarget::Track(a));
    c.add_automation_point(owner, AutomationTarget::Volume, 0.0, 0.5)
        .unwrap();
    (c, a, b)
}

#[test]
fn freeze_renders_clips_and_slots_and_keeps_the_mixer_lanes() {
    let (mut c, a, _) = midi_setup();
    c.render_track(a, RenderMode::Freeze).unwrap();
    wait_render(&mut c);
    assert!(c.is_frozen(a), "{:?}", c.take_notices());
    let track = c.project().track(a).unwrap();
    assert!(!track.is_midi());
    assert_eq!(track.clips.len(), 1, "the timeline render");
    let slot = track.slots[0].as_ref().expect("the slot render");
    assert!(matches!(slot.clip, SlotClip::Audio(_)));
    assert!(
        track
            .automation
            .iter()
            .any(|lane| lane.target == AutomationTarget::Volume),
        "the volume lane stays on the audio track"
    );
    // An edit of the lane goes back with the unfreeze.
    let owner = sounder_model::AutomationOwner::of_channel(ChannelTarget::Track(a));
    c.add_automation_point(owner, AutomationTarget::Volume, 1920.0, 0.25)
        .unwrap();
    c.unfreeze(a).unwrap();
    let original = c.project().track(a).unwrap();
    assert!(original.is_midi());
    assert!(matches!(
        original.slots[0].as_ref().unwrap().clip,
        SlotClip::Midi(_)
    ));
    let points = original
        .automation
        .iter()
        .find(|lane| lane.target == AutomationTarget::Volume)
        .map(|lane| lane.envelope.points().len());
    assert_eq!(points, Some(2));
}

#[test]
fn freeze_all_is_one_undo_step() {
    let (mut c, a, b) = midi_setup();
    let depth = c.history_depth();
    assert_eq!(c.freeze_all_midi().unwrap(), 2);
    assert!(
        c.render_track(a, RenderMode::Freeze).is_err(),
        "one render at a time"
    );
    wait_render(&mut c);
    assert!(c.is_frozen(a) && c.is_frozen(b));
    assert_eq!(c.history_depth(), depth + 1);
    assert_eq!(c.history.undo_label(), Some(FREEZE_ALL));
    assert!(c.freeze_all_midi().is_err(), "nothing is left to freeze");
    c.undo().unwrap();
    assert!(!c.is_frozen(a) && !c.is_frozen(b));
    assert!(c.project().track(a).unwrap().is_midi());
    assert!(c.project().track(b).unwrap().is_midi());
}

#[test]
fn a_frozen_track_stays_frozen_after_a_save_and_a_load() {
    let (mut c, a, _) = midi_setup();
    c.render_track(a, RenderMode::Freeze).unwrap();
    wait_render(&mut c);
    let folder = sounder_test_dir::TestDir::new("freeze");
    let path = folder.join("frozen.sounder");
    c.save_project(Some(path.clone())).unwrap();
    c.open_project(&path).unwrap();
    wait_render(&mut c);
    assert!(c.is_frozen(a), "the file keeps the freeze");
    assert!(!c.project().track(a).unwrap().is_midi());
    c.unfreeze(a).unwrap();
    assert!(c.project().track(a).unwrap().is_midi());
    // A new device does not take an ID of the original.
    let ids: Vec<_> = c
        .project()
        .track(a)
        .unwrap()
        .devices
        .iter()
        .map(|d| d.id)
        .collect();
    let new = c
        .insert_device(
            ChannelTarget::Track(a),
            None,
            &crate::controller::DeviceChoice::Builtin(DeviceKind::Utility),
        )
        .unwrap();
    assert!(!ids.contains(&new));
}

#[test]
fn a_heavy_project_names_the_costly_tracks_once() {
    let (mut c, a, b) = midi_setup();
    c.take_notices();
    c.load.playing = true;
    c.load.average = 0.9;
    c.load.add_track(a, 0.3, Instant::now());
    c.load.add_track(b, 0.5, Instant::now());
    let start = Instant::now();
    c.check_heavy(start);
    c.check_heavy(start + Duration::from_secs(4));
    assert!(c.take_notices().is_empty(), "under 5 s");
    c.check_heavy(start + Duration::from_secs(6));
    let notices = c.take_notices();
    assert_eq!(notices.len(), 1);
    let name_b = &c.project().track(b).unwrap().name;
    assert!(
        notices[0].text.contains(&format!("{name_b} 50 %")),
        "{}",
        notices[0].text
    );
    c.check_heavy(start + Duration::from_secs(20));
    assert!(c.take_notices().is_empty(), "one notice in two minutes");
    assert_eq!(c.heaviest_tracks(3), [b, a]);
    assert_eq!(c.heaviest_tracks(1), [b]);
    assert_eq!(c.freeze_problem(b), None);
    let audio = c.project.add_track("audio");
    assert!(c.freeze_problem(audio).unwrap().contains("MIDI track"));
}

#[test]
fn convert_to_audio_has_no_original() {
    let (mut c, a, _) = midi_setup();
    c.render_track(a, RenderMode::Flatten).unwrap();
    wait_render(&mut c);
    assert!(!c.is_frozen(a));
    assert!(!c.project().track(a).unwrap().is_midi());
    assert_eq!(c.project().track(a).unwrap().clips.len(), 1);
}

#[test]
fn sanitize_keeps_a_file_name() {
    assert_eq!(sanitize("Lead 1/2"), "Lead_1_2");
    assert_eq!(sanitize(""), "track");
}

#[test]
fn ctrl_click_solo_keeps_one_track_and_a_second_click_ends_it() {
    use sounder_engine::ChannelParam;

    use crate::controller::{NewTrack, offline_controller};

    let mut controller = offline_controller();
    let tracks: Vec<TrackId> = (0..3)
        .map(|_| controller.add_track(NewTrack::Midi(None), None).unwrap())
        .collect();
    let ret = controller.add_return("");
    let solo = |c: &Controller, t: TrackId| c.project().track(t).unwrap().channel.solo;
    for track in &tracks[..2] {
        controller
            .set_channel(ChannelTarget::Track(*track), ChannelParam::Solo(true))
            .unwrap();
    }
    controller
        .set_channel(ChannelTarget::Return(ret), ChannelParam::Solo(true))
        .unwrap();
    let steps = controller.history_depth();
    controller
        .solo_exclusive(ChannelTarget::Track(tracks[2]))
        .unwrap();
    assert_eq!(controller.history_depth(), steps + 1);
    assert_eq!(
        tracks
            .iter()
            .map(|t| solo(&controller, *t))
            .collect::<Vec<_>>(),
        [false, false, true]
    );
    assert!(
        controller.project().returns()[0].channel.solo,
        "the return tracks are a separate group"
    );
    controller
        .solo_exclusive(ChannelTarget::Track(tracks[2]))
        .unwrap();
    assert!(!solo(&controller, tracks[2]), "the only solo goes off");
    assert!(controller.solo_exclusive(ChannelTarget::Master).is_err());
}

#[test]
fn solo_safe_of_a_return_track_is_an_undo_step() {
    use sounder_engine::ReturnId;

    use crate::controller::offline_controller;

    let mut controller = offline_controller();
    let ret = controller.add_return("");
    controller.set_solo_safe(ret, true).unwrap();
    assert!(controller.project().returns()[0].channel.solo_safe);
    assert_eq!(controller.undo().unwrap(), "Solo safe");
    assert!(!controller.project().returns()[0].channel.solo_safe);
    assert!(controller.set_solo_safe(ReturnId(99), true).is_err());
}
