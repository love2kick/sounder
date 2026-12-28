//! The headers of the automation lanes in the Arrangement view, and the thin
//! strip of folded lanes.
//!
//! A header has two lines: the device, then the parameter with its value at the
//! play position. A click goes to the control of the parameter. The arrow at the
//! first lane folds the lanes of the channel into a strip with their number
//! ("3 lanes"). The lanes play as before, and a click on the strip shows them again.

use eframe::egui::{
    Align2, Button, CursorIcon, FontId, Id, Pos2, Rect, Response, Role, Sense, TextStyle, Ui, Vec2,
    WidgetInfo,
};
use sounder_engine::ChannelTarget;
use sounder_model::{AutomationLane, AutomationOwner, AutomationTarget};

use super::rows::lane_rect_at;
use crate::controller::{Controller, ValueScale};
use crate::gui::actions::{Action, AutomationAction, SelectAction, ShowAction};
use crate::gui::info::Hint;
use crate::gui::mixer::cut_text;
use crate::gui::theme::Palette;
use crate::gui::{knob_link, label_font, label_mono};
use crate::settings::DetailTab;

/// The height of the strip of folded lanes in points.
pub(super) const STRIP: f32 = 18.0;

/// The room for the fold arrow at the left of the headers in points.
const ARROW: f32 = 15.0;

/// The free room at the right edge of a header in points.
const EDGE: f32 = 4.0;

/// The width of the button that removes a lane in points.
const REMOVE: f32 = 22.0;

/// The largest number of characters of a value: the name keeps its room.
const VALUE_CHARS: usize = 9;

/// The text in the place of the value of a lane that a manual change turned off.
const LANE_OFF: &str = "lane off";

/// Give the height of `count` lanes of the height `lane`, or of their strip.
pub(super) fn total_height(count: usize, folded: bool, lane: f32) -> f32 {
    match (count, folded) {
        (0, _) => 0.0,
        (_, true) => STRIP,
        (count, false) => count as f32 * lane,
    }
}

/// Give the text of the strip: "1 lane" or "3 lanes".
fn count_text(count: usize) -> String {
    match count {
        1 => "1 lane".to_owned(),
        count => format!("{count} lanes"),
    }
}

/// Show the part of the strip of folded lanes in `rect` that is in `area`. Give its
/// response, or `None` out of the view. A click shows the lanes again.
fn strip(
    ui: &Ui,
    channel: ChannelTarget,
    part: &str,
    (rect, area): (Rect, Rect),
    actions: &mut Vec<Action>,
) -> Option<Response> {
    let visible = rect.intersect(area);
    if !visible.is_positive() {
        return None;
    }
    let response = ui
        .interact(
            visible,
            Id::unique(("folded lanes", part, channel)),
            Sense::click(),
        )
        .hint("The automation lanes are folded, but they play. Click to show them");
    ui.painter()
        .rect_filled(visible, 0.0, ui.visuals().faint_bg_color);
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if response.clicked() {
        actions.push(AutomationAction::FoldLanes(channel, false).into());
    }
    Some(response)
}

/// Show the strip of folded lanes at `top` in the timeline `area`.
pub(super) fn timeline_strip(
    ui: &Ui,
    channel: ChannelTarget,
    top: f32,
    area: Rect,
    actions: &mut Vec<Action>,
) {
    let rect = lane_rect_at(top, STRIP, 0, area.left(), area.right());
    strip(ui, channel, "timeline", (rect, area), actions);
}

/// Show the headers of the automation lanes of `owner` in `column`, each `height`
/// points high from `top`, or the header of their strip.
pub(super) fn show(
    ui: &mut Ui,
    controller: &Controller,
    owner: AutomationOwner,
    lanes: &[AutomationLane],
    (top, height): (f32, f32),
    column: Rect,
    actions: &mut Vec<Action>,
) {
    let channel = owner.channel();
    let rect_of = |height, number| lane_rect_at(top, height, number, column.left(), column.right());
    if lanes.is_empty() {
        return;
    }
    if controller.project().lanes_folded(owner) {
        let rect = rect_of(STRIP, 0);
        if let Some(response) = strip(ui, channel, "header", (rect, column), actions) {
            let text = count_text(lanes.len());
            response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &text));
            let clipped = ui.painter().with_clip_rect(column);
            let look = (label_font(ui.style()), ui.visuals().text_color());
            let arrow = rect.left_center() + Vec2::new(ARROW / 2.0, 0.0);
            clipped.text(arrow, Align2::CENTER_CENTER, "▸", arrow_font(ui), look.1);
            let place = rect.left_center() + Vec2::new(ARROW, 0.0);
            clipped.text(place, Align2::LEFT_CENTER, text, look.0, look.1);
        }
        return;
    }
    for (number, lane) in lanes.iter().enumerate() {
        let rect = rect_of(height, number);
        if rect.top() < column.top() || rect.bottom() > column.bottom() {
            continue;
        }
        header(ui, controller, owner, lane, rect, actions);
        if number == 0 {
            fold_arrow(ui, channel, rect, actions);
        }
    }
}

