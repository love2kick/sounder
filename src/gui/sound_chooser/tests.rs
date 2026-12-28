use std::path::PathBuf;

use sounder_engine::TrackId;

use super::*;
use crate::browser::{ScanInput, scan};
use crate::controller::NewTrack;
use crate::presets;

fn catalog() -> Catalog {
    scan(&ScanInput {
        factory_presets: presets::factory_root(),
        demo: crate::demo::find_dir(),
        ..ScanInput::default()
    })
}

/// Make the window for `goal` with the last used items `recent`.
fn chooser(goal: SoundGoal, default: Option<&str>, recent: &[&str]) -> Open {
    let mut chooser = SoundChooser::default();
    chooser.open(goal, None);
    let mut open = chooser.open.unwrap();
    let key = ListsKey {
        generation: 1,
        default_track: default.map(PathBuf::from),
        recent: recent.iter().map(|key| (*key).to_owned()).collect(),
    };
    open.make_sounds(&catalog(), &key);
    open.key = Some(key);
    open.make_rows();
    open
}

fn texts(open: &Open) -> Vec<&str> {
    let text = |row| match row {
        &Row::Heading(text) => text,
        Row::Sound(_, text) => text.as_str(),
    };
    open.rows.iter().map(text).collect()
}

#[test]
fn usual_has_the_default_the_last_used_and_each_instrument() {
    let recent = ["effect:reverb", "instrument:sampler"];
    let open = chooser(SoundGoal::Add(None), None, &recent);
    let rows = texts(&open);
    assert_eq!(rows[..2], ["Default", "Default: Synth"]);
    // An effect is no sound for a track.
    assert_eq!(rows[2..4], ["Last used", "Sampler"]);
    assert_eq!(rows[4..6], ["Instruments", "Synth"]);
    assert_eq!(rows.last(), Some(&"No instrument"));
    assert!(!rows.contains(&"Plugin"), "it needs a plugin");
    let open = chooser(
        SoundGoal::Add(None),
        Some("/x/Hyper lead.soundertrack"),
        &[],
    );
    let rows = texts(&open);
    assert_eq!(
        rows[1..3],
        ["Default: Hyper lead", "Use the factory default again"]
    );
    // To replace an instrument, only sounds for a track that exists.
    let open = chooser(SoundGoal::Replace(TrackId(1)), None, &[]);
    assert_eq!(texts(&open)[0], "Instruments");
    assert!(!texts(&open).contains(&"No instrument"));
    assert!(!open.pages.contains(&"Tracks".to_owned()));
}

#[test]
fn the_parts_are_the_tracks_the_kits_and_each_instrument() {
    let mut open = chooser(SoundGoal::Add(None), None, &[]);
    assert_eq!(open.pages[..4], ["Usual", "Tracks", "Drum kits", "Synth"]);
    open.go_to(1);
    assert!(texts(&open).contains(&"Acid bass"));
    open.go_to(3);
    assert_eq!(texts(&open)[0], "Default sound");
    assert!(texts(&open).len() > 5, "the presets of the synth");
}

#[test]
fn the_search_finds_the_instrument_with_a_tag() {
    let mut open = chooser(SoundGoal::Add(None), None, &[]);
    open.type_text("drum machine");
    assert_eq!(texts(&open)[0], "Drum machine");
    open.go_to(0);
    open.type_text("synth pad");
    let sound = open.selected_sound().unwrap();
    assert_eq!(sound.part, "Synth");
    let named = sound.name.to_lowercase().contains("pad");
    assert!(named || sound.tags.iter().any(|t| t.starts_with("pad")));
    open.go_to(0);
    open.type_text("xyzzy");
    assert!(open.rows.is_empty());
    assert!(open.selected_sound().is_none());
}

/// A sound that does not load keeps the window open with its message.
#[test]
fn a_failed_sound_gives_its_message_in_the_window() {
    let ctx = Context::default();
    let mut chooser = SoundChooser::default();
    assert!(!chooser.refuse("The plugin does not load."));
    chooser.open(SoundGoal::Add(None), None);
    assert!(!chooser.refuse("Another action failed."), "no choice yet");
    chooser.open.as_mut().unwrap().chosen = Some(Chosen::Runs);
    assert!(chooser.refuse("The plugin does not load."));
    chooser.take_keys(&ctx);
    let error = chooser.open.as_ref().unwrap().error.as_deref();
    assert_eq!(error, Some("The plugin does not load."));
    // Without a message, the window closes after the action.
    chooser.open.as_mut().unwrap().chosen = Some(Chosen::Runs);
    chooser.take_keys(&ctx);
    assert!(!chooser.is_open());
}

#[test]
fn the_title_names_the_place() {
    let mut c = crate::controller::offline_controller();
    let a = c.add_track(NewTrack::Audio, None).unwrap();
    c.rename_track(a, "Bass").unwrap();
    let title = |c: &Controller, goal: SoundGoal| goal.title(c);
    let add = SoundGoal::Add(Some(a));
    assert_eq!(title(&c, add), format!("Add instrument · after {a} Bass"));
    let group = c.group_tracks(&[a]).unwrap();
    c.rename_track(group, "Bus").unwrap();
    let after = format!("Add instrument · after {a} Bass · in Bus");
    assert_eq!(title(&c, add), after);
    let add = SoundGoal::Add(Some(group));
    assert_eq!(title(&c, add), "Add instrument · in Bus");
    // A solo of the group plays the new track in it.
    use sounder_engine::ChannelParam;
    use sounder_model::ChannelTarget;
    c.set_channel(ChannelTarget::Track(group), ChannelParam::Solo(true))
        .unwrap();
    assert!(add.notes(&c).is_empty());
    assert_eq!(SoundGoal::Add(None).notes(&c).len(), 1);
}
