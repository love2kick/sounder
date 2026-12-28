//! The notes of the project: ideas that a person or an agent parks, and the names of the
//! last edits before a save.
//!
//! The notes are not in [`sounder_model::Project`] and make no undo step: an undo of the
//! music must never take an idea away. The project file has them, so a change of a note
//! sets the unsaved mark (see [`ProjectNotes::revision`]), and the autosave keeps it. A
//! try of a sound goes on.

use std::time::{SystemTime, UNIX_EPOCH};

use sounder_model::{
    LastEdits, MAX_LAST_EDITS, MAX_NOTE_CHARS, MAX_NOTES, ProjectNote, TrackId, note_text,
};

use super::Controller;

/// The notes and the last edits of the open project.
#[derive(Debug, Default)]
pub(super) struct ProjectNotes {
    /// The notes in the order of their making.
    list: Vec<ProjectNote>,
    /// The names of the last edits at the last save.
    last_edits: Option<LastEdits>,
    /// Tells if there is a new undo step since the last save or open.
    new_step: bool,
    /// The highest number that a note has had: no later note gets it again.
    last_id: u32,
    /// The number of changes since the start of Sounder. It never goes back.
    revision: u64,
}

impl ProjectNotes {
    /// Take the notes of a loaded project.
    pub(super) fn load(&mut self, list: Vec<ProjectNote>, last_edits: Option<LastEdits>) {
        self.last_id = list.iter().map(|n| n.id).max().unwrap_or(0);
        self.list = list;
        self.last_edits = last_edits;
        self.new_step = false;
        self.revision += 1;
    }

    /// Tell that the project file has the last edits.
    pub(super) fn saved(&mut self) {
        self.new_step = false;
    }

    /// The number of changes, for the check for unsaved changes.
    pub(super) fn revision(&self) -> u64 {
        self.revision
    }

    /// Give the notes and the last edits for a project file.
    pub(super) fn for_file(&self) -> (Vec<ProjectNote>, Option<LastEdits>) {
        (self.list.clone(), self.last_edits.clone())
    }

    /// Put the last edits in place, and give the old ones.
    pub(super) fn replace_last_edits(&mut self, last: Option<LastEdits>) -> Option<LastEdits> {
        self.revision += 1;
        std::mem::replace(&mut self.last_edits, last)
    }

    /// Give the number of the next new note.
    fn next_id(&mut self) -> u32 {
        self.last_id = self.last_id.saturating_add(1);
        self.last_id
    }
}

/// The place of a note.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct NotePlace {
    /// The place in the song in ticks, or `None`.
    pub position: Option<f64>,
    /// The track, or `None`.
    pub track: Option<TrackId>,
}

/// Give the time now in seconds since 1970-01-01 (UTC).
fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Give a text as a note text.
///
/// # Errors
///
/// Gives a message for an empty text and for a text that is too long.
fn checked_text(text: &str) -> Result<String, String> {
    let text = note_text(text);
    if text.is_empty() {
        return Err("The note has no text.".into());
    }
    let count = text.chars().count();
    if count > MAX_NOTE_CHARS {
        return Err(format!(
            "The note has {count} characters. The limit is {MAX_NOTE_CHARS}."
        ));
    }
    Ok(text)
}

impl Controller {
    /// The notes: the open ones first, then the done ones, each in the order of their making.
    pub fn notes(&self) -> Vec<&ProjectNote> {
        let part = |done: bool| self.notes.list.iter().filter(move |n| n.done == done);
        part(false).chain(part(true)).collect()
    }

    /// The number of open notes.
    pub fn open_notes(&self) -> usize {
        self.notes.list.iter().filter(|n| !n.done).count()
    }

    /// Give "1 open note" or "3 open notes", or `None` without an open note.
    pub fn open_notes_text(&self) -> Option<String> {
        match self.open_notes() {
            0 => None,
            1 => Some("1 open note".to_owned()),
            count => Some(format!("{count} open notes")),
        }
    }

    /// The names of the last edits at the last save, or `None`.
    pub fn last_edits(&self) -> Option<&LastEdits> {
        self.notes.last_edits.as_ref()
    }

