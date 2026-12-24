//! The small search window that "Add automation" and "Add instrument" share.
//!
//! The window has a title, a search field that always has the keyboard, a list
//! of parts at the left, a list of results at the right, and note lines. It
//! takes all keys and clicks while it is open, so a letter plays no note and
//! Space does not start the song. It draws only the visible rows.

use eframe::egui::{
    self, Align2, Color32, Context, Event, Id, Key, Modifiers, Order, Rect, Response, Role,
    ScrollArea, Sense, TextEdit, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};

use super::label_font;
use super::mixer::cut_text;
use super::theme::Palette;

/// The size of the window with its frame, in points.
pub const SIZE: Vec2 = vec2(460.0, 360.0);

/// The smallest distance of the window from the edges of the program window.
const EDGE: f32 = 8.0;

/// The height of a row in points.
pub const ROW: f32 = 22.0;

/// The width of the list of the parts in points.
const PARTS: f32 = 124.0;

/// The keys of one frame that the window took.
#[derive(Debug, Clone, Copy, Default)]
pub struct Keys {
    /// The rows to go down, negative to go up.
    pub step: isize,
    /// The parts to go down, negative to go up.
    pub page: isize,
    /// Enter was pressed.
    pub enter: bool,
    /// Escape was pressed.
    pub escape: bool,
}

impl Keys {
    /// Take the keys of the open window before the views read them. `search` is
    /// the ID of its search field. Give the keys, and the text that a person
    /// typed while the field had no focus.
    pub fn take(ctx: &Context, search: Id) -> (Self, String) {
        let keys = ctx.input_mut(|input| {
            let mut count = |key| input.count_and_consume_key(Modifiers::NONE, key) as isize;
            let step = count(Key::ArrowDown) - count(Key::ArrowUp);
            let (enter, escape) = (count(Key::Enter) > 0, count(Key::Escape) > 0);
            let back = input.count_and_consume_key(Modifiers::SHIFT, Key::Tab) as isize;
            let next = input.count_and_consume_key(Modifiers::NONE, Key::Tab) as isize;
            Self {
                step,
                page: next - back,
                enter,
                escape,
            }
        });
        let mut typed = String::new();
        if !ctx.memory(|memory| memory.has_focus(search)) {
            // The search field shows for the first time in this frame, or a click took
            // its focus: its text comes from here, and no view gets a key.
            ctx.input_mut(|input| {
                input.events.retain(|event| match event {
                    Event::Text(text) => {
                        typed.push_str(text);
                        false
                    }
                    Event::Key { pressed, .. } => !pressed,
                    _ => true,
                });
            });
        }
        (keys, typed)
    }
}

/// Show the window `id` beside `anchor` with `contents`. Give the result of
/// `contents`, and tell if a click outside closes the window.
pub fn window<R>(
    ctx: &Context,
    id: Id,
    anchor: Option<Rect>,
    contents: impl FnOnce(&mut Ui) -> R,
) -> (R, bool) {
    let rect = place(anchor, ctx.content_rect().shrink(EDGE));
    let area = egui::Area::new(id)
        .order(Order::Foreground)
        .kind(egui::UiKind::Modal)
        .fixed_pos(rect.min);
    let shown = egui::Modal::new(id)
        .area(area)
        .backdrop_color(Color32::TRANSPARENT)
        .show(ctx, |ui| {
            let frame = egui::Frame::popup(ui.style()).total_margin().sum();
            ui.set_min_size(rect.size() - frame);
            ui.set_max_size(rect.size() - frame);
            contents(ui)
        });
    let outside = &shown.backdrop_response;
    let closes = outside.clicked() || outside.secondary_clicked() || outside.drag_stopped();
    (shown.inner, closes)
}

/// Give the rectangle of the window in `window`: right of `anchor` with the same
/// top if it has room, else moved into the window. A small window makes it smaller.
fn place(anchor: Option<Rect>, window: Rect) -> Rect {
    let size = SIZE.min(window.size());
    let min = match anchor {
        Some(anchor) => pos2(anchor.right() + 4.0, anchor.top()),
        None => pos2(window.center().x - size.x / 2.0, window.top() + 52.0),
    };
    Rect::from_min_size(min.clamp(window.min, window.max - size), size)
}

/// The places in the window.
#[derive(Debug, Clone, Copy)]
pub struct Places {
    /// The search field.
    pub search: Rect,
    /// The list of the parts.
    pub parts: Rect,
    /// The list of the results.
    pub list: Rect,
}

