//! The tool of the text notes of the project.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sounder_engine::TrackId;
use sounder_model::MAX_BARS;

use crate::controller::{Controller, NotePlace};

/// What `notes` does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum NotesAction {
    /// Show the notes.
    List,
    /// Add a note.
    Add,
    /// Set a note to done.
    Done,
    /// Remove a note.
    Remove,
}

/// The input of `notes`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NotesArgs {
    /// `list`, `add`, `done` or `remove`.
    pub action: NotesAction,
    /// For `add`: the text, at most 500 characters. Line breaks become spaces.
    pub text: Option<String>,
    /// For `add`: the bar of the song that the note is about, from 1.
    pub bar: Option<u64>,
    /// For `add`: the track that the note is about.
    pub track: Option<u32>,
    /// For `done` and `remove`: the number of the note.
    pub note: Option<u32>,
}

/// Show or change the text notes of the project.
pub(in crate::mcp) fn text_notes(c: &mut Controller, args: &NotesArgs) -> Result<Value, String> {
    let number = || args.note.ok_or("Give `note`: the number of the note.");
    let mut added = None;
    let mut summary = String::new();
    match args.action {
        NotesAction::List => {}
        NotesAction::Add => {
            let text = args.text.as_deref().ok_or("Give `text`.")?;
            if args.bar.is_some_and(|bar| !(1..=MAX_BARS).contains(&bar)) {
                return Err(format!("`bar` must be from 1 to {MAX_BARS}."));
            }
            let position = args.bar.map(|bar| c.tempo_timeline_48k().bar_tick(bar));
            let place = NotePlace {
                position,
                track: args.track.map(TrackId),
            };
            let id = c.add_note(text, place)?;
            added = Some(id);
            summary = format!("Note {id} added. ");
        }
        NotesAction::Done => {
            let id = number()?;
            c.set_note_done(id, true)?;
            summary = format!("Note {id} is done. ");
        }
        NotesAction::Remove => {
            let id = number()?;
            c.remove_note(id)?;
            summary = format!("Note {id} removed. ");
        }
    }
    let notes = c.notes();
    let items: Vec<Value> = notes
        .iter()
        .map(|note| {
            let place = c.place_of_note(note);
            json!({
                "note": note.id,
                "text": note.text,
                "done": note.done,
                "bar": place.position.map(|p| c.tick_bar(p)),
                "track": place.track.map(|id| id.0),
                "by_agent": note.by_agent,
            })
        })
        .collect();
    let (open, all) = (c.open_notes(), items.len());
    summary.push_str(&format!("{open} open of {all} notes."));
    let last = c.last_edits().map(|last| &last.names);
    Ok(json!({ "summary": summary, "items": items, "added": added, "last_edits": last }))
}
