//! The ruler: bar numbers, the loop, the marks and the locators.

use eframe::egui::{self, Align2, Button, FontId, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use sounder_core::time::TimeSignature;

use super::{ArrangementUi, RULER_HEIGHT};
use crate::controller::{Controller, LearnTarget};
use crate::gui::actions::{Action, ClipAction, RangeEdit, SongAction, TransportAction};
use crate::gui::edge_scroll::shown_part;
use crate::gui::info::Hint;
use crate::gui::theme::{Palette, on_color};
use crate::gui::{label_font, menus, session};

/// The corners of the start marker "▶" in the ruler: right of its tick and up
/// from the bottom of the ruler, in points.
const START_MARK: [(f32, f32); 3] = [(0.0, 16.0), (8.0, 11.5), (0.0, 7.0)];

pub(super) fn ruler(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    actions: &mut Vec<Action>,
) {
    let settings = controller.settings();
    let signature = settings.time_signature;
    let tempo = controller.tempo_timeline_48k();
    let rect = Rect::from_min_max(
        Pos2::new(state.timeline.left(), state.ruler_top),
        Pos2::new(state.timeline.right(), state.ruler_top + RULER_HEIGHT),
    );
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
    let bar = f64::from(signature.ticks_per_bar());
    let bar_points = (bar * state.points_per_tick()) as f32;
    // Show every n-th bar number, so the numbers do not touch.
    let every = (40.0 / bar_points).ceil().max(1.0) as u64;
    for (tick, number) in tempo.bar_lines(state.scroll, state.tick_of(rect.right())) {
        let x = state.x_of(tick);
        painter.vline(
            x,
            rect.bottom() - 8.0..=rect.bottom(),
            Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color),
        );
        if (number - 1) % every == 0 {
            painter.text(
                Pos2::new(x + 3.0, rect.top() + 2.0),
                Align2::LEFT_TOP,
                number.to_string(),
                FontId::proportional(12.0),
                ui.visuals().text_color(),
            );
        }
    }
    // The insert marker: a small triangle at the bottom of the ruler.
    if let Some(insert) = state.insert {
        let x = state.x_of(insert);
        if (rect.left()..=rect.right()).contains(&x) {
            let color = ui.visuals().selection.stroke.color;
            let bottom = rect.bottom();
            painter.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(x - 5.0, bottom - 7.0),
                    Pos2::new(x + 5.0, bottom - 7.0),
                    Pos2::new(x, bottom),
                ],
                color,
                Stroke::NONE,
            ));
        }
    }
    // The start marker: a small play mark over the insert marker.
    let x = state.x_of(state.start);
    if state.show_start && (rect.left()..=rect.right()).contains(&x) {
        painter.add(egui::Shape::convex_polygon(
            START_MARK
                .map(|(dx, up)| Pos2::new(x + dx, rect.bottom() - up))
                .to_vec(),
            Palette::of_ui(ui).playhead,
            Stroke::NONE,
        ));
    }
    for change in &controller.project().song().signatures {
        let x = state.x_of(change.tick);
        if (rect.left()..=rect.right()).contains(&x) {
            painter.text(
                Pos2::new(x + 3.0, rect.top() + 13.0),
                Align2::LEFT_TOP,
                format!("{}/{}", change.numerator, change.denominator),
                label_font(ui.style()),
                Palette::of_ui(ui).marker,
            );
        }
    }
    let (loop_start, loop_end) = match state.loop_drag {
        Some(start) => {
            let pointer = ui
                .input(|i| i.pointer.hover_pos())
                .map_or(start, |p| state.drag_tick(p));
            let a = (start / bar).floor() * bar;
            let b = ((pointer / bar).ceil() * bar).max(a + bar);
            (a.min(b - bar), b)
        }
        None => (settings.loop_range.start(), settings.loop_range.end()),
    };
    let band = Rect::from_x_y_ranges(
        state.x_of(loop_start).max(rect.left())..=state.x_of(loop_end).min(rect.right()),
        rect.bottom() - 6.0..=rect.bottom(),
    );
    if band.is_positive() {
        let palette = Palette::of_ui(ui);
        let color = if settings.loop_enabled || state.loop_drag.is_some() {
            palette.loop_on
        } else {
            palette.loop_off
        };
        painter.rect_filled(band, 1.0, color);
    }

    let response = ui
        .interact(
            rect,
            Id::unique("arrangement ruler"),
            Sense::click_and_drag(),
        )
        .hint(
            "Click: go to the position. Space plays from the mark ▶. Drag: set the \
             loop range. Shift+drag: scrub (hear the audio under the pointer). Right-click: \
             add a locator or a time signature change.",
        );
    if response.clicked()
        && let Some(position) = response.interact_pointer_pos()
    {
        actions.push(Action::Transport(TransportAction::Locate(
            state.snapped(state.tick_of(position.x), signature),
        )));
    }
    let (press, shift) = ui.input(|input| (input.pointer.press_origin(), input.modifiers.shift));
    if response.drag_started()
        && let Some(position) = press.or_else(|| response.interact_pointer_pos())
    {
        let tick = state.tick_of(position.x).max(0.0);
        if shift {
            state.scrub = Some(tick);
            actions.push(TransportAction::Scrub(tick).into());
        } else {
            state.loop_drag = Some(tick);
        }
    }
    // A scrub follows the pointer: a new scrub after each move of one point.
    if let Some(last) = state.scrub
        && response.dragged()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let tick = state.tick_of(pointer.x).max(0.0);
        if (state.x_of(tick) - state.x_of(last)).abs() >= 1.0 {
            state.scrub = Some(tick);
            actions.push(TransportAction::Scrub(tick).into());
        }
    }
    if response.drag_stopped() && state.scrub.take().is_some() {
        actions.push(TransportAction::ScrubEnd.into());
    }
    if response.drag_stopped() && state.loop_drag.take().is_some() {
        let start_bar = (loop_start / bar).round() as u64 + 1;
        let bars = ((loop_end - loop_start) / bar).round().max(1.0) as u64;
        actions.push(TransportAction::LoopRange { start_bar, bars }.into());
        if !settings.loop_enabled {
            actions.push(TransportAction::LoopEnabled(true).into());
        }
    }
    let at = response
        .interact_pointer_pos()
        .map(|p| state.snapped(state.tick_of(p.x), signature));
    response.context_menu(|ui| {
        let at = at.unwrap_or(settings.position);
        if ui
            .checkbox(&mut state.overview, "Overview of the song")
            .hint("Show the full song above the ruler")
            .clicked()
        {
            ui.close();
        }
        if ui.button("Add locator here").clicked() {
            actions.push(SongAction::AddLocator(at).into());
            ui.close();
        }
        if ui.button("Add tempo point here").clicked() {
            actions.push(SongAction::AddTempoPoint(at, tempo.tempo_at(at), false).into());
            ui.close();
        }
        if let Some(range) = &state.range {
            let range = (range.tracks.as_slice(), range.start, range.end);
            menus::bounce_menu(ui, controller, range, actions);
        }
        let range = state
            .range
            .as_ref()
            .map(|r| (r.tracks.clone(), r.start, r.end));
        if ui
            .add_enabled(
                range.is_some(),
                Button::new("Delete time (close the gap)").shortcut_text("Ctrl+Delete"),
            )
            .why("Delete time: select a time range first (drag on an empty place of a track)")
            .hint(
                "Delete the time selection on all tracks. The later clips, automation, \
                 locators and tempo points move earlier.",
            )
            .clicked()
            && let Some((tracks, start, end)) = range
        {
            actions.push(ClipAction::Range(RangeEdit::DeleteTime, tracks, start, end).into());
            ui.close();
        }
        ui.menu_button("Time signature from this bar", |ui| {
            for (numerator, denominator) in
                [(4, 4), (3, 4), (2, 4), (5, 4), (6, 8), (7, 8), (12, 8)]
            {
                if let Some(signature) = TimeSignature::new(numerator, denominator)
                    && ui.button(signature.to_string()).clicked()
                {
                    actions.push(SongAction::AddSignatureChange(at, signature).into());
                    ui.close();
                }
            }
        });
        let changes = &controller.project().song().signatures;
        if !changes.is_empty() {
            ui.menu_button("Remove a time signature change", |ui| {
                for (index, change) in changes.iter().enumerate() {
                    let label = format!(
                        "{}/{} at bar {}",
                        change.numerator,
                        change.denominator,
                        tempo.position(change.tick).bar
                    );
                    if ui.button(label).clicked() {
                        actions.push(SongAction::RemoveSignatureChange(index).into());
                        ui.close();
                    }
                }
            });
        }
        ui.separator();
        let learn = [
            (LearnTarget::NextLocator, "MIDI learn: next locator"),
            (LearnTarget::PreviousLocator, "MIDI learn: previous locator"),
        ];
        for (target, text) in learn {
            session::learn_items(ui, controller, target, text, actions);
        }
    });
    locators(ui, controller, state, rect, actions);
}