    /// The place of a note that a person writes now: the position that plays, else
    /// `stopped`, and the track. The grid has no place in the song.
    pub fn note_place(&self, stopped: Option<f64>, track: Option<TrackId>) -> NotePlace {
        let position = if self.is_grid_playing() {
            None
        } else if self.settings.playing {
            Some(self.settings.position)
        } else {
            stopped
        };
        // The new track of a try can go away, and a later track gets its number.
        let track = track.filter(|id| self.saved_project().track(*id).is_some());
        NotePlace {
            position: position
                .filter(|p| p.is_finite())
                .map(|p| p.max(0.0).round()),
            track,
        }
    }

    /// The place of a note. A track that is gone is not in it.
    pub fn place_of_note(&self, note: &ProjectNote) -> NotePlace {
        NotePlace {
            position: note.position,
            track: (note.track).filter(|id| self.saved_project().track(*id).is_some()),
        }
    }

    /// Give the place for people, for example "bar 33 · Bass", or an empty text. With
    /// `number`, the track has its number: "bar 33 · 5 Bass".
    pub fn note_place_text(&self, place: NotePlace, number: bool) -> String {
        let bar = place.position.map(|p| format!("bar {}", self.tick_bar(p)));
        let track = place.track.and_then(|id| self.saved_project().track(id));
        let track = track.map(|t| match number {
            true => format!("{} {}", t.id, t.name),
            false => t.name.clone(),
        });
        let parts: Vec<String> = bar.into_iter().chain(track).collect();
        parts.join(" · ")
    }

    /// Add a note. In a tool call of an agent it gets the mark of an agent. Give its number.
    ///
    /// # Errors
    ///
    /// Gives a message for an empty text, a text that is too long, a track that does not
    /// exist and a full list.
    pub fn add_note(&mut self, text: &str, place: NotePlace) -> Result<u32, String> {
        let text = checked_text(text)?;
        if let Some(id) = place.track
            && self.saved_project().track(id).is_none()
        {
            return Err(format!("Track {id} does not exist."));
        }
        self.check_note_room(1)?;
        let id = self.notes.next_id();
        self.notes.list.push(ProjectNote {
            id,
            text,
            done: false,
            position: place.position,
            track: place.track,
            time: now_seconds(),
            by_agent: self.agents.is_editing(),
        });
        self.notes.revision += 1;
        Ok(id)
    }

    /// Tell if the list has room for `count` more notes.
    fn check_note_room(&self, count: usize) -> Result<(), String> {
        if self.notes.list.len() + count > MAX_NOTES {
            return Err(format!(
                "The project has {} notes. Delete some of them first.",
                self.notes.list.len()
            ));
        }
        Ok(())
    }

    /// Find a note by its number.
    fn note_index(&self, id: u32) -> Result<usize, String> {
        let index = self.notes.list.iter().position(|n| n.id == id);
        index.ok_or_else(|| format!("There is no note {id}."))
    }

    /// Set a note to done or open.
    ///
    /// # Errors
    ///
    /// Gives a message if there is no such note.
    pub fn set_note_done(&mut self, id: u32, done: bool) -> Result<(), String> {
        let index = self.note_index(id)?;
        self.notes.list[index].done = done;
        self.notes.revision += 1;
        Ok(())
    }

    /// Change the text of a note.
    ///
    /// # Errors
    ///
    /// Gives a message if there is no such note, and for an empty or too long text.
    pub fn set_note_text(&mut self, id: u32, text: &str) -> Result<(), String> {
        let index = self.note_index(id)?;
        self.notes.list[index].text = checked_text(text)?;
        self.notes.revision += 1;
        Ok(())
    }

    /// Remove a note, and give it for [`Controller::restore_notes`].
    ///
    /// # Errors
    ///
    /// Gives a message if there is no such note. An agent cannot remove an open note of a
    /// person: no undo step brings it back.
    pub fn remove_note(&mut self, id: u32) -> Result<ProjectNote, String> {
        let index = self.note_index(id)?;
        let note = &self.notes.list[index];
        if self.agents.is_editing() && !note.by_agent && !note.done {
            return Err(format!(
                "Note {id} of the person is open. Set it to done, or ask the person."
            ));
        }
        self.notes.revision += 1;
        Ok(self.notes.list.remove(index))
    }

