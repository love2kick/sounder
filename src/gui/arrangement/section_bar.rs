//! The section bar above the ruler: one block for each section of the song.
//!
//! - A click selects a section. Delete removes it with its time.
//! - A drag moves the section with all its content, Ctrl+drag copies it. A line
//!   shows the place of the drop.
//! - A double-click loops the section. The context menu has all the edits.

use eframe::egui::{Align2, CursorIcon, Id, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use sounder_model::Section;

use super::ArrangementUi;
use super::clip_drag::copies;
use crate::controller::Controller;
use crate::gui::actions::{Action, SceneAction, SectionEdit, SongAction, TransportAction};
use crate::gui::edge_scroll::shown_part;
use crate::gui::info::Hint;
use crate::gui::label_font;
use crate::gui::shortcuts::{KeyCommand, menu_button};
use crate::gui::theme::Palette;

/// The height of the section bar in points.
pub(super) const HEIGHT: f32 = 16.0;

/// Give the index of the drop place that is nearest to `tick`: the number of
/// the section that the dropped section goes before.
fn nearest_place(sections: &[Section], tick: f64) -> usize {
    let end = sections.last().map(|s| s.end);
    sections
        .iter()
        .map(|s| s.start)
        .chain(end)
        .enumerate()
        .min_by(|a, b| (a.1 - tick).abs().total_cmp(&(b.1 - tick).abs()))
        .map_or(0, |(index, _)| index)
}

/// Give the text of a drop: "Move Drop before Verse".
fn drop_text(sections: &[Section], index: usize, place: usize, copy: bool) -> String {
    if !copy && (place == index || place == index + 1) {
        return "Stays here".to_owned();
    }
    let verb = if copy { "Copy" } else { "Move" };
    let name = &sections[index].name;
    match sections.get(place) {
        Some(next) => format!("{verb} {name} before {}", next.name),
        None => format!("{verb} {name} to the end"),
    }
}

/// Show the section bar.
pub(super) fn show(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    actions: &mut Vec<Action>,
) {
    let rect = Rect::from_min_size(
        Pos2::new(state.view.timeline.left(), state.view.ruler_top - HEIGHT),
        Vec2::new(state.view.timeline.width(), HEIGHT),
    );
    let palette = Palette::of_ui(ui);
    let font = label_font(ui.style());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
    let sections = controller.sections();
    if sections.is_empty() {
        painter.text(
            rect.left_center() + Vec2::new(4.0, 0.0),
            Align2::LEFT_CENTER,
            "Sections: right-click the ruler and add a locator at the start of each part",
            font,
            ui.visuals().weak_text_color(),
        );
        return;
    }
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        state.drags.section = None;
    }
    let selected = state.selection.section_index(&sections);
    for (index, section) in sections.iter().enumerate() {
        let block = Rect::from_x_y_ranges(
            state.view.x_of(section.start)..=state.view.x_of(section.end) - 1.0,
            rect.y_range().shrink(1.0),
        );
        let visible = block.intersect(rect);
        if !visible.is_positive() && state.drags.section != Some(index) {
            continue;
        }
        // A light tint: the bar must not outshine the clips.
        painter.rect_filled(block, 2.0, palette.locator.gamma_multiply(0.25));
        let edge = Rect::from_min_size(block.min, Vec2::new(3.0, block.height()));
        painter.rect_filled(edge, 1.0, palette.locator);
        if selected == Some(index) {
            painter.rect_stroke(
                block,
                2.0,
                palette.stroke(2.0, palette.selected),
                StrokeKind::Inside,
            );
        }
        painter.with_clip_rect(visible).text(
            visible.left_center() + Vec2::new(7.0, 0.0),
            Align2::LEFT_CENTER,
            &section.name,
            font.clone(),
            palette.text,
        );
        let response = ui
            .interact(
                shown_part(block, rect),
                Id::unique(("section", index)),
                Sense::click_and_drag(),
            )
            .hint_with(|| {
                format!(
                    "Section {}. Drag: move it with all tracks, automation and tempo points. \
                     Ctrl+drag: copy it. Double-click: loop it. Delete: remove it with its time.",
                    section.name
                )
            });
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        if response.clicked() || response.drag_started() {
            state.select_section(section);
        }
        if response.double_clicked() {
            actions.push(TransportAction::LoopTicks(section.start, section.end).into());
        }
        if response.drag_started() {
            state.drags.section = Some(index);
        }
        if state.drags.section == Some(index)
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let pointer = state.view.in_view(pointer);
            let place = nearest_place(&sections, state.view.tick_of(pointer.x));
            let copy = copies(ui);
            let moves = place != index && place != index + 1;
            if response.drag_stopped() {
                state.drags.section = None;
                if copy {
                    actions.push(SongAction::Section(SectionEdit::Duplicate(index, place)).into());
                } else if moves {
                    actions.push(SongAction::Section(SectionEdit::Move(index, place)).into());
                }
            } else {
                draw_drop(ui, state, &sections, (index, place, copy), pointer);
            }
        }
        response.context_menu(|ui| {
            let item = |ui: &mut Ui, text: &str, command: Option<KeyCommand>, hint: &str| {
                let clicked = ui.add(menu_button(text, command)).hint(hint).clicked();
                if clicked {
                    ui.close();
                }
                clicked
            };
            if item(
                ui,
                "Loop this",
                Some(KeyCommand::LoopSection),
                "Set the loop to the section and turn the loop on",
            ) {
                actions.push(TransportAction::LoopTicks(section.start, section.end).into());
            }
            if item(
                ui,
                "Duplicate section",
                Some(KeyCommand::CopySection),
                "Put a copy after the section. The later sections move later.",
            ) {
                actions.push(SongAction::Section(SectionEdit::Duplicate(index, index + 1)).into());
            }
            if item(
                ui,
                "To the Session",
                None,
                "Make a line of the Session from the section, with one clip for each track. \
                 The arrangement does not change.",
            ) {
                actions.push(SceneAction::FromSection(index).into());
            }
            if item(
                ui,
                "Delete section",
                Some(KeyCommand::Delete),
                "Remove the section with its time on all tracks. The later sections move earlier.",
            ) {
                actions.push(SongAction::Section(SectionEdit::Delete(index)).into());
            }
        });
    }
}