/// Show the title, the notes (a text with its color, over the last line) and
/// the last line with the keys. Give the places of the other parts.
pub fn frame(ui: &mut Ui, title: &str, notes: &[(&str, Color32)], keys: &str) -> Places {
    let area = ui.max_rect();
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let top = Rect::from_min_size(area.min, vec2(area.width(), 20.0));
    let look = (
        egui::TextStyle::Body.resolve(ui.style()),
        ui.visuals().strong_text_color(),
    );
    cut_text(ui, top, title, look, Align2::LEFT_CENTER);
    let search = Rect::from_min_size(top.left_bottom() + vec2(0.0, 4.0), vec2(area.width(), 26.0));

    let font = label_font(ui.style());
    let line = Rect::from_min_max(pos2(area.left(), area.bottom() - 18.0), area.max);
    let look = (font.clone(), ui.visuals().text_color());
    cut_text(ui, line, keys, look, Align2::LEFT_CENTER);
    let mut bottom = line.top() - 4.0;
    for (note, color) in notes.iter().rev() {
        let galley = ui
            .painter()
            .layout((*note).to_owned(), font.clone(), *color, area.width());
        bottom -= galley.size().y + 4.0;
        let place = Rect::from_min_size(pos2(area.left(), bottom), galley.size());
        let response = ui.interact(place, ui.scope_id().with(note), Sense::hover());
        response.widget_info(|| WidgetInfo::labeled(Role::Label, true, *note));
        ui.painter().galley(place.min, galley, *color);
    }

    let line = ui.visuals().widgets.noninteractive.bg_stroke;
    let body = Rect::from_min_max(
        pos2(area.left(), search.bottom() + 6.0),
        pos2(area.right(), bottom),
    );
    ui.painter().hline(area.x_range(), body.top() - 2.0, line);
    ui.painter()
        .hline(area.x_range(), body.bottom() + 1.0, line);
    ui.painter()
        .vline(body.left() + PARTS + 3.0, body.y_range(), line);
    Places {
        search,
        parts: body.with_max_x(body.left() + PARTS),
        list: body.with_min_x(body.left() + PARTS + 7.0),
    }
}

/// Show the search field `id` with the text `query` in `rect`. It always has
/// the keyboard. Tell if the text changed.
pub fn search(ui: &mut Ui, rect: Rect, id: Id, query: &mut String, hint: &str) -> bool {
    let response = search_field(ui, rect, id, query, hint);
    if !response.has_focus() {
        response.request_focus();
        // The text of the frame before is in the field: go on after it.
        if let Some(mut state) = TextEdit::load_state(ui.ctx(), response.id) {
            let end = egui::text::CCursor::new(query.chars().count());
            let range = egui::text::CCursorRange::one(end);
            state.cursor.set_char_range(Some(range));
            state.store(ui.ctx(), response.id);
        }
    }
    response.changed()
}

/// Show the search field like [`search`], but leave the keyboard where it is.
pub fn search_field(ui: &mut Ui, rect: Rect, id: Id, query: &mut String, hint: &str) -> Response {
    let field = TextEdit::singleline(query)
        .id(id)
        .hint_text(hint)
        .lock_focus(true)
        .align(Align2::LEFT_CENTER);
    ui.put(rect, field)
}

/// Give the lower-case words of a search text.
pub fn words(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

/// Give the rank of a result with the name `name` for the lower-case search
/// `words`, or `None` if a word is not in it. A low rank comes first: the full
/// name, then a start of a word of the name or the full name of its part, then
/// a start of a word of the part or of `others`, then the middle of a word.
pub fn rank(words: &[String], name: &str, part: &str, others: &[&str]) -> Option<u8> {
    let (name, part) = (name.to_lowercase(), part.to_lowercase());
    let others: Vec<String> = others.iter().map(|text| text.to_lowercase()).collect();
    let starts = |text: &str, word: &str| {
        text.match_indices(word)
            .any(|(at, _)| !text[..at].ends_with(char::is_alphanumeric))
    };
    let any = |test: &dyn Fn(&str) -> bool| test(&part) || others.iter().any(|text| test(text));
    let of_word = |word: &String| {
        let word = word.as_str();
        if name == word {
            Some(0)
        } else if starts(&name, word) || part == word {
            Some(1)
        } else if any(&|text| starts(text, word)) {
            Some(2)
        } else if name.contains(word) || any(&|text| text.contains(word)) {
            Some(3)
        } else {
            None
        }
    };
    words
        .iter()
        .map(of_word)
        .try_fold(0, |worst, rank| Some(worst.max(rank?)))
}

/// Show a list of `count` rows in `rect` and draw the visible ones with `row`.
/// With `follow` (the first and the last row), it scrolls to these rows.
pub fn list(
    ui: &mut Ui,
    rect: Rect,
    id_salt: &str,
    count: usize,
    follow: Option<(usize, usize)>,
    mut row: impl FnMut(&mut Ui, usize),
) {
    let body = UiBuilder::new().id_salt(id_salt).max_rect(rect);
    ui.scope_builder(body, |ui| {
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, ROW, count, |ui, range| {
                if let Some((first, last)) = follow {
                    let top = ui.max_rect().top();
                    let y = |index: usize| top + (index as f32 - range.start as f32) * ROW;
                    let place =
                        Rect::from_x_y_ranges(ui.max_rect().x_range(), y(first)..=y(last + 1));
                    let still = egui::style::ScrollAnimation::none();
                    ui.scroll_to_rect_animation(place, None, still);
                }
                range.for_each(|index| row(ui, index));
            });
    });
}

