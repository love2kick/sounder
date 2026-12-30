//! The picture of the sound: the bands with their split lines and handles.

use eframe::egui::{self, CursorIcon, Pos2, Rect, Response, Sense, Ui, Vec2, pos2};
use sounder_dsp::effects::distortion::{self, BAND, Kind, STATE_MUTE};
use sounder_ui::graphs::{FrequencyAxes, FrequencyPlot};
use sounder_ui::handle::{self, GRIP, Tag};
use sounder_ui::wheel;

use super::{DRIVE_PER_DRAG, Panel};
use crate::controller::distortion::split_range;
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::shortcuts::KeyCommand;
use crate::gui::{label_mono, picture, small_mono};

/// The levels in dB at the top and at the bottom of the picture: the range
/// of the level of a band.
const RANGE: (f32, f32) = (12.0, -36.0);

/// The levels in dB with a line and a number.
const GRID_DB: [f32; 3] = [0.0, -12.0, -24.0];

/// The space around a handle and a split line that takes the pointer, in points.
const REACH: f32 = 2.0;

/// The drive in dB for one point of the wheel or of a drag.
const DRIVE_PER_POINT: f32 = 0.02;

/// The height of the bar of the highest drive in points.
pub(super) const DRIVE_BAR: f32 = 10.0;

