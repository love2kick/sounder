//! Edits that read or write files: imports, presets, kits, renders, tries and recorded notes.

use std::path::Path;

use sounder_core::midi::MidiEvent;
use sounder_engine::RecordedEvent;
use sounder_model::{DeviceKind, InstrumentKind, PluginPreset, TrackId};
use sounder_plugin::Owner;

use super::Journal;
use super::test_song::{BAR, Parts};
use crate::browser::BrowserItem;
use crate::controller::renders::tests::wait_render;
use crate::controller::{
    ClipRef, Controller, DeviceChoice, InstrumentChoice, Place, RangeBounce, RenderMode,
    TryRequest, TrySound, TryView,
};
use crate::importer::ImportKind;
use crate::project_io::ExportRange;

pub(super) fn edits(j: &mut Journal, p: &Parts) {
    audio(j, p);
    midi_files(j, p);
    new_rates(j, p);
    presets(j, p);
    browser(j, p);
    renders(j, p);
    recorded_notes(j, p);
}

fn audio(j: &mut Journal, p: &Parts) {
    let missing = p.folder.join("missing.wav");
    let [file, short] = &p.loops;
    j.edit("load", |c| c.load(file.clone()));
    j.edit("load, no file", |c| c.load(missing.clone()));
    j.edit("add_clip_from_file", |c| {
        c.add_clip_from_file(p.audio, file.clone(), 4.0 * BAR)
    });
    j.edit("add_clip_from_file, MIDI track", |c| {
        c.add_clip_from_file(p.synth, file.clone(), 4.0 * BAR)
    });
    j.edit("load_into_slot", |c| {
        c.load_into_slot(file.clone(), p.audio, 1, true)
    });
    j.edit("load_into_slot, one time", |c| {
        c.load_into_slot(short.clone(), p.audio, 1, false)
    });
    j.edit("load_sample", |c| c.load_sample(p.drums, 3, short.clone()));
    j.edit("load_sample, no file", |c| {
        c.load_sample(p.drums, 3, missing)
    });
    j.edit("load_chain_sample", |c| {
        c.set_chain_instrument(p.rack, 0, Some(InstrumentKind::Sampler))
            .unwrap();
        c.load_chain_sample(p.rack, 0, short.clone())
    });
    j.edit("load_sample_folder", |c| {
        c.load_sample_folder(p.sampler, &p.folder)
    });
}

fn midi_files(j: &mut Journal, p: &Parts) {
    let path = p.folder.join("riff.mid");
    j.prepare(|c| {
        c.export_midi_clip(ClipRef::Timeline(p.midi[0]), &path)
            .unwrap()
    });
    j.edit("load_midi_track", |c| c.load_midi_track(&path));
    j.edit("load_midi_track, no file", |c| {
        c.load_midi_track(Path::new("missing.mid")).is_err()
    });
    j.edit("add_midi_clip_from_file", |c| {
        c.add_midi_clip_from_file(p.synth, &path, 4.0 * BAR)
    });
    j.edit("load_midi_into_slot", |c| {
        c.load_midi_into_slot(&path, p.synth, 2)
    });
}

/// The imports of a new sample rate, of a project load and of a missing file.
fn new_rates(j: &mut Journal, p: &Parts) {
    let [file, short] = &p.loops;
    let mut import = |name: &str, path: &Path, kind: ImportKind, rate: u32| {
        j.edit(name, |c| c.importer.start(path.to_owned(), kind, rate));
    };
    import("ReloadClips", file, ImportKind::ReloadClips, 44_100);
    import("ReloadClips, back", file, ImportKind::ReloadClips, 48_000);
    let slot = ImportKind::ReloadSlot(p.audio, 0);
    import("ReloadSlot", short, slot.clone(), 44_100);
    import("ReloadSlot, back", short, slot, 48_000);
    let sample = ImportKind::ReloadSample(p.sampler, 0);
    import("ReloadSample", short, sample, 48_000);
    import("Open", file, ImportKind::Open, 48_000);
    import("Preview", file, ImportKind::Preview, 48_000);
    let missing = p.folder.join("missing.wav");
    import("Open, no file", &missing, ImportKind::Open, 48_000);
    import("Impulse, no file", &missing, ImportKind::Impulse, 48_000);
}