/// Draw the locators in the ruler. A click on a locator goes to it, a drag
/// moves it, and the context menu renames or removes it.
fn locators(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    rect: Rect,
    actions: &mut Vec<Action>,
) {
    let signature = controller.settings().time_signature;
    let painter = ui.painter_at(rect);
    for (index, locator) in controller.project().song().locators.iter().enumerate() {
        let tick = match state.locator_drag {
            Some((dragged, tick)) if dragged == index => tick,
            _ => locator.tick,
        };
        let x = state.x_of(tick);
        let dragged = state.locator_drag.is_some_and(|(at, _)| at == index);
        if !dragged && (x < rect.left() - 100.0 || x > rect.right()) {
            continue;
        }
        let flag = Rect::from_min_size(
            Pos2::new(x, rect.top() + 1.0),
            Vec2::new(
                8.0 + 6.0 * locator.name.chars().count().min(14) as f32,
                12.0,
            ),
        );
        let color = Palette::of_ui(ui).locator;
        painter.rect_filled(flag, 2.0, color);
        painter.vline(x, rect.y_range(), Stroke::new(1.5, color));
        let name: String = locator.name.chars().take(14).collect();
        painter.text(
            flag.left_center() + Vec2::new(3.0, 0.0),
            Align2::LEFT_CENTER,
            name,
            label_font(ui.style()),
            on_color(color),
        );
        let response = ui
            .interact(
                shown_part(flag, rect),
                Id::unique(("locator", index)),
                Sense::click_and_drag(),
            )
            .hint_with(|| {
                format!(
                    "{}: click to go there, drag to move, right-click to rename or remove",
                    locator.name
                )
            });
        if response.clicked() {
            actions.push(SongAction::GoToLocator(index).into());
        }
        if response.drag_started() {
            state.locator_drag = Some((index, locator.tick));
        }
        if response.dragged()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let tick = state.snapped(state.drag_tick(pointer), signature);
            state.locator_drag = Some((index, tick));
        }
        if response.drag_stopped()
            && let Some((dragged, tick)) = state.locator_drag.take()
        {
            actions.push(SongAction::MoveLocator(dragged, tick).into());
        }
        if response.secondary_clicked() {
            state.locator_name = locator.name.clone();
        }
        response.context_menu(|ui| {
            ui.horizontal(|ui| {
                ui.text_edit_singleline(&mut state.locator_name);
                if ui.button("Rename").clicked() {
                    actions
                        .push(SongAction::RenameLocator(index, state.locator_name.clone()).into());
                    ui.close();
                }
            });
            if ui.button("Remove locator").clicked() {
                actions.push(SongAction::RemoveLocator(index).into());
                ui.close();
            }
        });
    }
}
