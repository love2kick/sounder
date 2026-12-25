//! The pictures of `docs/user-guide.md`, in the order of its sections.

mod editors;
mod song;
mod sound;
mod window;

use egui::{Align2, FontId, LayerId, Order, vec2};

use super::features::wide;
use super::*;

/// All pictures of the guide.
pub(super) fn all() -> impl Iterator<Item = &'static Picture> {
    [
        window::PICTURES,
        song::PICTURES,
        editors::PICTURES,
        sound::PICTURES,
    ]
    .into_iter()
    .flatten()
}

/// The size of a picture of a view that the guide shows large.
const VIEW: (f32, f32) = (1130.0, 640.0);

/// The browser and the detail area are closed, and the info view shows.
fn with_info(settings: &mut Settings) {
    wide(settings);
    settings.show_info = true;
}

/// Hold the pointer still at `at` until the hint of the control shows.
fn point_at(harness: &mut Window, at: Pos2, seconds: f32) {
    harness.input_mut().events.push(Event::PointerMoved(at));
    live(harness, seconds);
}

/// Drag from `from` to `to` and keep the button pressed: the picture shows the drag.
fn hold_drag(harness: &mut Window, from: Pos2, to: Pos2, modifiers: Modifiers) {
    let mut events = ui_driver::drag_events(from, to, modifiers);
    events.truncate(events.len() - 2);
    play(harness, events);
    live(harness, 0.2);
}

/// Open the menu at `at` with the right button and click through `path`.
fn open_menu(harness: &mut Window, at: Pos2, path: &[&str]) {
    right_click(harness, at);
    live(harness, 0.2);
    for label in path {
        pick(harness, label);
    }
}

/// Click the item `label` of the menu or the window that opened last. The sign of a
/// sub-menu and the keys after the name do not count.
fn pick(harness: &mut Window, label: &str) {
    let rect = item(harness, label);
    click_at(harness, rect.center(), Modifiers::NONE);
    live(harness, 0.3);
}

/// The last control with the name `label`: an open menu comes after the views.
fn item(harness: &Window, label: &str) -> Rect {
    let nodes = harness.query_all_by(|node| {
        let text = node.label().unwrap_or_default();
        text == label || text.starts_with(&format!("{label} "))
    });
    let last = nodes.map(|node| node.rect()).next_back();
    last.unwrap_or_else(|| panic!("no item {label}: {:?}", names_in(harness, popups(harness))))
}

/// The texts in `area`: a help for a step that finds no control.
fn names_in(harness: &Window, area: Rect) -> Vec<String> {
    let texts = texts_in(harness, area).into_iter();
    texts.map(|(text, _)| text).collect()
}

/// The area of all open menus, chooser windows and hints.
fn popups(harness: &Window) -> Rect {
    let area = harness.ctx.memory(|memory| {
        let layers = memory.areas().visible_layer_ids().into_iter();
        let menus = layers.filter(|layer| layer.order == Order::Foreground);
        let rects = menus.filter_map(|layer| memory.area_rect(layer.id));
        rects.filter(|rect| rect.is_positive()).reduce(Rect::union)
    });
    area.unwrap_or(Rect::ZERO)
}

/// The area around `parts` with a border.
fn around(parts: &[Rect], border: f32) -> Rect {
    let all = parts.iter().copied().reduce(Rect::union);
    all.expect("a part").expand(border)
}

/// The place of the last text that starts with `prefix`.
fn text_rect(harness: &Window, prefix: &str) -> Rect {
    let mut texts = texts_in(harness, full(harness)).into_iter();
    let found = texts.rfind(|(text, _)| text.starts_with(prefix));
    found.unwrap_or_else(|| panic!("no text {prefix}")).1
}

/// Paint the numbers 1, 2, 3… at `places`, over all parts of the window.
fn number(harness: &mut Window, places: Vec<Pos2>) {
    let paint = move |ui: &mut egui::Ui| {
        let painter = ui.ctx().layer_painter(LayerId::debug());
        for (index, &at) in places.iter().enumerate() {
            painter.circle_filled(at, 13.0, egui::Color32::from_rgb(255, 214, 64));
            let text = (index + 1).to_string();
            let font = FontId::proportional(17.0);
            painter.text(at, Align2::CENTER_CENTER, text, font, egui::Color32::BLACK);
        }
    };
    harness.ctx.on_end_pass("numbers", Arc::new(paint));
    live(harness, 0.2);
}

/// The slot of the track `name` in the row `row` of the Session view.
fn slot_of(harness: &Window, name: &str, row: usize) -> Rect {
    slot(harness, track(harness, name), row)
}

/// The cell of the scene in the row `row`: it is left of the first track.
fn scene_cell(harness: &Window, first: &str, row: usize) -> Rect {
    let cell = slot_of(harness, first, row);
    cell.translate(vec2(-cell.width() - 6.0, 0.0))
}

/// Click the timeline clip `name` of a track that is in the view.
fn click_clip(harness: &mut Window, track_name: &str, name: &str) {
    let model = controller(harness)
        .project()
        .track(track(harness, track_name));
    let clip = model.unwrap().clips.iter().find(|c| c.name == name);
    let rect = timeline_clip(harness, clip.expect("the clip").id);
    click_at(
        harness,
        rect.left_center() + vec2(10.0, 0.0),
        Modifiers::NONE,
    );
    live(harness, 0.2);
}

/// A free place in the header of a track that is in the view.
fn header_place(harness: &Window, name: &str) -> Pos2 {
    let row = harness.state().arrangement.row_rect(track(harness, name));
    let row = row.expect("the track shows");
    row.left_top() + vec2(14.0, row.height() - 8.0)
}

/// Press Space with its text, as a keyboard does.
fn press_space(harness: &mut Window) {
    let mut events = ui_driver::key_events(Key::Space, Modifiers::NONE);
    events[0].push(Event::Text(" ".into()));
    play(harness, events);
}

/// Play the scene `row` for `seconds`.
fn play_scene(harness: &mut Window, row: usize, seconds: f32) {
    controller_mut(harness).launch_scene(row).unwrap();
    live(harness, seconds);
}

/// The top part of `area` with the height `height`.
fn top(area: Rect, height: f32) -> Rect {
    area.with_max_y(area.top() + height)
}

/// Add a MIDI track with a built-in instrument and open its devices.
fn new_instrument(harness: &mut Window, kind: InstrumentKind) -> TrackId {
    use crate::controller::{InstrumentChoice, NewTrack};
    let new = NewTrack::Midi(Some(InstrumentChoice::Builtin(kind)));
    let id = controller_mut(harness).add_track(new, None).unwrap();
    live(harness, 0.3);
    let name = controller(harness)
        .project()
        .track(id)
        .unwrap()
        .name
        .clone();
    open_devices(harness, &name)
}

/// Hold a chord on the track of the keys: the panel shows it.
fn play_notes(harness: &mut Window, track: TrackId) {
    controller_mut(harness).set_keys_track(track).unwrap();
    for pitch in [57, 60, 64] {
        controller_mut(harness).play_note(pitch, 100);
    }
    live(harness, 0.8);
}