/// Give the font of the fold arrows: larger than the labels, so they are easy to see.
fn arrow_font(ui: &Ui) -> FontId {
    TextStyle::Body.resolve(ui.style())
}

/// Show the arrow at the first lane that folds the lanes of `channel`.
fn fold_arrow(ui: &Ui, channel: ChannelTarget, first: Rect, actions: &mut Vec<Action>) {
    let rect = Rect::from_min_size(first.min, Vec2::new(ARROW, first.height()));
    let response = ui
        .interact(rect, Id::unique(("fold lanes", channel)), Sense::click())
        .hint("Fold the automation lanes into a thin strip. They keep their points and play");
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Fold the lanes"));
    let at = Pos2::new(rect.center().x, rect.top() + ROW_MIDDLE);
    let color = if response.hovered() {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().text_color()
    };
    ui.painter()
        .text(at, Align2::CENTER_CENTER, "▾", arrow_font(ui), color);
    if response.clicked() {
        actions.push(AutomationAction::FoldLanes(channel, true).into());
    }
}

/// The distance of the middle of the fold arrow from the top of its lane in points.
const ROW_MIDDLE: f32 = 9.0;

/// Show the header of `lane` in `rect`: the device, the parameter, the value and the
/// remove button. A click goes to the control of the parameter.
fn header(
    ui: &mut Ui,
    controller: &Controller,
    owner: AutomationOwner,
    lane: &AutomationLane,
    rect: Rect,
    actions: &mut Vec<Action>,
) {
    let channel = owner.channel();
    let scale = controller
        .target_info(channel, lane.target)
        .map(|info| info.scale);
    let label = controller.target_label(channel, lane.target);
    let value = scale.and_then(|scale| value_now(controller, owner, lane, scale));
    let response = ui
        .interact(
            rect,
            Id::unique(("lane header", owner, lane.target)),
            Sense::click(),
        )
        .hint_with(|| {
            let what = value.as_ref().map_or_else(
                || label.name(),
                |value| format!("{}, now {value}", label.name()),
            );
            let state = if lane.overridden {
                ". A manual change turned the lane off: \"Re-enable automation\" turns it on"
            } else {
                ""
            };
            let click = match (scale, lane.target) {
                (None, _) if owner.track().is_some_and(|t| controller.is_frozen(t)) => {
                    "The track is frozen: the lane has no effect until you unfreeze the track"
                }
                (None, _) => "The parameter does not exist now: the lane has no effect",
                (_, AutomationTarget::Device(..) | AutomationTarget::Instrument(_)) => {
                    "Click to show the knob in the devices"
                }
                _ => "Click to show the control in the mixer",
            };
            format!("{what}{state}. {click}")
        });
    ui.painter()
        .rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
    if scale.is_some() {
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if response.clicked() {
            go_to_control(ui, controller, channel, lane.target, actions);
        }
    }
    let texts = Rect::from_min_max(
        Pos2::new(rect.left() + ARROW, rect.top()),
        Pos2::new(rect.right() - EDGE, rect.bottom()),
    );
    let font = label_font(ui.style());
    let line = ui.fonts_mut(|fonts| fonts.row_height(&font));
    let (text, strong) = (ui.visuals().text_color(), ui.visuals().strong_text_color());
    let gap = ((rect.height() - 2.0 * line) / 3.0).min(EDGE);
    if gap < 0.0 {
        // A large text in a low lane: one line has the full name.
        let place = texts.with_max_x(rect.right() - REMOVE - EDGE);
        let look = (font, strong);
        cut_text(ui, place, &label.name(), look, Align2::LEFT_CENTER);
    } else {
        let first = Rect::from_min_max(
            texts.min + Vec2::new(0.0, gap),
            Pos2::new(rect.right() - REMOVE - EDGE, rect.top() + gap + line),
        );
        let look = (font.clone(), text);
        cut_text(ui, first, label.part(), look, Align2::LEFT_CENTER);
        let second = Rect::from_x_y_ranges(
            texts.x_range(),
            first.bottom() + gap..=first.bottom() + gap + line,
        );
        let mono = label_mono(ui.style());
        let chars = if lane.overridden {
            LANE_OFF.len()
        } else {
            scale.map_or(0, value_chars)
        };
        let width = ui.fonts_mut(|fonts| fonts.glyph_width(&mono, '0')) * chars as f32;
        let cell = second.with_min_x(second.right() - width.ceil() - 1.0);
        let shown = if lane.overridden {
            LANE_OFF
        } else {
            value.as_deref().unwrap_or_default()
        };
        cut_text(ui, cell, shown, (mono, strong), Align2::RIGHT_CENTER);
        let name = second.with_max_x(cell.left() - EDGE);
        cut_text(ui, name, &label.param, (font, strong), Align2::LEFT_CENTER);
    }
    let remove = Rect::from_min_size(
        Pos2::new(rect.right() - REMOVE - 1.0, rect.top() + 1.0),
        Vec2::new(REMOVE, (rect.height() / 2.0 - 1.0).min(REMOVE)),
    );
    let button = Button::new("✕").small().frame(false);
    if ui
        .put(remove, button.min_size(remove.size()))
        .hint_with(|| format!("Remove the lane \"{}\" and its points", label.name()))
        .clicked()
    {
        actions.push(AutomationAction::RemoveLane(owner, lane.target).into());
    }
}

