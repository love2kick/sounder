use sounder_core::buffer::AudioBuffer;
use sounder_core::warp::WarpMode;
use sounder_engine::{ChannelParam, InstrumentKind, LaunchMode};
use sounder_model::{ClipLaunch, MidiClip, Note, TempoPoint};

use super::*;
use crate::controller::{InstrumentChoice, NewTrack, offline_controller};

const BAR: f64 = 3_840.0;
const VOLUME: AutomationTarget = AutomationTarget::Volume;

fn midi_slot(name: &str, pitches: &[u8], bars: f64) -> SlotModel {
    let step = bars * BAR / pitches.len() as f64;
    let notes = pitches
        .iter()
        .enumerate()
        .map(|(i, &pitch)| Note::new(i as f64 * step, step / 2.0, pitch, 100))
        .collect();
    let clip = MidiClip::new(notes, bars * BAR, true);
    SlotModel::new(name, None, SlotClip::Midi(Arc::new(clip)))
}

fn audio_slot(bars: f64) -> SlotModel {
    let frames = (bars * 96_000.0) as usize;
    let buffer = AudioBuffer::new(48_000, vec![vec![0.25; frames]; 2]);
    let clip = AudioTimelineClip::new(ClipModel {
        source: ClipSource::Memory(Arc::new(buffer)),
        sample_rate: 48_000,
        params: ClipParams {
            looped: true,
            ..ClipParams::full(frames as u64, 0.0, 48_000.0)
        },
    });
    SlotModel::new(
        "Loop",
        Some("/loops/loop.wav".into()),
        SlotClip::Audio(clip),
    )
}

/// Two synth tracks, an audio track and the lines Intro (4 bars), Verse (2
/// bars, two times, 90 BPM) and an empty line.
fn setup() -> (Controller, [TrackId; 3]) {
    let mut c = offline_controller();
    let synth = || NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth)));
    let ids = [synth(), synth(), NewTrack::Audio].map(|t| c.add_track(t, None).unwrap());
    for (row, name) in ["Intro", "Verse", "Break"].into_iter().enumerate() {
        assert_eq!(c.insert_named_scene(row, name), Ok(row));
    }
    let mut put = |track, row, slot| c.project.set_slot(track, row, Some(slot)).unwrap();
    put(ids[0], 0, midi_slot("Bass", &[36, 38], 2.0));
    put(ids[2], 0, audio_slot(4.0));
    put(ids[0], 1, midi_slot("Bass 2", &[40, 41, 43], 2.0));
    put(ids[1], 1, midi_slot("Lead", &[60], 1.0));
    c.set_scene_repeats(1, 2).unwrap();
    c.set_scene_tempo(1, Some(90.0)).unwrap();
    (c, ids)
}

/// The starts and the ends of the clips of a track in bars, with the names.
fn clips(c: &Controller, track: TrackId) -> Vec<(String, f64, f64)> {
    let map = c.tempo_timeline_48k();
    let clips = c.project().track(track).unwrap().clips.iter();
    clips
        .map(|clip| {
            let bars = |tick: f64| (tick / BAR * 1_000.0).round() / 1_000.0;
            (
                clip.name.clone(),
                bars(clip.start()),
                bars(clip.end_on(&map)),
            )
        })
        .collect()
}

fn locators(c: &Controller) -> Vec<(String, f64)> {
    let locators = c.project().song().locators.iter();
    locators.map(|l| (l.name.clone(), l.tick / BAR)).collect()
}