/// Show the row of the part `name` with its text `indent` points from the left.
pub fn part_row(ui: &mut Ui, name: &str, selected: bool, indent: f32) -> Response {
    let (row, response) = row_base(ui, name, selected);
    let color = if selected {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().widgets.inactive.text_color()
    };
    let look = (egui::TextStyle::Body.resolve(ui.style()), color);
    let text = row.with_min_x(row.left() + indent);
    cut_text(ui, text, name, look, Align2::LEFT_CENTER);
    response
}

/// Show the row with the heading `text`.
pub fn heading_row(ui: &mut Ui, text: &str) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
    let look = (label_font(ui.style()), ui.visuals().text_color());
    let place = rect.with_max_y(rect.bottom() - 2.0);
    cut_text(ui, place, text, look, Align2::LEFT_BOTTOM);
}

/// Take a row of the full width, and paint its background. Give its rectangle
/// and its response.
pub fn row_base(ui: &mut Ui, name: &str, selected: bool) -> (Rect, Response) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, name));
    let fill = if selected {
        ui.visuals().selection.bg_fill.gamma_multiply(0.5)
    } else if response.hovered() {
        Palette::of_ui(ui).ink(20)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 3.0, fill);
    (rect, response)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window stands beside the header, stays in the program window and
    /// gets smaller only in a window that is smaller.
    #[test]
    fn the_place_is_always_in_the_window() {
        let window = Rect::from_min_max(pos2(8.0, 8.0), pos2(1392.0, 852.0));
        let header = Rect::from_min_size(pos2(200.0, 300.0), vec2(150.0, 56.0));
        assert_eq!(
            place(Some(header), window),
            Rect::from_min_size(pos2(354.0, 300.0), SIZE)
        );
        let low = header.translate(vec2(1100.0, 540.0));
        for anchor in [None, Some(header), Some(low)] {
            let rect = place(anchor, window);
            assert_eq!(rect.size(), SIZE);
            assert!(window.contains_rect(rect), "{anchor:?}");
        }
        let small = Rect::from_min_max(pos2(8.0, 8.0), pos2(400.0, 300.0));
        assert_eq!(place(Some(low), small), small);
    }

    /// The full name first, then a start of a word, then the part and the
    /// other words, then the middle of a word.
    #[test]
    fn the_search_prefers_the_start_of_a_word_of_the_name() {
        let score =
            |query: &str, name, part, others: &[&str]| rank(&words(query), name, part, others);
        let cutoff = ["Filter 1", "brightness"];
        assert_eq!(score("mix", "Mix", "Reverb", &["amount"]), Some(0));
        assert_eq!(score("cut", "Filter 1 cutoff", "Synth", &cutoff), Some(1));
        assert_eq!(
            score("Bright", "Filter 1 cutoff", "Synth", &cutoff),
            Some(2)
        );
        assert_eq!(
            score("syn cut", "Filter 1 cutoff", "Synth", &cutoff),
            Some(2)
        );
        assert_eq!(score("toff", "Filter 1 cutoff", "Synth", &cutoff), Some(3));
        assert_eq!(
            score("cut reverb", "Filter 1 cutoff", "Synth", &cutoff),
            None
        );
        assert_eq!(score("mix", "Volume", "Mixer", &[]), Some(2));
        assert_eq!(score("reverb mix", "Mix", "Reverb", &[]), Some(1));
        assert_eq!(
            score("supernova pad", "Glass", "Supernova", &["pad"]),
            Some(2)
        );
    }
}
