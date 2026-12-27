//! The text field that renames a track in the place of its name.
//!
//! A double-click on the name in a header opens the field, in all views. Enter
//! and a click outside keep the new name, and Esc leaves the old one. The field
//! draws over the header and takes no room in it, so no control moves.

use eframe::egui::{
    Align2, Context, FontId, Id, Key, Modifiers, Rect, Response, TextEdit, Ui, UiBuilder,
    text::{CCursor, CCursorRange},
    text_edit::TextEditState,
    vec2,
};
use sounder_model::{Project, TrackId, TrackModel};

use super::actions::{Action, TrackAction};
use super::info::Hint;

/// The open field.
#[derive(Clone)]
struct Edit {
    /// The header with the field: one track has a name in more than one place.
    place: Id,
    track: TrackId,
    text: String,
    /// Tells if the field was in this frame.
    shown: bool,
}

fn state_id() -> Id {
    Id::unique("track name edit")
}

fn field_id() -> Id {
    Id::unique("track name field")
}

fn load(ctx: &Context) -> Option<Edit> {
    ctx.data(|data| data.get_temp(state_id()))
}

fn store(ctx: &Context, edit: Edit) {
    ctx.data_mut(|data| data.insert_temp(state_id(), edit));
}

/// Tell if the field is open.
pub fn is_open(ctx: &Context) -> bool {
    load(ctx).is_some()
}

/// Close the field and leave the old name.
pub fn close(ctx: &Context) {
    ctx.data_mut(|data| data.remove::<Edit>(state_id()));
    ctx.memory_mut(|memory| memory.surrender_focus(field_id()));
}

/// Let Esc close the field, before another part of the window gets the key.
pub fn take_escape(ctx: &Context) {
    if is_open(ctx) && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        close(ctx);
    }
}

/// Let a double-click of `header` on the line `rect` with the name open the field
/// for `track`, and show the open field there. `salt` is one name for each header.
/// Call it after the other parts of the line: the field is on top of them.
pub fn show(
    ui: &Ui,
    header: &Response,
    (salt, rect): (impl eframe::egui::AsIdSalt, Rect),
    track: &TrackModel,
    font: FontId,
    actions: &mut Vec<Action>,
) {
    let ctx = ui.ctx();
    let place = Id::unique((salt, track.id));
    let on_name = |ui: &Ui| {
        let at = ui.input(|i| i.pointer.interact_pos());
        at.is_some_and(|at| rect.contains(at))
    };
    if header.double_clicked() && on_name(ui) {
        open(ctx, place, track);
        return;
    }
    let Some(mut edit) = load(ctx).filter(|e| e.place == place && e.track == track.id) else {
        return;
    };
    // Its own Ui: a child would change the IDs of the controls after it, and the
    // click that closes the field would not reach them.
    let builder = UiBuilder::new()
        .layer_id(ui.layer_id())
        .max_rect(rect)
        .style(ui.style().clone());
    let mut own = Ui::new(ctx.clone(), Id::unique("track name area"), builder);
    own.set_clip_rect(ui.clip_rect());
    let field = TextEdit::singleline(&mut edit.text)
        .id(field_id())
        .font(font)
        .margin(vec2(2.0, 0.0))
        .align(Align2::LEFT_CENTER)
        .desired_width(rect.width())
        .min_size(rect.size())
        // Tab keeps the name. It does not go to another control.
        .lock_focus(true);
    let response = own
        .put(rect, field)
        .hint("The new name of the track. Enter keeps it, Esc leaves the old name");
    // The views get the keys after the headers: Enter starts no clip.
    let taken = own.input_mut(|i| {
        let enter = i.consume_key(Modifiers::NONE, Key::Enter);
        i.consume_key(Modifiers::NONE, Key::Tab) || enter
    });
    if taken || response.lost_focus() {
        close(ctx);
        keep(edit, track, actions);
    } else {
        edit.shown = true;
        store(ctx, edit);
    }
}

/// Keep the text of a field that is no longer in the window: its header scrolled
/// away, or another view is open. Call it one time in each frame, after the views.
pub fn keep_lost(ctx: &Context, project: &Project, actions: &mut Vec<Action>) {
    let Some(mut edit) = load(ctx) else {
        return;
    };
    if edit.shown {
        edit.shown = false;
        store(ctx, edit);
        return;
    }
    close(ctx);
    if let Some(track) = project.track(edit.track) {
        keep(edit, track, actions);
    }
}

/// Open the field for `track` with its full name selected.
fn open(ctx: &Context, place: Id, track: &TrackModel) {
    let mut state = TextEditState::default();
    let end = CCursor::new(track.name.chars().count());
    let all = CCursorRange::two(CCursor::new(0), end);
    state.cursor.set_char_range(Some(all));
    state.store(ctx, field_id());
    ctx.memory_mut(|memory| memory.request_focus(field_id()));
    let edit = Edit {
        place,
        track: track.id,
        text: track.name.clone(),
        shown: true,
    };
    store(ctx, edit);
    ctx.request_repaint();
}

/// Rename `track`, if the text is a new name. An empty text leaves the old name.
fn keep(edit: Edit, track: &TrackModel, actions: &mut Vec<Action>) {
    let name = edit.text.trim();
    if !name.is_empty() && name != track.name {
        // Before the other actions of the frame: the click that closed the field
        // can delete the track.
        actions.insert(
            0,
            Action::Track(TrackAction::Rename(edit.track, name.to_owned())),
        );
    }
}