#[test]
fn all_lines_make_the_song_in_one_undo_step() {
    let (mut c, [bass, lead, audio]) = setup();
    let steps = c.history.len();
    let song = c
        .copy_to_arrangement(&GridPart::AllLines, ArrangePlace::End)
        .unwrap();
    assert_eq!(c.history.len(), steps + 1);
    assert_eq!((song.start, song.end, song.lines), (0.0, 8.0 * BAR, 2));
    assert_eq!(
        song.text,
        "2 lines are in the arrangement: 4 clips in bars 1 to 8."
    );
    let name = str::to_owned;
    assert_eq!(
        clips(&c, bass),
        [(name("Bass"), 0.0, 4.0), (name("Bass 2"), 4.0, 8.0)]
    );
    assert_eq!(clips(&c, lead), [(name("Lead"), 4.0, 8.0)]);
    assert_eq!(clips(&c, audio), [(name("Loop"), 0.0, 4.0)]);
    // The empty line gives nothing. Each other line has a locator and its tempo.
    assert_eq!(locators(&c), [(name("Intro"), 0.0), (name("Verse"), 4.0)]);
    let map = c.tempo_timeline_48k();
    assert_eq!((map.tempo_at(BAR), map.tempo_at(5.0 * BAR)), (120.0, 90.0));
    assert_eq!(song.clips.len(), 4);
    c.undo().unwrap();
    assert!(clips(&c, bass).is_empty() && locators(&c).is_empty());
    assert_eq!(c.arrangement_content(), None);
}

#[test]
fn a_song_goes_to_the_end_or_replaces_the_arrangement() {
    let (mut c, [bass, ..]) = setup();
    c.insert_timeline_midi_clip(bass, BAR, 1.5 * BAR).unwrap();
    c.add_locator(BAR, "Old");
    assert_eq!(c.song_end(), 3.0 * BAR);
    assert_eq!(c.arrangement_content().unwrap(), "1 clip and 1 locator");
    c.copy_to_arrangement(&GridPart::AllLines, ArrangePlace::End)
        .unwrap();
    assert_eq!(clips(&c, bass).len(), 3);
    let names: Vec<String> = locators(&c).into_iter().map(|l| l.0).collect();
    assert_eq!(names, ["Old", "Intro", "Verse"]);
    assert_eq!(locators(&c)[1].1, 3.0);
    c.undo().unwrap();
    let folds = [ChannelTarget::Track(bass), ChannelTarget::Master];
    for channel in folds {
        c.set_lanes_folded(channel, true).unwrap();
    }
    c.copy_to_arrangement(&GridPart::AllLines, ArrangePlace::Replace)
        .unwrap();
    for channel in folds {
        let owner = AutomationOwner::of_channel(channel);
        assert!(c.project().lanes_folded(owner), "{owner}: the fold stays");
    }
    assert_eq!(clips(&c, bass).len(), 2);
    assert_eq!(locators(&c).len(), 2);
    c.undo().unwrap();
    assert_eq!(clips(&c, bass).len(), 1);
    assert_eq!(locators(&c), [("Old".to_owned(), 1.0)]);
}

#[test]
fn a_line_in_the_middle_keeps_the_song_around_it() {
    let (mut c, [bass, lead, _]) = setup();
    for track in [bass, lead] {
        c.insert_timeline_midi_clip(track, 0.0, 12.0 * BAR).unwrap();
    }
    c.project.song_mut().tempo.push(TempoPoint {
        tick: 8.0 * BAR,
        tempo: 140.0,
        ramp: false,
    });
    c.tempo_map_changed();
    // The drop snaps to the bar line.
    let made = c
        .copy_to_arrangement(&GridPart::Lines(vec![1]), ArrangePlace::At(2.1 * BAR))
        .unwrap();
    assert_eq!((made.start, made.end), (2.0 * BAR, 6.0 * BAR));
    assert_eq!(
        made.text,
        "Line \"Verse\" is in the arrangement: 2 clips in bars 3 to 6."
    );
    let map = c.tempo_timeline_48k();
    let tempos = [1.0, 3.0, 7.0, 9.0].map(|bar| map.tempo_at(bar * BAR));
    assert_eq!(tempos, [120.0, 90.0, 120.0, 140.0]);
    let parts = clips(&c, bass);
    assert_eq!(parts.len(), 3);
    assert_eq!((parts[0].2, parts[1].1, parts[1].2), (2.0, 2.0, 6.0));
    assert_eq!((parts[2].1, parts[2].2), (6.0, 12.0));
}