/// Draw the place of a section drop: a line over all tracks, the new place of
/// the section in the bar and a text at the pointer.
fn draw_drop(
    ui: &Ui,
    state: &ArrangementUi,
    sections: &[Section],
    (index, place, copy): (usize, usize, bool),
    pointer: Pos2,
) {
    let palette = Palette::of_ui(ui);
    let area = Rect::from_min_max(
        Pos2::new(state.view.timeline.left(), state.view.ruler_top - HEIGHT),
        state.view.timeline.max,
    );
    let painter = ui.ctx().layer_painter(eframe::egui::LayerId::new(
        eframe::egui::Order::Foreground,
        Id::unique("section drop"),
    ));
    let painter = painter.with_clip_rect(area);
    let tick = sections
        .get(place)
        .map(|s| s.start)
        .or(sections.last().map(|s| s.end))
        .unwrap_or_default();
    let x = state.view.x_of(tick);
    painter.vline(x, area.y_range(), Stroke::new(2.0, palette.drop));
    let width = state.view.x_of(sections[index].end) - state.view.x_of(sections[index].start);
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(x, area.top()), Vec2::new(width, HEIGHT)),
        2.0,
        palette.drop.gamma_multiply(0.4),
    );
    let galley = painter.layout_no_wrap(
        drop_text(sections, index, place, copy),
        label_font(ui.style()),
        palette.strong,
    );
    let size = galley.size() + Vec2::new(10.0, 6.0);
    let left = (pointer.x + 12.0).min(area.right() - size.x);
    let label = Rect::from_min_size(Pos2::new(left, area.top() + HEIGHT + 4.0), size);
    painter.rect_filled(label, 3.0, palette.panel);
    painter.rect_stroke(
        label,
        3.0,
        palette.stroke(1.0, palette.drop),
        StrokeKind::Inside,
    );
    painter.galley(label.min + Vec2::new(5.0, 3.0), galley, palette.strong);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sections() -> Vec<Section> {
        [("Verse", 0.0, 100.0), ("Drop", 100.0, 300.0)]
            .map(|(name, start, end)| Section {
                name: name.into(),
                start,
                end,
            })
            .to_vec()
    }

    #[test]
    fn a_drop_goes_to_the_nearest_edge_and_the_text_tells_it() {
        let sections = sections();
        assert_eq!(nearest_place(&sections, 40.0), 0);
        assert_eq!(nearest_place(&sections, 180.0), 1);
        assert_eq!(nearest_place(&sections, 900.0), 2);
        assert_eq!(drop_text(&sections, 1, 0, false), "Move Drop before Verse");
        assert_eq!(drop_text(&sections, 0, 2, true), "Copy Verse to the end");
        assert_eq!(drop_text(&sections, 0, 1, false), "Stays here");
    }
}