impl Panel<'_> {
    /// Show the picture with the bands, the split lines and the handles.
    pub(super) fn picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let rate = self.parts.controller.sample_rate().unwrap_or(48_000) as f32;
        let selected = self.selected(ui.ctx());
        let spectrum = self.parts.controller.spectrum(self.parts.id);
        let level = spectrum.map(|s| move |hz: f32, width: f32| s.level_at(hz, width, rate));
        let plot = FrequencyPlot {
            sense: Sense::click(),
            labels: Some(small_mono(ui.style())),
            levels: &GRID_DB,
            foot: DRIVE_BAR,
            spectrum: level.as_ref().map(|f| f as &dyn Fn(f32, f32) -> f32),
            ..FrequencyPlot::new(size, RANGE)
        };
        let is_muted = self.state(selected) == STATE_MUTE;
        let (response, axes) = plot.show(ui, |hz| {
            if is_muted {
                // Under the picture: the band gives no sound.
                2.0 * RANGE.1
            } else {
                self.response.band_db(selected, hz)
            }
        });
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), "Distortion picture")
        });
        if ui.is_rect_visible(axes.rect) {
            self.areas(ui, &axes, selected);
        }
        self.pointer(ui, &response, &axes, actions);
        response.context_menu(|ui| {
            let hz = ui.data(|d| d.get_temp::<f32>(self.part_id("menu place", 0)));
            let hz = hz.unwrap_or_else(|| self.center(selected));
            self.band_menu(
                ui,
                (self.band_at(hz), hz),
                Some(KeyCommand::AddPoint),
                actions,
            );
        });
        response.hint(
            "Double-click a band to split it. Wheel: drive. Right-click for the menu. The filled \
             area at the back is the spectrum after the device. The bar at the bottom of a band \
             is its drive.",
        );

        for n in 0..self.response.splits().len() {
            self.split_line(ui, &axes, n, actions);
        }
        self.handles(ui, &axes, selected, actions);
    }

    /// Do the clicks and the wheel on the picture: select a band, split it, change its drive.
    fn pointer(
        &self,
        ui: &Ui,
        response: &Response,
        axes: &FrequencyAxes,
        actions: &mut Vec<Action>,
    ) {
        let pointed = |at: Pos2| axes.hz(at.x);
        if let Some(at) = response.interact_pointer_pos() {
            if response.double_clicked() {
                self.split(ui.ctx(), pointed(at), actions);
            } else if response.clicked() || response.secondary_clicked() {
                self.select(ui.ctx(), self.band_at(pointed(at)));
            }
            if response.secondary_clicked() {
                ui.data_mut(|d| d.insert_temp(self.part_id("menu place", 0), pointed(at)));
            }
        }
        let wheel = wheel::turn_points(ui, response, self.part_id("wheel", 0));
        if wheel != 0.0
            && let Some(at) = response.hover_pos()
        {
            let n = self.band_at(pointed(at));
            self.select(ui.ctx(), n);
            actions.extend(self.roll_drive(ui, n, wheel * DRIVE_PER_POINT));
        }
    }

    /// Show the handles of the bands, and the values of the one under the pointer.
    fn handles(&self, ui: &Ui, axes: &FrequencyAxes, selected: usize, actions: &mut Vec<Action>) {
        // The selected handle is the last one: it is on top.
        let others = (0..self.count()).filter(|n| *n != selected);
        let mut tag = None;
        for n in others.chain([selected]) {
            let (grip, hot) = self.handle(ui, axes, n, n == selected, actions);
            if hot {
                tag = Some((n, grip));
            }
        }
        if let Some((n, grip)) = tag {
            let drive = if self.kind(n) == Kind::Clean {
                String::new()
            } else {
                format!(" · drive {}", self.parts.text(BAND[n].drive))
            };
            let level = self.parts.text(BAND[n].level);
            let text = format!("{}{drive} · level {level}", self.kind(n).name());
            self.tag(ui, axes, grip, text);
        }
    }

    /// Show a text under a handle, or above it near the bottom of the picture.
    fn tag(&self, ui: &Ui, axes: &FrequencyAxes, grip: Rect, text: String) {
        let tag = Tag::new(ui, text, label_mono(ui.style()));
        let size = tag.size();
        let below = grip.bottom() + 5.0;
        let y = if below + size.y < axes.rect.bottom() - DRIVE_BAR {
            below
        } else {
            grip.top() - 5.0 - size.y
        };
        let at = pos2(grip.center().x - size.x / 2.0, y);
        tag.paint(ui, &ui.painter_at(axes.rect), axes.rect, at);
    }

    /// Show the line of split `n` with its handle, and move it with a drag.
    fn split_line(&self, ui: &Ui, axes: &FrequencyAxes, n: usize, actions: &mut Vec<Action>) {
        let splits = self.response.splits();
        let line = picture::split_line(
            ui,
            axes,
            self.part_id("split", n),
            splits[n],
            || format!("Split {} line", n + 1),
            || self.parts.infos[distortion::SPLIT].to_normalized(splits[n]),
        );
        if let Some(hz) = line.hz {
            let (low, high) = split_range(splits, n);
            // Two lines can be so near that the range is empty: the line stays.
            if low <= high {
                let hz = (self.parts).settle(ui, distortion::SPLIT + n, hz.clamp(low, high));
                // A mark must not bring the line over its neighbor.
                actions.push(self.parts.set(distortion::SPLIT + n, hz.clamp(low, high)));
            }
        }
        let split = [distortion::SPLIT + n];
        (self.parts).learn_menu(&line.response, &split, actions, |ui, actions| {
            if ui
                .button("Remove")
                .hint("Remove the line: the band above it joins the band below it")
                .clicked()
            {
                self.remove(ui.ctx(), n + 1, actions);
                ui.close();
            }
        });
        let value = || self.parts.infos[distortion::SPLIT].format(splits[n]);
        if line.hot {
            self.tag(ui, axes, line.grip, value());
        }
        line.response.hint_with(|| {
            format!(
                "Split between band {} and band {}: {}\nDrag: frequency. Shift: fine steps. \
                 Right-click: remove.",
                n + 1,
                n + 2,
                value()
            )
        });
    }

    /// Give the box of the handle of band `n`.
    pub(super) fn grip_box(&self, axes: &FrequencyAxes, n: usize) -> Rect {
        let at = axes.point(self.center(n), self.parts.values[BAND[n].level]);
        let room = axes.rect.shrink2(GRIP / 2.0);
        Rect::from_center_size(room.clamp(at), GRIP)
    }

    /// Show the handle of band `n` and change its level with a drag. Give its
    /// box and tell if the pointer has it.
    fn handle(
        &self,
        ui: &Ui,
        axes: &FrequencyAxes,
        n: usize,
        selected: bool,
        actions: &mut Vec<Action>,
    ) -> (Rect, bool) {
        let place = &BAND[n];
        let at = axes.point(self.center(n), self.parts.values[place.level]);
        let grip = self.grip_box(axes, n);
        let id = self.part_id("handle", n);
        let response = ui.interact(grip.expand(REACH), id, Sense::click_and_drag());
        response.widget_info(|| {
            let info = &self.parts.infos[place.level];
            let position = f64::from(info.to_normalized(self.parts.values[place.level]));
            egui::WidgetInfo::slider(true, position, format!("Band {} handle", n + 1))
        });
        if response.clicked() || response.secondary_clicked() || response.drag_started() {
            self.select(ui.ctx(), n);
        }
        let wheel = wheel::turn_points(ui, &response, self.part_id("wheel", 0));
        if response.double_clicked() {
            // No undo step without a change.
            if self.parts.values[place.level] != 0.0 {
                actions.push(self.edit("Band level", vec![(place.level, 0.0)]));
            }
        } else if wheel != 0.0 {
            actions.extend(self.roll_drive(ui, n, wheel * DRIVE_PER_POINT));
        } else if response.dragged() {
            if ui.input(|i| i.modifiers.alt) {
                // The handle stays: only the drive changes.
                let step = handle::drag_step(ui, &response);
                if step.y != 0.0 {
                    actions.extend(self.drag_drive(ui, n, -step.y * DRIVE_PER_DRAG));
                }
                handle::keep_place(ui, &response, at);
            } else if let Some(at) = handle::drag_place(ui, &response, at) {
                actions.extend(self.parts.drag_to(ui, place.level, axes.db(at.y)));
            }
        }
        let moves = [place.level, place.drive];
        (self.parts).learn_menu(&response, &moves, actions, |ui, actions| {
            self.band_menu(ui, (n, self.center(n)), None, actions);
        });
        let hot = response.hovered() || response.dragged();
        self.band_box(ui, &ui.painter_at(axes.rect), grip, n, (selected, hot));
        response
            .on_hover_and_drag_cursor(CursorIcon::ResizeVertical)
            .hint_with(|| {
                format!(
                    "Band {}: {}, drive {}, level {}\nDrag: level. Wheel or Alt and drag: drive. \
                     Shift: fine steps. Double-click: 0 dB. Right-click: type.",
                    n + 1,
                    self.kind(n).name(),
                    self.parts.text(place.drive),
                    self.parts.text(place.level),
                )
            });
        (grip, hot)
    }
}