/// L-8: each field of a slot and of its clip goes into the timeline clip.
#[test]
fn a_cell_keeps_all_its_fields_in_the_arrangement() {
    let (mut c, [bass, _, audio]) = setup();
    let mut slot = audio_slot(1.0);
    slot.color = Some(3);
    slot.mode = LaunchMode::Repeat;
    slot.launch = ClipLaunch {
        velocity: 0.5,
        ..ClipLaunch::default()
    };
    let pan = AutomationTarget::Pan;
    lane_or_insert(&mut slot.envelopes, pan)
        .envelope
        .insert(AutomationPoint::new(0.0, 0.5));
    let SlotClip::Audio(clip) = &mut slot.clip else {
        panic!("an audio slot");
    };
    clip.clip.params.gain = 0.7;
    clip.transpose = 3.0;
    clip.clip.params.reverse = true;
    clip.warp = Some(100.0);
    clip.warp_mode = WarpMode::Complex;
    let source = clip.clone();
    c.project.set_slot(audio, 0, Some(slot)).unwrap();
    let cell = GridPart::Cells(vec![(audio, 0)]);
    let made = c.copy_to_arrangement(&cell, ArrangePlace::At(BAR)).unwrap();
    let [(track, id, ..)] = made.clips[..] else {
        panic!("one clip");
    };
    assert_eq!(track, audio);
    let made = c.project().clip(id).unwrap().1.clone();
    assert_eq!((made.name.as_str(), made.color), ("Loop", Some(3)));
    assert_eq!(made.file, Some("/loops/loop.wav".into()));
    assert_eq!(made.envelopes.len(), 1);
    assert_eq!(made.envelopes[0].target, pan);
    assert_eq!(made.envelopes[0].envelope.value_at(10.0, false), Some(0.5));
    let TimelineContent::Audio(new) = &made.content else {
        panic!("an audio clip");
    };
    let (a, b) = (&source.clip.params, &new.clip.params);
    assert_eq!(
        (a.gain, source.transpose, a.reverse),
        (b.gain, new.transpose, b.reverse)
    );
    assert_eq!((source.warp, source.warp_mode), (new.warp, new.warp_mode));
    assert_eq!(source.markers, new.markers);
    let same = |a: &ClipSource, b: &ClipSource| match (a, b) {
        (ClipSource::Memory(a), ClipSource::Memory(b)) => Arc::ptr_eq(a, b),
        _ => false,
    };
    assert!(same(&source.clip.source, &new.clip.source));

    // The MIDI clip is the same one, with its steps, controls and groove.
    let part = GridPart::CellTimes((bass, 0), 3);
    let made = c
        .copy_to_arrangement(&part, ArrangePlace::PlayHead)
        .unwrap();
    let clip = c.project().clip(made.clips[0].1).unwrap().1;
    let TimelineContent::Midi(midi) = &clip.content else {
        panic!("a MIDI clip");
    };
    let slot = c.project().slot(bass, 0).unwrap().clip.midi().unwrap();
    assert!(Arc::ptr_eq(&midi.clip, slot));
    assert_eq!(midi.length, 6.0 * BAR);
}

#[test]
fn a_block_of_cells_fills_its_lines_and_other_tracks_stay() {
    let (mut c, [bass, lead, audio]) = setup();
    c.insert_timeline_midi_clip(lead, 0.0, BAR).unwrap();
    let steps = c.history.len();
    let cells = GridPart::Cells(vec![(bass, 1), (audio, 0), (bass, 0)]);
    let made = c
        .copy_to_arrangement(&cells, ArrangePlace::PlayHead)
        .unwrap();
    assert_eq!(c.history.len(), steps + 1);
    // Line 1 has 4 bars, line 2 follows with one pass. No locator, no tempo.
    assert_eq!((made.start, made.end), (0.0, 6.0 * BAR));
    assert_eq!(clips(&c, bass).len(), 2);
    assert_eq!(clips(&c, lead).len(), 1);
    assert!(locators(&c).is_empty());
    assert!(c.project().song().tempo.is_empty());
    assert!(
        made.text.contains("go along only with the full line"),
        "{}",
        made.text
    );
    // A cell goes to another track of its kind only.
    let to = |track| GridPart::CellOnTrack((bass, 0), track);
    c.copy_to_arrangement(&to(lead), ArrangePlace::At(BAR))
        .unwrap();
    assert!(
        c.copy_to_arrangement(&to(audio), ArrangePlace::End)
            .is_err()
    );
    assert!(
        c.copy_to_arrangement(&GridPart::Cells(vec![(lead, 0)]), ArrangePlace::End)
            .is_err()
    );
}