/// Go to the control of `target`: select the channel, open its devices or the mixer,
/// scroll to the control and light it.
fn go_to_control(
    ui: &Ui,
    controller: &Controller,
    channel: ChannelTarget,
    target: AutomationTarget,
    actions: &mut Vec<Action>,
) {
    actions.push(SelectAction::Channel(channel).into());
    if matches!(
        target,
        AutomationTarget::Device(..) | AutomationTarget::Instrument(_)
    ) {
        actions.push(ShowAction::Detail(DetailTab::Devices).into());
    }
    let color = Palette::of_ui(ui).selected;
    knob_link::open(ui.ctx(), controller, (channel, target), color, actions);
}

/// Give the value of `lane` at the play position as text. A lane that is off or
/// empty gives the value of the control.
fn value_now(
    controller: &Controller,
    owner: AutomationOwner,
    lane: &AutomationLane,
    scale: ValueScale,
) -> Option<String> {
    let position = controller.settings().position;
    let automated = (!lane.overridden)
        .then(|| lane.envelope.value_at(position, scale.holds()))
        .flatten();
    automated
        .or_else(|| controller.value_on(owner.channel(), lane.target, scale))
        .map(|value| scale.format(value))
}

/// Give the characters of the value cell of `scale`: the longest of some values.
/// The cell does not change its width while the value moves.
fn value_chars(scale: ValueScale) -> usize {
    let longest = |texts: &mut dyn Iterator<Item = usize>| texts.max().unwrap_or(0);
    let chars = match scale {
        ValueScale::Param(info) if !info.steps.is_empty() => {
            longest(&mut info.steps.iter().map(|step| step.chars().count()))
        }
        _ => longest(&mut (0..=8).map(|n| {
            let value = scale.value_at(n as f32 / 8.0);
            scale.format(value).chars().count()
        })),
    };
    chars.min(VALUE_CHARS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strip_tells_its_lanes_and_takes_the_room_of_none() {
        assert_eq!(count_text(1), "1 lane");
        assert_eq!(count_text(3), "3 lanes");
        assert_eq!(total_height(0, true, 46.0), 0.0);
        assert_eq!(total_height(3, true, 46.0), STRIP);
        assert_eq!(total_height(3, false, 46.0), 138.0);
    }

    #[test]
    fn the_value_cell_has_room_for_the_values() {
        assert_eq!(value_chars(ValueScale::Toggle), 3);
        assert_eq!(value_chars(ValueScale::Pan), 4);
        assert_eq!(value_chars(ValueScale::Gain), "-52.5 dB".len());
    }

    /// RP-1 and RP-2: the value cell of a lane holds each text of its parameter.
    #[test]
    fn the_value_cell_holds_the_longest_text() {
        for (name, info) in crate::value_texts::all_params() {
            use sounder_dsp::Unit;
            if !matches!(info.unit, Unit::Hertz | Unit::Percent) {
                continue;
            }
            let chars = value_chars(ValueScale::Param(info));
            for value in crate::value_texts::values(info) {
                let text = info.format(value);
                assert!(text.chars().count() <= chars, "{name}: `{text}` in {chars}");
            }
        }
    }
}