    /// Remove the done notes, and give them for [`Controller::restore_notes`].
    pub fn remove_done_notes(&mut self) -> Vec<ProjectNote> {
        let (done, open) = std::mem::take(&mut self.notes.list)
            .into_iter()
            .partition(|n| n.done);
        self.notes.list = open;
        self.notes.revision += 1;
        done
    }

    /// Put removed notes back at their old places in the list.
    ///
    /// # Errors
    ///
    /// Gives a message if the list has no room for them.
    pub fn restore_notes(&mut self, notes: Vec<ProjectNote>) -> Result<(), String> {
        self.check_note_room(notes.len())?;
        self.notes.list.extend(notes);
        self.notes.list.sort_by_key(|n| n.id);
        self.notes.revision += 1;
        Ok(())
    }

    /// Go to the place of a note: with the transport stopped, the play position goes to
    /// the bar. Give the place with the start of the bar.
    ///
    /// # Errors
    ///
    /// Gives a message if there is no such note.
    pub fn go_to_note(&mut self, id: u32) -> Result<NotePlace, String> {
        let index = self.note_index(id)?;
        let mut place = self.place_of_note(&self.notes.list[index]);
        let map = self.tempo_timeline_48k();
        place.position = place.position.map(|p| map.bar_tick(map.position(p).bar));
        if let Some(position) = place.position
            && !self.wants_play()
            && self.count_in_beats() == 0
        {
            self.locate(position);
        }
        Ok(place)
    }

    /// The names of the last undo steps for a save now, the newest first. Without a new
    /// step since the last save, its names and its time stay.
    pub(super) fn last_edits_now(&self) -> Option<LastEdits> {
        let labels: Vec<&str> = self.history.undo_labels().collect();
        let names = labels.iter().rev().take(MAX_LAST_EDITS);
        let names: Vec<String> = names.map(|name| (*name).to_owned()).collect();
        let old = self.notes.last_edits.as_ref();
        let same = !self.notes.new_step && old.is_some_and(|old| old.names == names);
        if names.is_empty() || same {
            return old.cloned();
        }
        Some(LastEdits {
            time: now_seconds(),
            names,
        })
    }

    /// Follow a new undo step. A note loses its track if no undo brings the track back: a
    /// new track can get its number.
    pub(super) fn notes_after_step(&mut self) {
        self.notes.new_step = true;
        let lost = |id: TrackId| {
            self.project.track(id).is_none()
                && !self.history.states().any(|p| p.track(id).is_some())
        };
        let tracks = self.notes.list.iter().filter_map(|n| n.track);
        let gone: Vec<TrackId> = tracks.filter(|id| lost(*id)).collect();
        self.forget_note_tracks(&gone);
    }