#[test]
fn automation_in_the_range_gets_the_knob_values() {
    let (mut c, [bass, lead, _]) = setup();
    c.set_channel(ChannelTarget::Track(bass), ChannelParam::Volume(0.6))
        .unwrap();
    let knob = c.target_value(ChannelTarget::Track(bass), VOLUME).unwrap();
    for track in [bass, lead] {
        let lane = lane_or_insert(
            c.project.lanes_mut(AutomationOwner::Track(track)).unwrap(),
            VOLUME,
        );
        for (bar, value) in [(0.0, 0.1), (6.0, 0.3), (12.0, 0.9)] {
            (lane.envelope).insert(AutomationPoint::new(bar * BAR, value));
        }
    }
    let value = |c: &Controller, track, bar: f64| {
        let lanes = c.project().lanes(AutomationOwner::Track(track)).unwrap();
        lanes[0].envelope.value_at(bar * BAR, false).unwrap()
    };
    let before = [1.0, 10.0, 12.0].map(|bar| value(&c, bass, bar));
    let made = c
        .copy_to_arrangement(&GridPart::Lines(vec![0]), ArrangePlace::At(4.0 * BAR))
        .unwrap();
    // A jump at the edge of the range takes one tick.
    for bar in [4.001, 5.5, 7.9] {
        let got = value(&c, bass, bar);
        assert!((got - knob).abs() < 1e-6, "bar {bar}: {got}, knob {knob}");
    }
    assert!(
        made.text.contains("2 automation lanes got the knob values"),
        "{}",
        made.text
    );
    let after = [1.0, 10.0, 12.0].map(|bar| value(&c, bass, bar));
    for (a, b) in before.into_iter().zip(after) {
        assert!((a - b).abs() < 1e-5, "{before:?} {after:?}");
    }
    c.undo().unwrap();
    // A cell changes only the automation of its track.
    let cell = GridPart::Cells(vec![(bass, 0)]);
    c.copy_to_arrangement(&cell, ArrangePlace::At(4.0 * BAR))
        .unwrap();
    assert!((value(&c, bass, 5.0) - knob).abs() < 1e-6);
    assert!((value(&c, lead, 6.0) - 0.3).abs() < 1e-6);
}

/// L-7: a line that goes into the arrangement and back has the same notes.
#[test]
fn a_section_gives_a_line_with_the_same_notes() {
    let (mut c, [bass, lead, audio]) = setup();
    c.copy_to_arrangement(&GridPart::AllLines, ArrangePlace::End)
        .unwrap();
    let steps = c.history.len();
    let intro = c.section_to_line(0).unwrap();
    assert_eq!(c.history.len(), steps + 1);
    assert_eq!(intro.scene, 3);
    assert_eq!(
        intro.text,
        "Line 4 \"Intro 2\" made from the section: 2 clips in 4 bars."
    );
    let line = &c.project().scenes()[3];
    assert_eq!(
        (line.name.as_str(), line.bars, line.tempo),
        ("Intro 2", Some(4), None)
    );
    let slot = |c: &Controller, track, row| c.project().slot(track, row).cloned();
    // A loop that fits stays the same loop, and the audio keeps its source.
    let (old, new) = (slot(&c, bass, 0).unwrap(), slot(&c, bass, 3).unwrap());
    assert!(Arc::ptr_eq(
        old.clip.midi().unwrap(),
        new.clip.midi().unwrap()
    ));
    assert_eq!(
        slot(&c, audio, 3).unwrap().file,
        Some("/loops/loop.wav".into())
    );
    let verse = c.section_to_line(1).unwrap();
    let line = &c.project().scenes()[verse.scene];
    assert_eq!((line.name.as_str(), line.bars), ("Verse 2", Some(4)));
    assert_eq!(line.tempo, Some(90.0));
    // Back into the arrangement: the same notes at the same places.
    let played = |c: &Controller, track| -> Vec<(u8, f64)> {
        let clips = &c.project().track(track).unwrap().clips;
        let clip = audio_edit::merge_midi(clips, 0.0, 16.0 * BAR, 120.0);
        clip.notes().iter().map(|n| (n.pitch, n.start)).collect()
    };
    let before = [bass, lead].map(|track| played(&c, track));
    let lines = GridPart::Lines(vec![3, 4]);
    c.copy_to_arrangement(&lines, ArrangePlace::Replace)
        .unwrap();
    assert_eq!([bass, lead].map(|track| played(&c, track)), before);
    assert!(c.section_to_line(9).is_err());
}

