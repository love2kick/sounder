//! The value bars of the mixer strips: a bar with its name and its value inside,
//! for a send and for the pan.
//!
//! A drag to the side changes the value, with Shift in fine steps. The value
//! follows the way of the pointer, so a click on the bar changes nothing. A
//! right-click opens a menu with a field for the exact value.

use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{
    Align2, Color32, CursorIcon, DragValue, FontId, Id, Popup, PopupCloseBehavior, Rect, Response,
    Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2,
};
use sounder_engine::ChannelParam;
use sounder_model::{
    AutomationOwner, AutomationTarget, ChannelModel, ChannelTarget, ReturnModel, TrackModel,
};
use sounder_ui::cell;
use sounder_ui::format::pan_text;
use sounder_ui::level::{FADER_MAX_DB, FADER_MIN_DB, fader_to_gain, gain_to_fader};
use sounder_ui::widgets::parse_pan;

use super::Context;
use super::strip::larger;
use crate::controller::LearnTarget;
use crate::gui::actions::{Action, MixerAction};
use crate::gui::info::Hint;
use crate::gui::{automation_chooser, knob_link, label_font, session, small_mono};

/// The part of a drag with Shift that changes the value.
const FINE: f32 = 0.1;

/// A bar under this width in points has short values.
const NARROW: f32 = 90.0;

/// The space between the edge of a bar and its text in points.
const PADDING: f32 = 3.0;

/// Paint `text` in `rect` in one line, with "…" at the end if it is too long.
/// Give the rectangle of the painted text.
pub(in crate::gui) fn cut_text(
    ui: &Ui,
    rect: Rect,
    text: &str,
    (font, color): (FontId, Color32),
    align: Align2,
) -> Rect {
    wrapped_text(ui, rect, text, (font, color), align, 1)
}

/// Paint `text` in `rect` in at most `rows` lines, with "…" at the end if it is
/// too long. Give the rectangle of the painted text.
pub(super) fn wrapped_text(
    ui: &Ui,
    rect: Rect,
    text: &str,
    (font, color): (FontId, Color32),
    align: Align2,
    rows: usize,
) -> Rect {
    if text.is_empty() || rect.width() < 1.0 {
        return Rect::from_min_size(rect.min, vec2(0.0, 0.0));
    }
    let mut job = LayoutJob::simple(text.to_owned(), font, color, rect.width());
    job.wrap = TextWrapping {
        max_width: rect.width(),
        max_rows: rows,
        break_anywhere: rows == 1,
        ..Default::default()
    };
    let galley = ui.painter().layout_job(job);
    let place = align.align_size_within_rect(galley.size(), rect);
    ui.painter().galley(place.min, galley, color);
    place
}

/// Give a level in dB without the unit, for example `-6.0` or `-inf`: at most
/// 5 characters.
pub(super) fn level_text(db: f32) -> String {
    if db <= FADER_MIN_DB {
        "-inf".to_owned()
    } else {
        // No `-0.0` for a value a little under 0.
        format!("{:.1}", (db * 10.0).round() / 10.0 + 0.0)
    }
}

/// Give the text of a send level in a bar of `width` points: `off` or `-18.0`.
/// A narrow bar has `-18` from -10 dB down, so that the name of the return track
/// has room.
fn send_text(db: f32, width: f32) -> String {
    if db <= FADER_MIN_DB {
        "off".to_owned()
    } else if db <= -9.95 && width < NARROW {
        format!("{db:.0}")
    } else {
        level_text(db)
    }
}

/// The look of a value bar.
struct Bar<'a> {
    name: &'a str,
    value: String,
    /// The filled part, from 0 (left) to 1 (right).
    fill: [f32; 2],
    color: Color32,
    /// The color of the frame of a marked bar.
    mark: Option<Color32>,
}