fn presets(j: &mut Journal, p: &Parts) {
    let synth = Owner::Instrument(p.synth);
    let preset =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("presets/builtin.synth/Pluck.sounderpreset");
    j.edit("load_preset", |c| c.load_preset(synth, &preset));
    j.edit("load_preset, other device", |c| {
        c.load_preset(Owner::Device(p.eq), &preset).is_err()
    });
    let nova = j.prepare(|c| {
        let owner = Owner::Instrument(p.nova);
        let preset = PluginPreset {
            plugin_id: sounder_supernova::ID.to_owned(),
            name: "Journal".to_owned(),
            state: Some(c.preset_state(owner).unwrap()),
            rack: None,
            tags: Vec::new(),
        };
        crate::presets::save(&p.folder.join("presets"), &preset).unwrap()
    });
    j.edit("load_preset, plugin", |c| {
        c.load_preset(Owner::Instrument(p.nova), &nova)
    });
    j.edit("step_preset", |c| c.step_preset(synth, 1));

    let track = j.prepare(|c| {
        c.write_track_preset(p.synth, "Journal track", &p.folder)
            .unwrap()
    });
    j.edit("add_track_preset", |c| {
        c.add_track_preset(&track, Some(p.drums))
    });
    let kit = p.folder.join("journal.sounderkit");
    j.prepare(|c| c.save_kit(p.drums, &kit).unwrap());
    j.edit("load_kit", |c| c.load_kit(p.drums, &kit));
    j.edit("load_kit, no drum machine", |c| c.load_kit(p.synth, &kit));
}