#[test]
fn a_section_with_several_clips_and_automation_becomes_one_clip() {
    let (mut c, [bass, ..]) = setup();
    c.add_locator(0.0, "Verse");
    let part = |row| GridPart::Cells(vec![(bass, row)]);
    c.copy_to_arrangement(&part(0), ArrangePlace::At(0.0))
        .unwrap();
    c.copy_to_arrangement(&part(1), ArrangePlace::At(2.0 * BAR))
        .unwrap();
    let lanes = c.project.lanes_mut(AutomationOwner::Track(bass)).unwrap();
    let lane = lane_or_insert(lanes, VOLUME);
    lane.envelope.insert(AutomationPoint::new(0.0, 0.0));
    lane.envelope.insert(AutomationPoint::new(4.0 * BAR, 1.0));
    let line = c.section_to_line(0).unwrap();
    let slot = c.project().slot(bass, line.scene).unwrap();
    let clip = slot.clip.midi().unwrap();
    let pitches: Vec<u8> = clip.notes().iter().map(|n| n.pitch).collect();
    assert_eq!(pitches, [36, 38, 40, 41, 43]);
    assert!(clip.looped && clip.length() == 4.0 * BAR);
    let value = slot.envelopes[0].envelope.value_at(2.0 * BAR, false);
    assert!((value.unwrap() - 0.5).abs() < 1e-5);
    assert_eq!(c.project().scenes()[line.scene].name, "Verse 2");
}

#[test]
fn several_audio_clips_of_a_section_become_one_file() {
    let (mut c, [_, _, audio]) = setup();
    c.add_locator(0.0, "Verse");
    c.project.set_slot(audio, 1, Some(audio_slot(2.0))).unwrap();
    let cells = GridPart::Cells(vec![(audio, 0), (audio, 1)]);
    c.copy_to_arrangement(&cells, ArrangePlace::PlayHead)
        .unwrap();
    let line = c.section_to_line(0).unwrap();
    assert!(line.text.contains("is a new file."), "{}", line.text);
    let slot = c.project().slot(audio, line.scene).unwrap();
    assert!(slot.clip.looped());
    assert!((slot.clip.length_ticks(120.0) - 6.0 * BAR).abs() < 1.0);
    let file = slot.file.clone().unwrap();
    assert!(file.is_file());
    std::fs::remove_file(file).unwrap();
}

#[test]
fn names_of_new_lines_get_numbers_and_old_names_stay() {
    let (mut c, _) = setup();
    assert_eq!(c.duplicate_scene(1), Ok(2));
    assert_eq!(c.insert_named_scene(0, "Verse"), Ok(0));
    c.name_scene(4, "Intro").unwrap();
    // The same name again changes nothing.
    c.name_scene(1, "Intro").unwrap();
    let names: Vec<&str> = c
        .project()
        .scenes()
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(names, ["Verse 3", "Intro", "Verse", "Verse 2", "Intro 2"]);
    assert_eq!(c.project().scenes()[3].repeats, 2);
    assert!(c.set_scene_repeats(0, 0).is_err());
    assert!(c.set_scene_repeats(0, MAX_LINE_REPEATS + 1).is_err());
}

#[test]
fn a_group_takes_no_clip() {
    let (mut c, [bass, lead, audio]) = setup();
    let group = c.group_tracks(&[bass, lead]).unwrap();
    assert!(
        c.load_into_slot("/loops/loop.wav".into(), group, 0, true)
            .is_err()
    );
    let slot = c.project().slot(audio, 0).unwrap().clone();
    assert!(c.fitted_slot(slot, group).is_err());
}