/// Paint `bar` in `rect`.
fn paint(ui: &Ui, context: &Context<'_>, rect: Rect, bar: &Bar<'_>, hovered: bool) {
    let palette = &context.palette;
    let painter = ui.painter();
    painter.rect_filled(rect, 3.0, palette.lane);
    let x = |part: f32| rect.left() + rect.width() * part;
    let fill = Rect::from_x_y_ranges(x(bar.fill[0])..=x(bar.fill[1]), rect.y_range());
    painter.rect_filled(fill, 3.0, bar.color);
    let visuals = &ui.visuals().widgets;
    let stroke = match bar.mark {
        Some(color) => Stroke::new(2.0, color),
        None if hovered => visuals.hovered.bg_stroke,
        None => visuals.noninteractive.bg_stroke,
    };
    painter.rect_stroke(rect, 3.0, stroke, StrokeKind::Inside);
    let inner = rect.shrink2(vec2(PADDING, 0.0));
    let value = painter.text(
        inner.right_center(),
        Align2::RIGHT_CENTER,
        &bar.value,
        larger(small_mono(ui.style()), context, 0.0),
        palette.cell_text,
    );
    let name = inner.with_max_x(value.left() - 2.0);
    let look = (
        larger(label_font(ui.style()), context, 0.0),
        palette.cell_text,
    );
    cut_text(ui, name, bar.name, look, Align2::LEFT_CENTER);
}

/// Give the part of the bar that the pointer moved over in this frame.
fn drag_part(ui: &Ui, response: &Response) -> f32 {
    // The first frame of a drag has the way that the pointer went before it.
    let way = if response.drag_started() {
        response.total_drag_delta().unwrap_or_default().x
    } else {
        response.drag_delta().x
    };
    let fine = if ui.input(|i| i.modifiers.shift) {
        FINE
    } else {
        1.0
    };
    way / response.rect.width() * fine
}

/// Show the right-click menu of a bar. It stays open for a click in it: the
/// field takes a click and the keys.
fn value_menu(response: &Response, contents: impl FnOnce(&mut Ui)) {
    Popup::context_menu(response)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(contents);
}

/// Give the response of the bar `id` in `rect`.
fn sense(ui: &Ui, rect: Rect, id: Id) -> Response {
    ui.interact(rect, id, Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::ResizeHorizontal)
}

/// Show the send of `track` to the return track `ret` at `index`.
pub(super) fn send_bar(
    ui: &mut Ui,
    context: &Context<'_>,
    rect: Rect,
    track: &TrackModel,
    (index, ret): (usize, &ReturnModel),
    actions: &mut Vec<Action>,
) {
    let controller = context.controller;
    let send = track.sends.iter().find(|s| s.target == ret.id);
    let owner = AutomationOwner::Track(track.id);
    let automated = controller.automated_value(owner, AutomationTarget::Send(ret.id));
    let level = automated.unwrap_or_else(|| send.map_or(0.0, |s| s.level));
    let pre_fader = send.is_some_and(|s| s.pre_fader);
    let db = gain_to_fader(level);
    let range = FADER_MAX_DB - FADER_MIN_DB;

    let response = sense(ui, rect, Id::unique(("mixer send", track.id, ret.id)));
    let set = |db: f32, pre_fader: bool| {
        Action::Mixer(MixerAction::Send {
            track: track.id,
            target: ret.id,
            level: fader_to_gain(db.clamp(FADER_MIN_DB, FADER_MAX_DB)),
            pre_fader,
        })
    };
    if response.double_clicked() {
        actions.push(set(FADER_MIN_DB, pre_fader));
    } else if response.dragged() {
        let new = (db + drag_part(ui, &response) * range).clamp(FADER_MIN_DB, FADER_MAX_DB);
        if new != db {
            actions.push(set(new, pre_fader));
        }
    }
    let on = level > 0.0;
    let mut value = send_text(db, rect.width());
    if pre_fader {
        value.insert(0, '•');
    }
    let marked = on && context.marked == Some(ret.id);
    let bar = Bar {
        name: &ret.name,
        value,
        fill: [0.0, (db - FADER_MIN_DB) / range],
        color: context.palette.return_fill(index),
        mark: marked.then(|| context.palette.return_color(index)),
    };
    paint(ui, context, rect, &bar, response.hovered());
    let label = format!("Send to {}", ret.name);
    response.widget_info(|| WidgetInfo::slider(true, f64::from(db), &label));
    let learn = LearnTarget::Send(track.id, ret.id);
    knob_link::mark(ui, rect, learn);
    crate::gui::learn::mark(&response, controller, &[learn]);
    let response = response.hint_with(|| {
        let place = if pre_fader {
            "• pre-fader: the volume, the pan and the mute of the track do not change it"
        } else {
            "after the fader"
        };
        format!(
            "{label}: {} dB, {place}. Drag to the side to change it, Shift+drag for fine steps, \
             double-click: off. Right-click: value, pre-fader, MIDI learn.",
            level_text(db)
        )
    });
    value_menu(&response, |ui| {
        ui.label(&label);
        let mut new = db;
        let field = DragValue::new(&mut new)
            .range(FADER_MIN_DB..=FADER_MAX_DB)
            .speed(0.2)
            .custom_formatter(|value, _| level_text(value as f32))
            .suffix(" dB");
        // `-59.9 dB`.
        if cell::drag_box(ui, field, 8).hint("Type a level").changed() {
            actions.push(set(new, pre_fader));
        }
        let mut pre = pre_fader;
        if ui
            .checkbox(&mut pre, "Pre-fader")
            .hint("The volume, the pan and the mute of the track do not change the send")
            .changed()
        {
            actions.push(set(db, pre));
        }
        ui.separator();
        automation_chooser::menu_item(ui, controller, Some(learn), actions);
        session::learn_items(ui, controller, learn, "MIDI learn", actions);
    });
}