    /// Take the tracks `gone` out of the notes.
    pub(super) fn forget_note_tracks(&mut self, gone: &[TrackId]) {
        for note in &mut self.notes.list {
            if note.track.is_some_and(|id| gone.contains(&id)) {
                note.track = None;
                self.notes.revision += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::{NewTrack, Place, TryRequest, TrySound, TryView, offline_controller};

    fn texts(c: &Controller) -> Vec<String> {
        c.notes().iter().map(|n| n.text.clone()).collect()
    }

    /// Acceptance test 4: an undo and a new edit keep all notes.
    #[test]
    fn an_undo_and_a_new_edit_keep_the_notes() {
        let mut c = offline_controller();
        c.add_track(NewTrack::Midi(None), None).unwrap();
        c.set_tempo(100.0);
        c.add_note("one", NotePlace::default()).unwrap();
        c.set_tempo(110.0);
        let depth = c.history_depth();
        c.add_note("two", NotePlace::default()).unwrap();
        c.set_note_done(1, true).unwrap();
        c.set_note_text(2, "two\nand more").unwrap();
        assert_eq!(c.history_depth(), depth, "a note is no undo step");
        c.undo().unwrap();
        c.undo().unwrap();
        c.set_tempo(90.0);
        assert_eq!(
            texts(&c),
            ["two and more", "one"],
            "the open notes come first"
        );
        c.stop_autosave();
    }

    #[test]
    fn the_list_has_a_limit_and_refuses_an_empty_text() {
        let mut c = offline_controller();
        for text in ["", " \n\t "] {
            assert!(c.add_note(text, NotePlace::default()).is_err());
        }
        let long = "я".repeat(MAX_NOTE_CHARS);
        c.add_note(&long, NotePlace::default()).unwrap();
        assert!(
            c.add_note(&format!("{long}я"), NotePlace::default())
                .is_err()
        );
        assert!(c.set_note_text(1, " ").is_err());
        for n in 1..MAX_NOTES {
            c.add_note(&format!("idea {n}"), NotePlace::default())
                .unwrap();
        }
        let full = c.add_note("more", NotePlace::default()).unwrap_err();
        assert_eq!(
            full,
            "The project has 200 notes. Delete some of them first."
        );
        c.set_note_done(3, true).unwrap();
        let removed = c.remove_done_notes();
        assert_eq!(removed.len(), 1);
        // No later note gets the number of a removed one, and "Undo" puts it back.
        c.restore_notes(removed.clone()).unwrap();
        assert_eq!(c.notes().last().unwrap().id, 3);
        c.remove_note(3).unwrap();
        assert_eq!(c.add_note("new", NotePlace::default()), Ok(201));
        assert!(c.restore_notes(removed).is_err(), "the list is full");
        c.stop_autosave();
    }

    #[test]
    fn a_note_keeps_its_bar_without_its_track() {
        let mut c = offline_controller();
        let track = c.add_track(NewTrack::Midi(None), None).unwrap();
        let place = NotePlace {
            position: Some(3840.0 * 4.0 + 500.0),
            track: Some(track),
        };
        let id = c.add_note("bass", place).unwrap();
        assert_eq!(c.go_to_note(id).unwrap().position, Some(3840.0 * 4.0));
        c.remove_track(track).unwrap();
        assert_eq!(
            c.note_place_text(c.place_of_note(c.notes()[0]), false),
            "bar 5"
        );
        c.undo().unwrap();
        assert_eq!(c.place_of_note(c.notes()[0]).track, Some(track));
        // No undo brings the track back after these two steps: a new track with its
        // number is another track.
        c.undo().unwrap();
        c.set_tempo(99.0);
        assert_eq!(c.notes()[0].track, None);
        assert_eq!(texts(&c), ["bass"]);
        c.stop_autosave();
    }

    /// A note ends no try, and a try leaves nothing in the notes.
    #[test]
    fn a_note_during_a_try_does_not_end_it() {
        let mut c = offline_controller();
        c.try_sound(TryRequest {
            sound: TrySound::Default,
            name: "Default MIDI track".into(),
            place: Place::NewTrack,
            view: TryView::Window,
            chord: false,
        })
        .unwrap();
        let tried = c.project().tracks()[0].id;
        let place = c.note_place(Some(0.0), Some(tried));
        assert_eq!(place.track, None, "the track of a try can go away");
        c.add_note("this one is nice", place).unwrap();
        assert!(c.trying().is_some());
        c.drop_try();
        assert_eq!(texts(&c), ["this one is nice"]);
        assert_eq!(c.history_depth(), 0);
        c.stop_autosave();
    }

    #[test]
    fn an_agent_cannot_remove_an_open_note_of_the_person() {
        let mut c = offline_controller();
        c.add_note("mine", NotePlace::default()).unwrap();
        c.agents.set_editing(true);
        let own = c.add_note("found", NotePlace::default()).unwrap();
        assert!(c.notes()[1].by_agent && !c.notes()[0].by_agent);
        assert!(c.remove_note(1).is_err());
        c.remove_note(own).unwrap();
        c.set_note_done(1, true).unwrap();
        c.remove_note(1).unwrap();
        assert!(c.notes().is_empty());
        c.stop_autosave();
    }
}