fn browser(j: &mut Journal, p: &Parts) {
    let bass = BrowserItem::Instrument(InstrumentChoice::Builtin(InstrumentKind::Synth2));
    let delay = BrowserItem::Effect(DeviceChoice::Builtin(DeviceKind::Delay));
    let sample = BrowserItem::Sample(p.loops[1].clone());
    j.edit("use_item, new track", |c| {
        c.use_item(&bass, Place::NewTrack)
    });
    j.edit("use_item, effect", |c| {
        c.use_item(&delay, Place::Track(p.synth))
    });
    j.edit("use_item, sample on a pad", |c| {
        c.use_item(&sample, Place::Pad(p.drums, 2))
    });
    j.edit("use_item, effect on a pad", |c| {
        c.use_item(&delay, Place::Pad(p.drums, 2))
    });
    j.edit("use_item_owner", |c| {
        c.use_item_owner(&bass, Place::After(p.synth))
    });
    j.edit("use_item, sample on a new track", |c| {
        c.use_item(&sample, Place::NewTrack)
    });

    let request = |sound, place| TryRequest {
        sound,
        name: "Sound".to_owned(),
        place,
        view: TryView::Browser,
        chord: false,
    };
    let instrument = request(
        TrySound::Item(bass),
        Place::Replace(Owner::Instrument(p.synth)),
    );
    j.edit("try_sound, keep_try", |c| {
        c.try_sound(instrument.clone()).unwrap();
        c.keep_try().map(|kept| kept.done)
    });
    j.edit("try_sound, drop_try", |c| {
        c.try_sound(instrument.clone()).unwrap();
        c.drop_try()
    });
    j.edit("try_sound, then an edit", |c| {
        c.try_sound(instrument).unwrap();
        c.rename_track(p.drums, "Kit")
    });
    j.edit("try_sound, sample", |c| {
        let pad = request(TrySound::Item(sample), Place::Pad(p.drums, 2));
        c.try_sound(pad).unwrap();
        assert!(c.wait_for_imports(std::time::Duration::from_secs(60)));
        c.keep_try().map(|kept| kept.done)
    });
    // The phrase of the try plays to its end. Then no note comes into the next entries.
    j.prepare(|c| {
        while c.next_due().is_some() {
            c.tick();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    });
}

fn renders(j: &mut Journal, p: &Parts) {
    // The files of two clips load in any order, and the order gives the clip IDs: one clip stays.
    j.prepare(|c| c.delete_clip(p.midi[1]).unwrap());
    let mut render = |name: &str, start: &dyn Fn(&mut Controller) -> Result<usize, String>| {
        j.edit(name, |c| {
            let answer = start(c);
            wait_render(c);
            answer
        });
    };
    for (name, mode) in [
        ("render_track, bounce", RenderMode::Bounce),
        ("render_track, freeze", RenderMode::Freeze),
        ("render_track, flatten", RenderMode::Flatten),
    ] {
        render(name, &|c| c.render_track(p.synth, mode).map(|()| 1));
    }
    render("render_track, gone", &|c| {
        c.render_track(TrackId(99), RenderMode::Freeze).map(|()| 1)
    });
    render("freeze_all_midi", &|c| c.freeze_all_midi());
    render("bounce_range", &|c| {
        let range = RangeBounce {
            start: 0.0,
            end: BAR,
            in_place: true,
            tail: false,
        };
        c.bounce_range(&[p.synth], range)
    });
    render("bounce_export_range", &|c| {
        c.bounce_export_range(&[p.synth], ExportRange::Bars(1, 1), false, false)
    });
    j.edit("unfreeze, not frozen", |c| c.unfreeze(p.synth));
    j.prepare(|c| {
        c.render_track(p.synth, RenderMode::Freeze).unwrap();
        wait_render(c);
    });
    j.edit("unfreeze", |c| c.unfreeze(p.synth));
    j.prepare(|c| {
        c.undo().unwrap();
        c.undo().unwrap()
    });
}

/// The notes that the engine gave back.
fn recorded_notes(j: &mut Journal, p: &Parts) {
    let play = |c: &mut Controller| {
        let on = MidiEvent::NoteOn {
            pitch: 62,
            velocity: 100,
        };
        for (tick, event) in [(4_000.0, on), (4_400.0, MidiEvent::note_off(62))] {
            let note = RecordedEvent {
                tick,
                event,
                overdub: None,
                captured: true,
                step: false,
                slot: false,
            };
            c.add_recorded(p.synth, note);
        }
    };
    j.edit("capture_midi, no notes", |c| c.capture_midi());
    j.edit("capture_midi", |c| {
        play(c);
        c.capture_midi()
    });
    j.edit("capture_midi_to_slot", |c| {
        play(c);
        c.capture_midi_to_slot(p.synth, 2)
    });
    j.edit("overdub_clip, end_clip_overdub", |c| {
        c.overdub_clip(p.synth, 0).unwrap();
        c.end_clip_overdub();
    });
    j.edit("toggle_clip_overdub", |c| {
        [
            c.toggle_clip_overdub(p.synth, 0),
            c.toggle_clip_overdub(p.synth, 0),
        ]
    });
    j.edit("set_overdub", |c| {
        c.set_overdub(true);
        c.set_overdub(false);
    });
    j.edit("record_cell", |c| {
        c.record_cell(p.synth, 2, crate::controller::RecordLength::Bars(1))
    });
    j.edit("record_slot, audio clip in it", |c| {
        c.record_slot(p.audio, 0)
    });
    j.edit("record_line, slot of a scene that is gone", |c| {
        c.record_line(p.synth, 99, None)
    });
    j.edit("set_arrangement_record", |c| {
        [
            c.set_arrangement_record(true),
            c.set_arrangement_record(false),
        ]
    });
}