/// Show the pan of a channel. It shows the automation value while a lane plays.
pub(super) fn pan_bar(
    ui: &mut Ui,
    context: &Context<'_>,
    rect: Rect,
    (target, channel): (ChannelTarget, &ChannelModel),
    actions: &mut Vec<Action>,
) {
    let controller = context.controller;
    let owner = AutomationOwner::of_channel(target);
    let automated = controller.automated_value(owner, AutomationTarget::Pan);
    let pan = automated.unwrap_or(channel.pan);
    let response = sense(ui, rect, Id::unique(("mixer pan", target)));
    let set = |pan: f32| {
        Action::Mixer(MixerAction::Channel(
            target,
            ChannelParam::Pan(pan.clamp(-1.0, 1.0)),
        ))
    };
    if response.double_clicked() {
        actions.push(set(0.0));
    } else if response.dragged() {
        let new = (pan + 2.0 * drag_part(ui, &response)).clamp(-1.0, 1.0);
        if new != pan {
            actions.push(set(new));
        }
    }
    let place = (pan + 1.0) / 2.0;
    let bar = Bar {
        name: "Pan",
        value: pan_text(pan),
        fill: [place.min(0.5), place.max(0.5)],
        color: ui.visuals().selection.bg_fill,
        mark: None,
    };
    paint(ui, context, rect, &bar, response.hovered());
    // A short line at the center, over and under the texts.
    let x = rect.center().x;
    for (y, way) in [(rect.top(), 1.0), (rect.bottom(), -1.0)] {
        let line = [pos2(x, y), pos2(x, y + 3.0 * way)];
        ui.painter()
            .line_segment(line, Stroke::new(1.0, context.palette.cell_text));
    }
    response.widget_info(|| WidgetInfo::slider(true, f64::from(pan), "Pan"));
    let learn = LearnTarget::Pan(target);
    knob_link::mark(ui, rect, learn);
    crate::gui::learn::mark(&response, controller, &[learn]);
    let response = response.hint(
        "Pan. Drag to the side, Shift+drag for fine steps, double-click: center. Right-click: \
         value, MIDI learn.",
    );
    value_menu(&response, |ui| {
        ui.label("Pan");
        let mut new = pan;
        let field = DragValue::new(&mut new)
            .range(-1.0..=1.0)
            .speed(0.01)
            .custom_formatter(|value, _| pan_text(value as f32))
            .custom_parser(parse_pan);
        // `L100`.
        if cell::drag_box(ui, field, 4)
            .hint("Type a value: C, L50 or R25")
            .changed()
        {
            actions.push(set(new));
        }
        ui.separator();
        automation_chooser::menu_item(ui, controller, Some(learn), actions);
        session::learn_items(ui, controller, learn, "MIDI learn", actions);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_has_at_most_five_characters() {
        let text = |db: f32| level_text(db);
        assert_eq!(text(FADER_MIN_DB), "-inf");
        assert_eq!(text(-59.94), "-59.9");
        assert_eq!(text(-0.01), "0.0");
        assert_eq!(text(12.0), "12.0");
        assert_eq!(send_text(FADER_MIN_DB, 62.0), "off");
        assert_eq!(send_text(-9.94, 62.0), "-9.9");
        assert_eq!(send_text(-9.96, 62.0), "-10");
        assert_eq!(send_text(-18.2, 62.0), "-18");
        assert_eq!(send_text(-18.2, 116.0), "-18.2");
    }
}
