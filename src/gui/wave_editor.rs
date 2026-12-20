//! The wavetable editor window of Synth v2 and the 3D view of a table.
//!
//! The window edits the user table of one oscillator: draw a frame
//! (freehand, a line or a curve), the level and the phase of each
//! harmonic, formula frames, key frames with a morph between them,
//! normalize, remove DC, add, copy and remove frames, the harmonic stretch
//! and the remap curve of the oscillator. A drag changes a copy of the
//! frame (the draft) and sends one edit when the mouse button goes up, so
//! each edit is one undo step. The controller makes the band-limited copies
//! in the window thread, the audio thread gets them with the next graph.
//!
//! [`table_view`] draws the frames of a table one behind the other. It keeps
//! the lines in the egui memory and makes them again only for a new table
//! or a new size.

use std::collections::BTreeSet;
use std::sync::{Arc, Weak};

use eframe::egui::{
    self, ComboBox, DragValue, Id, Pos2, Rect, Response, RichText, Sense, Shape, Slider, Stroke,
    TextEdit, Ui, Vec2, pos2, vec2,
};
use sounder_core::wave::{FRAME_SIZE, TableData};
use sounder_dsp::wavedit::{
    self, EDIT_HARMONICS, Expr, FormulaFrames, MorphMode, STRETCH_RANGE, WaveEdit,
};
use sounder_dsp::wavefactory;
use sounder_engine::TrackId;
use sounder_ui::graphs;

use super::actions::Action;
use crate::controller::Controller;
use crate::controller::mods::ModOwner;
use crate::gui::info::Hint;

/// The size of the frame canvas in points.
const CANVAS: Vec2 = vec2(480.0, 180.0);

/// The size of the 3D view of the window in points.
const VIEW: Vec2 = vec2(300.0, 180.0);

/// The size of the harmonic bars in points.
const BARS: Vec2 = vec2(480.0, 120.0);

/// The size of the remap curve editor in points.
const REMAP: Vec2 = vec2(140.0, 140.0);

/// The part of the bar area for the levels: the phases use the rest.
const LEVEL_PART: f32 = 0.68;

/// The most frames that a 3D view draws.
const VIEW_SLICES: usize = 48;

/// The points of each frame line in a 3D view.
const VIEW_POINTS: usize = 96;

/// The distance in points from a remap point that grabs it.
const GRAB: f32 = 7.0;

/// The formula of a new window.
const FIRST_FORMULA: &str = "sin(2*pi*x) * (1 - y) + (2*x - 1) * y";

/// A drawing tool of the frame canvas.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Tool {
    /// Freehand: the samples follow the mouse.
    #[default]
    Draw,
    /// A straight line from the press to the mouse.
    Line,
    /// A curve from the press to the mouse with the bend of the window.
    Curve,
}

/// A frame that a drag changes: it becomes one edit at the end of the drag.
struct Draft {
    frame: usize,
    /// The frame before the drag.
    original: Vec<f32>,
    samples: Vec<f32>,
    /// The first and the last mouse place: `[x 0 to 1, value]`.
    start: [f32; 2],
    last: [f32; 2],
}

/// The state of the wavetable editor window.
pub struct WaveEditorUi {
    /// The track and the oscillator (from 0) of the open window, or `None`.
    target: Option<(TrackId, usize)>,
    frame: usize,
    tool: Tool,
    bend: f32,
    keys: BTreeSet<usize>,
    formula: String,
    formula_frames: usize,
    spectral: bool,
    morph_frames: usize,
    stretch: f32,
    draft: Option<Draft>,
    /// The remap points during a drag and the index of the moving point.
    remap_draft: Option<(Vec<[f32; 2]>, usize)>,
}

impl Default for WaveEditorUi {
    fn default() -> Self {
        Self {
            target: None,
            frame: 0,
            tool: Tool::Draw,
            bend: 0.5,
            keys: BTreeSet::new(),
            formula: FIRST_FORMULA.to_owned(),
            formula_frames: 64,
            spectral: true,
            morph_frames: 64,
            stretch: 1.0,
            draft: None,
            remap_draft: None,
        }
    }
}

impl WaveEditorUi {
    /// Open the window for oscillator `osc` (from 0) of the Synth v2 of `track`.
    pub fn open(&mut self, track: TrackId, osc: usize) {
        if self.target != Some((track, osc)) {
            *self = Self {
                target: Some((track, osc)),
                formula: std::mem::take(&mut self.formula),
                ..Self::default()
            };
        }
    }

    /// Give the track and the oscillator of the open window.
    #[cfg(test)]
    pub fn target(&self) -> Option<(TrackId, usize)> {
        self.target
    }

    /// Show the window if it is open. It closes when the synth is gone.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        controller: &Controller,
        actions: &mut Vec<Action>,
    ) {
        let Some((track, osc)) = self.target else {
            return;
        };
        let Ok(waves) = controller.waves(ModOwner::Track(track)) else {
            self.target = None;
            return;
        };
        let table = waves.tables[osc].clone();
        let remap = waves.remaps[osc].clone();
        let count = table.as_ref().map_or(1, |t| t.frame_count());
        self.frame = self.frame.min(count - 1);
        self.keys.retain(|&k| k < count);
        let name = controller
            .project()
            .track(track)
            .map_or_else(String::new, |t| t.name.clone());
        let mut open = true;
        egui::Window::new(format!("Wavetable editor · {name} · Osc {}", osc + 1))
            .id(Id::unique("wavetable editor"))
            .open(&mut open)
            .resizable(false)
            .show(ctx, |ui| {
                let editor = Editor {
                    track,
                    osc,
                    table: table.as_ref(),
                    count,
                };
                self.header(ui, &editor, actions);
                ui.separator();
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        self.tools(ui);
                        self.canvas(ui, &editor, actions);
                        self.bars(ui, &editor, actions);
                    });
                    ui.vertical(|ui| {
                        self.view(ui, &editor);
                        ui.add_space(4.0);
                        self.remap_editor(ui, &editor, &remap, actions);
                    });
                });
                ui.separator();
                self.formula_row(ui, &editor, actions);
                self.morph_row(ui, &editor, actions);
            });
        if !open {
            self.target = None;
        }
    }

    /// Show the table name, the factory menu, the frame choice and the frame buttons.
    fn header(&mut self, ui: &mut Ui, editor: &Editor, actions: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            let text = editor.table.map_or_else(
                || "No user table: draw a frame, type a formula or pick a factory table".to_owned(),
                |t| format!("{} · {} frames", t.name, t.frame_count()),
            );
            ui.label(RichText::new(text).strong());
            factory_menu(ui, editor.track, editor.osc, actions);
        });
        ui.horizontal(|ui| {
            ui.label("Frame");
            if ui.small_button("◀").hint("The frame before").clicked() {
                self.frame = self.frame.saturating_sub(1);
            }
            let mut number = self.frame + 1;
            ui.add(DragValue::new(&mut number).range(1..=editor.count))
                .hint("The frame that the canvas and the harmonic bars edit");
            self.frame = number - 1;
            if ui.small_button("▶").hint("The frame after").clicked() {
                self.frame = (self.frame + 1).min(editor.count - 1);
            }
            let mut key = self.keys.contains(&self.frame);
            if ui
                .checkbox(&mut key, "Key frame")
                .hint("Mark the frame as a key frame: the morph keeps it and makes the frames between the key frames")
                .changed()
            {
                if key {
                    self.keys.insert(self.frame);
                } else {
                    self.keys.remove(&self.frame);
                }
            }
            ui.separator();
            let has_table = editor.table.is_some();
            let frame = self.frame;
            let mut edit = |ui: &mut Ui, text: &str, hint: &str, edit: WaveEdit| {
                let clicked = ui
                    .add_enabled(has_table, egui::Button::new(text).small())
                    .hint(hint)
                    .clicked();
                if clicked {
                    actions.push(Action::EditWavetable(editor.track, editor.osc, edit));
                }
                clicked
            };
            if edit(ui, "Add", "Put a sine frame after this frame", WaveEdit::AddFrame(frame)) {
                self.shift_keys(frame, 1);
                self.frame += 1;
            }
            if edit(ui, "Copy", "Put a copy of this frame after it", WaveEdit::DuplicateFrame(frame)) {
                self.shift_keys(frame, 1);
                self.frame += 1;
            }
            if edit(ui, "Remove", "Remove this frame", WaveEdit::RemoveFrame(frame)) {
                self.keys.remove(&frame);
                self.shift_keys(frame, -1);
            }
            edit(ui, "Normalize", "Bring the peak of each frame to 100 %", WaveEdit::Normalize);
            edit(ui, "Remove DC", "Remove the DC part (the mean) of each frame", WaveEdit::RemoveDc);
        });
    }

    /// Move the key frames after `frame` by `by` frames.
    fn shift_keys(&mut self, frame: usize, by: isize) {
        self.keys = self
            .keys
            .iter()
            .map(|&k| {
                if k > frame {
                    k.saturating_add_signed(by)
                } else {
                    k
                }
            })
            .collect();
    }

    /// Show the tool choice of the canvas.
    fn tools(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            for (tool, text, hint) in [
                (
                    Tool::Draw,
                    "Draw",
                    "Drag on the frame: the wave follows the mouse",
                ),
                (
                    Tool::Line,
                    "Line",
                    "Drag on the frame: a straight line from the press to the mouse",
                ),
                (
                    Tool::Curve,
                    "Curve",
                    "Drag on the frame: a curve from the press to the mouse with the bend",
                ),
            ] {
                if ui
                    .selectable_label(self.tool == tool, text)
                    .hint(hint)
                    .clicked()
                {
                    self.tool = tool;
                }
            }
            ui.add_enabled(
                self.tool == Tool::Curve,
                Slider::new(&mut self.bend, -1.0..=1.0).text("Bend"),
            )
            .hint("The bend of the curve: above 0 slow at the start, below 0 slow at the end");
        });
    }

    /// Give the samples of the frame that the canvas and the bars show.
    fn shown_frame(&self, editor: &Editor) -> Vec<f32> {
        match &self.draft {
            Some(draft) if draft.frame == self.frame => draft.samples.clone(),
            _ => editor.frame(self.frame),
        }
    }

    /// Start a draft of the shown frame at the mouse place `at`.
    fn start_draft(&mut self, editor: &Editor, at: [f32; 2]) {
        let original = editor.frame(self.frame);
        self.draft = Some(Draft {
            frame: self.frame,
            samples: original.clone(),
            original,
            start: at,
            last: at,
        });
    }

    /// Send the draft as one edit.
    fn finish_draft(&mut self, editor: &Editor, actions: &mut Vec<Action>) {
        if let Some(draft) = self.draft.take()
            && draft.samples != draft.original
        {
            actions.push(Action::EditWavetable(
                editor.track,
                editor.osc,
                WaveEdit::SetFrame {
                    frame: draft.frame,
                    samples: draft.samples,
                },
            ));
        }
    }

    /// Show the frame canvas: a drag draws with the tool.
    fn canvas(&mut self, ui: &mut Ui, editor: &Editor, actions: &mut Vec<Action>) {
        let samples = self.shown_frame(editor);
        let points: Vec<f32> = (0..CANVAS.x as usize)
            .map(|n| samples[n * FRAME_SIZE / CANVAS.x as usize])
            .collect();
        let marker = self.keys.contains(&self.frame).then_some(0.0);
        let response = graphs::cycle(ui, CANVAS, &points, marker).hint(
            "The frame. Drag to draw with the tool. The mouse button up makes one undo step.",
        );
        let rect = response.rect;
        let place = |pos: Pos2| {
            let half = rect.height() / 2.0 - 3.0;
            [
                ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0),
                // The canvas shows -1.2 to 1.2 (see `graphs::cycle`).
                ((rect.center().y - pos.y) / half * 1.2).clamp(-1.0, 1.0),
            ]
        };
        if response.drag_started()
            && let Some(pos) = response.interact_pointer_pos()
        {
            self.start_draft(editor, place(pos));
        }
        if response.dragged()
            && let (Some(pos), Some(draft)) = (response.interact_pointer_pos(), &mut self.draft)
        {
            let at = place(pos);
            match self.tool {
                Tool::Draw => wavedit::draw_line(&mut draft.samples, draft.last, at),
                Tool::Line | Tool::Curve => {
                    draft.samples.clone_from(&draft.original);
                    let bend = if self.tool == Tool::Curve {
                        self.bend
                    } else {
                        0.0
                    };
                    wavedit::draw_curve(&mut draft.samples, draft.start, at, bend);
                }
            }
            draft.last = at;
        }
        if response.drag_stopped() {
            self.finish_draft(editor, actions);
        }
    }

    /// Show the level (above) and the phase (below) of the harmonics 1 to
    /// [`EDIT_HARMONICS`] of the frame. A drag sets them.
    fn bars(&mut self, ui: &mut Ui, editor: &Editor, actions: &mut Vec<Action>) {
        let samples = self.shown_frame(editor);
        let harmonics = wavedit::harmonics(&samples, EDIT_HARMONICS);
        let (rect, response) = ui.allocate_exact_size(BARS, Sense::drag());
        let response = response.hint(
            "The harmonics 1 to 64 of the frame: the level above (a square root scale), the phase below. Drag to set them.",
        );
        let painter = ui.painter_at(rect);
        let visuals = ui.visuals();
        painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
        let levels = Rect::from_min_size(rect.min, vec2(rect.width(), rect.height() * LEVEL_PART));
        let phases = Rect::from_min_max(pos2(rect.left(), levels.bottom() + 2.0), rect.max);
        let grid = Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color);
        painter.line_segment([phases.left_top(), phases.right_top()], grid);
        painter.line_segment([phases.left_center(), phases.right_center()], grid);
        let width = rect.width() / EDIT_HARMONICS as f32;
        let color = visuals.selection.stroke.color;
        for (n, [level, phase]) in harmonics.iter().enumerate() {
            let left = rect.left() + n as f32 * width;
            // A square root scale shows the weak harmonics too.
            let top = levels.bottom() - levels.height() * level.clamp(0.0, 1.0).sqrt();
            painter.rect_filled(
                Rect::from_min_max(
                    pos2(left + 1.0, top),
                    pos2(left + width - 1.0, levels.bottom()),
                ),
                0.0,
                color,
            );
            if *level > 1e-3 {
                let y = phases.center().y - phases.height() / 2.0 * phase / std::f32::consts::PI;
                painter.line_segment(
                    [pos2(left + 1.0, y), pos2(left + width - 1.0, y)],
                    Stroke::new(2.0, color),
                );
            }
        }
        if response.drag_started()
            && let Some(pos) = response.interact_pointer_pos()
        {
            self.start_draft(editor, [0.0, 0.0]);
            // The press decides the row of the whole drag: level or phase.
            if let Some(draft) = &mut self.draft {
                draft.start = [0.0, if levels.contains(pos) { 1.0 } else { 0.0 }];
            }
        }
        if response.dragged()
            && let (Some(pos), Some(draft)) = (response.interact_pointer_pos(), &mut self.draft)
        {
            let harmonic = (((pos.x - rect.left()) / width) as usize).min(EDIT_HARMONICS - 1) + 1;
            let [level, phase] = harmonics[harmonic - 1];
            if draft.start[1] > 0.5 {
                let level = ((levels.bottom() - pos.y) / levels.height())
                    .clamp(0.0, 1.0)
                    .powi(2);
                wavedit::set_harmonic(&mut draft.samples, harmonic, level, phase);
            } else {
                let turn = ((phases.center().y - pos.y) / (phases.height() / 2.0)).clamp(-1.0, 1.0);
                wavedit::set_harmonic(
                    &mut draft.samples,
                    harmonic,
                    level,
                    turn * std::f32::consts::PI,
                );
            }
        }
        if response.drag_stopped() {
            self.finish_draft(editor, actions);
        }
    }

    /// Show the 3D view of the table. A click selects a frame.
    fn view(&mut self, ui: &mut Ui, editor: &Editor) {
        let count = editor.count;
        let place = |frame: usize| {
            if count > 1 {
                frame as f32 / (count - 1) as f32
            } else {
                0.0
            }
        };
        let marks: Vec<f32> = self.keys.iter().map(|&k| place(k)).collect();
        let key = ViewKey::new(editor.table, 0);
        let response = table_view(
            ui,
            VIEW,
            Id::unique(("wavetable editor view", editor.track.0, editor.osc)),
            key,
            &|| editor.slices(),
            Some(place(self.frame)),
            &marks,
        )
        .hint("The frames of the table, the first in front. Click a frame to edit it. The marks show the key frames.");
        if response.clicked()
            && let Some(pos) = response.interact_pointer_pos()
        {
            let depth = view_depth(response.rect, pos);
            self.frame = (depth * (count - 1) as f32).round() as usize;
        }
    }

    /// Show the remap curve editor of the oscillator. A drag moves a point
    /// or adds one, a right-click removes a point.
    fn remap_editor(
        &mut self,
        ui: &mut Ui,
        editor: &Editor,
        remap: &[[f32; 2]],
        actions: &mut Vec<Action>,
    ) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Remap curve").small().strong())
                .hint("The curve of the warp \"Remap\": it maps the phase of the cycle");
            if ui
                .add_enabled(!remap.is_empty(), egui::Button::new("Off").small())
                .hint("Remove the curve: the Remap warp does not change the phase")
                .clicked()
            {
                actions.push(Action::SetRemap(editor.track, editor.osc, Vec::new()));
            }
        });
        let (rect, response) = ui.allocate_exact_size(REMAP, Sense::click_and_drag());
        let response = response.hint(
            "Drag on the square to add a point or move it. Right-click a point to remove it.",
        );
        let points = self
            .remap_draft
            .as_ref()
            .map_or_else(|| remap.to_vec(), |(points, _)| points.clone());
        let to_screen = |p: [f32; 2]| {
            pos2(
                rect.left() + p[0] * rect.width(),
                rect.bottom() - p[1] * rect.height(),
            )
        };
        let to_curve = |pos: Pos2| {
            [
                ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0),
                ((rect.bottom() - pos.y) / rect.height()).clamp(0.0, 1.0),
            ]
        };
        let painter = ui.painter_at(rect);
        let visuals = ui.visuals();
        painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
        let weak = Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color);
        painter.line_segment([rect.left_bottom(), rect.right_top()], weak);
        let color = visuals.selection.stroke.color;
        if let (Some(first), Some(last)) = (points.first(), points.last()) {
            let line: Vec<Pos2> = std::iter::once([0.0, first[1]])
                .chain(points.iter().copied())
                .chain(std::iter::once([1.0, last[1]]))
                .map(to_screen)
                .collect();
            painter.add(Shape::line(line, Stroke::new(1.5, color)));
            for point in &points {
                painter.circle_filled(to_screen(*point), 3.5, visuals.strong_text_color());
            }
        }
        let nearest = |pos: Pos2| {
            points
                .iter()
                .enumerate()
                .map(|(n, p)| (n, to_screen(*p).distance(pos)))
                .filter(|(_, distance)| *distance <= GRAB)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(n, _)| n)
        };
        if response.secondary_clicked()
            && let Some(n) = response.interact_pointer_pos().and_then(nearest)
        {
            let mut points = points.clone();
            points.remove(n);
            actions.push(Action::SetRemap(editor.track, editor.osc, points));
            return;
        }
        if response.drag_started()
            && let Some(pos) = response.interact_pointer_pos()
        {
            let mut points = points.clone();
            let index = nearest(pos).unwrap_or_else(|| {
                let point = to_curve(pos);
                let at = points.partition_point(|p| p[0] <= point[0]);
                points.insert(at, point);
                at
            });
            self.remap_draft = Some((points, index));
        }
        if response.dragged()
            && let (Some(pos), Some((points, index))) =
                (response.interact_pointer_pos(), &mut self.remap_draft)
        {
            // A point stays between its neighbors: the curve keeps the order of `x`.
            let low = index.checked_sub(1).map_or(0.0, |n| points[n][0]);
            let high = points.get(*index + 1).map_or(1.0, |p| p[0]);
            let [x, y] = to_curve(pos);
            points[*index] = [x.clamp(low, high), y];
        }
        if response.drag_stopped()
            && let Some((points, _)) = self.remap_draft.take()
        {
            actions.push(Action::SetRemap(editor.track, editor.osc, points));
        }
    }

    /// Show the formula field and its buttons.
    fn formula_row(&mut self, ui: &mut Ui, editor: &Editor, actions: &mut Vec<Action>) {
        let parsed = Expr::parse(&self.formula);
        ui.horizontal(|ui| {
            ui.label("Formula");
            ui.add(
                TextEdit::singleline(&mut self.formula)
                    .code_editor()
                    .desired_width(420.0),
            )
            .hint("x: the phase (0 to 1). y: the frame position (0 to 1). Functions: sin cos tan abs sign floor min max pow exp log sqrt select. Names: pi e rand. Operators: + - * / % ^ < <= > >= == != && || ! and c ? a : b.");
            let ok = parsed.is_ok();
            if ui
                .add_enabled(ok, egui::Button::new("To frame"))
                .hint("Fill this frame with the formula. y is the position of the frame.")
                .clicked()
            {
                actions.push(Action::EditWavetable(
                    editor.track,
                    editor.osc,
                    WaveEdit::Formula {
                        text: self.formula.clone(),
                        frames: FormulaFrames::One(self.frame),
                    },
                ));
            }
            if ui
                .add_enabled(ok, egui::Button::new("New table"))
                .hint("Make a new table of this number of frames from the formula")
                .clicked()
            {
                actions.push(Action::EditWavetable(
                    editor.track,
                    editor.osc,
                    WaveEdit::Formula {
                        text: self.formula.clone(),
                        frames: FormulaFrames::Table(self.formula_frames),
                    },
                ));
                self.keys.clear();
                self.frame = 0;
            }
            ui.add(DragValue::new(&mut self.formula_frames).range(1..=256).suffix(" frames"))
                .hint("The number of frames of the new table");
        });
        if let Err(error) = parsed {
            ui.colored_label(ui.visuals().error_fg_color, error.to_string());
        }
    }

    /// Show the morph and the harmonic stretch.
    fn morph_row(&mut self, ui: &mut Ui, editor: &Editor, actions: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            let keys: Vec<String> = self.keys.iter().map(|k| (k + 1).to_string()).collect();
            let text = if keys.is_empty() {
                "Keys: none".to_owned()
            } else {
                format!("Keys: {}", keys.join(", "))
            };
            ui.label(text)
                .hint("The key frames. Mark them with \"Key frame\" or the dot.");
            ComboBox::from_id_salt("wavetable morph mode")
                .selected_text(if self.spectral { "Spectral" } else { "Crossfade" })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.spectral, false, "Crossfade")
                        .hint("A crossfade of the samples: the harmonics fade in and out");
                    ui.selectable_value(&mut self.spectral, true, "Spectral")
                        .hint("A crossfade of the level and the phase of each harmonic");
                });
            ui.add(DragValue::new(&mut self.morph_frames).range(2..=256).suffix(" frames"))
                .hint("The number of frames after the morph");
            let can = editor.table.is_some() && !self.keys.is_empty();
            if ui
                .add_enabled(can, egui::Button::new("Morph"))
                .hint("Keep the key frames and make the frames between them")
                .why("Mark one key frame or more first")
                .clicked()
            {
                let mode = if self.spectral {
                    MorphMode::Spectral
                } else {
                    MorphMode::Crossfade
                };
                let keys: Vec<usize> = self.keys.iter().copied().collect();
                actions.push(Action::EditWavetable(
                    editor.track,
                    editor.osc,
                    WaveEdit::Morph {
                        keys,
                        frames: self.morph_frames,
                        mode,
                    },
                ));
                // The keys move to the same relative place, as the morph puts them.
                let (old, new) = (editor.count, self.morph_frames);
                self.keys = self
                    .keys
                    .iter()
                    .map(|&k| {
                        if old > 1 {
                            (k as f32 * (new - 1) as f32 / (old - 1) as f32).round() as usize
                        } else {
                            0
                        }
                    })
                    .collect();
                self.frame = 0;
            }
            ui.separator();
            ui.add(Slider::new(&mut self.stretch, STRETCH_RANGE.0..=STRETCH_RANGE.1).text("Stretch"))
                .hint("The harmonic stretch of the last frame");
            if ui
                .add_enabled(editor.table.is_some(), egui::Button::new("Apply"))
                .hint("Stretch the distances between the harmonics: from 0 on the first frame to the amount on the last frame. A table of one frame becomes 64 frames.")
                .clicked()
            {
                actions.push(Action::EditWavetable(
                    editor.track,
                    editor.osc,
                    WaveEdit::Stretch(self.stretch),
                ));
            }
        });
    }
}

/// The table of the open window.
struct Editor<'a> {
    track: TrackId,
    osc: usize,
    table: Option<&'a Arc<TableData>>,
    count: usize,
}

impl Editor<'_> {
    /// Give the samples of frame `frame` (silence without a table).
    fn frame(&self, frame: usize) -> Vec<f32> {
        self.table
            .map_or_else(|| vec![0.0; FRAME_SIZE], |t| t.frame(frame).to_vec())
    }

    /// Give the lines of the 3D view: at most [`VIEW_SLICES`] frames.
    fn slices(&self) -> Vec<Vec<f32>> {
        let Some(table) = self.table else {
            return vec![vec![0.0; VIEW_POINTS]];
        };
        let slices = table.frame_count().min(VIEW_SLICES);
        (0..slices)
            .map(|n| {
                let frame = if slices > 1 {
                    n * (table.frame_count() - 1) / (slices - 1)
                } else {
                    0
                };
                let samples = table.frame(frame);
                (0..VIEW_POINTS)
                    .map(|p| samples[p * FRAME_SIZE / VIEW_POINTS])
                    .collect()
            })
            .collect()
    }
}

/// Show the factory tables in a menu, by group. A click puts the table on oscillator `osc`.
pub fn factory_menu(ui: &mut Ui, track: TrackId, osc: usize, actions: &mut Vec<Action>) {
    ui.menu_button(RichText::new("Factory").small(), |ui| {
        let mut group = "";
        for (name, of) in wavefactory::names() {
            if of != group {
                if !group.is_empty() {
                    ui.separator();
                }
                ui.label(RichText::new(of).small().weak());
                group = of;
            }
            if ui.button(name).clicked() {
                actions.push(Action::FactoryWavetable(track, osc, name.to_owned()));
                ui.close();
            }
        }
    })
    .response
    .hint("Put a factory wavetable on the oscillator: shapes, harmonics, vowels, FM, sync, digital, noise and drive tables");
}

/// What a 3D view shows: a user table (or none) and a key of the other
/// settings. The weak reference keeps the address of the table in use, so a
/// new table never gets the address of a table in the cache.
#[derive(Clone)]
pub struct ViewKey {
    table: Option<Weak<TableData>>,
    settings: u64,
}

impl ViewKey {
    /// Make the key of `table` with the settings key `settings`.
    pub fn new(table: Option<&Arc<TableData>>, settings: u64) -> Self {
        Self {
            table: table.map(Arc::downgrade),
            settings,
        }
    }

    /// Tell if both keys show the same content.
    fn same(&self, other: &Self) -> bool {
        let tables = match (&self.table, &other.table) {
            (Some(a), Some(b)) => a.ptr_eq(b),
            (None, None) => true,
            _ => false,
        };
        tables && self.settings == other.settings
    }
}

/// The lines of a 3D view in the egui memory: the key of the content, the
/// size and the points of each frame from the back to the front.
type ViewCache = Arc<(ViewKey, [u32; 2], Vec<Vec<Pos2>>)>;

/// The part of the width that a frame line takes: the rest is the depth.
const VIEW_FRAME_WIDTH: f32 = 0.7;

/// The part of the height that the depth takes.
const VIEW_DEPTH: f32 = 0.45;

/// Draw the frames of a table one behind the other in `size`: the first
/// frame in front at the bottom left, the last at the top right.
///
/// `slices` gives the frames (values from -1 to 1) and runs only when `key`
/// (the content) or the size changes. The frame at the depth `highlight` (0
/// to 1) gets the strong color. `marks` are depths with a mark at the side.
/// The response senses clicks: [`view_depth`] gives the depth of a click.
pub fn table_view(
    ui: &mut Ui,
    size: Vec2,
    id: Id,
    key: ViewKey,
    slices: &dyn Fn() -> Vec<Vec<f32>>,
    highlight: Option<f32>,
    marks: &[f32],
) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals();
    painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
    let dims = [size.x as u32, size.y as u32];
    let cached = ui
        .data(|d| d.get_temp::<ViewCache>(id))
        .filter(|c| c.0.same(&key) && c.1 == dims);
    let cache = cached.unwrap_or_else(|| {
        let lines = view_lines(size, &slices());
        let cache: ViewCache = Arc::new((key, dims, lines));
        ui.data_mut(|d| d.insert_temp(id, Arc::clone(&cache)));
        cache
    });
    let lines = &cache.2;
    let color = visuals.selection.stroke.color;
    let strong = visuals.strong_text_color();
    let last = lines.len().saturating_sub(1).max(1) as f32;
    let chosen = highlight.map(|h| (h.clamp(0.0, 1.0) * last).round() as usize);
    let offset = rect.min.to_vec2();
    // From the back to the front: the front lines cover the back lines.
    for (n, line) in lines.iter().enumerate().rev() {
        let depth = n as f32 / last;
        let (stroke, width) = if chosen == Some(n) {
            (strong, 2.0)
        } else {
            (color.gamma_multiply(0.85 - 0.6 * depth), 1.0)
        };
        let points: Vec<Pos2> = line.iter().map(|p| *p + offset).collect();
        painter.add(Shape::line(points, Stroke::new(width, stroke)));
    }
    for depth in marks {
        let [x, y] = view_origin(rect.size(), *depth);
        let at = pos2(rect.left() + x - 6.0, rect.top() + y);
        painter.circle_filled(at, 2.5, strong);
    }
    response
}

/// Give the base point (left end, value 0) of the frame at `depth` in a view of `size`.
fn view_origin(size: Vec2, depth: f32) -> [f32; 2] {
    let amplitude = size.y * 0.2;
    let x = 8.0 + depth * size.x * (1.0 - VIEW_FRAME_WIDTH - 0.05);
    let y = size.y - amplitude - 4.0 - depth * size.y * VIEW_DEPTH;
    [x, y]
}

/// Give the points of the lines of `slices` in a view of `size`, from the rect origin.
fn view_lines(size: Vec2, slices: &[Vec<f32>]) -> Vec<Vec<Pos2>> {
    let last = slices.len().saturating_sub(1).max(1) as f32;
    let amplitude = size.y * 0.2;
    let width = size.x * VIEW_FRAME_WIDTH - 8.0;
    slices
        .iter()
        .enumerate()
        .map(|(n, values)| {
            let [x0, y0] = view_origin(size, n as f32 / last);
            let steps = values.len().saturating_sub(1).max(1) as f32;
            values
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    pos2(
                        x0 + width * i as f32 / steps,
                        y0 - amplitude * v.clamp(-1.2, 1.2),
                    )
                })
                .collect()
        })
        .collect()
}

/// Give the depth (0 to 1) of a click at `pos` on a view in `rect`.
pub fn view_depth(rect: Rect, pos: Pos2) -> f32 {
    let base = view_origin(rect.size(), 0.0)[1];
    ((rect.top() + base - pos.y) / (rect.height() * VIEW_DEPTH)).clamp(0.0, 1.0)
}

/// Give the key of the 3D view of an oscillator with the wave and table
/// steps `steps` and the user table `table`.
pub fn view_key(steps: [f32; 2], table: Option<&Arc<TableData>>) -> ViewKey {
    let settings = (u64::from(steps[0].to_bits()) << 32) | u64::from(steps[1].to_bits());
    ViewKey::new(table, settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_lines_go_from_the_front_to_the_back() {
        let size = vec2(300.0, 180.0);
        let lines = view_lines(size, &[vec![0.0, 1.0], vec![0.0, -1.0]]);
        assert_eq!(lines.len(), 2);
        // The back frame is higher and further right.
        assert!(lines[1][0].y < lines[0][0].y && lines[1][0].x > lines[0][0].x);
        // A value of 1 goes up.
        assert!(lines[0][1].y < lines[0][0].y);
        let rect = Rect::from_min_size(pos2(10.0, 20.0), size);
        let front = pos2(0.0, 20.0 + view_origin(size, 0.0)[1]);
        let back = pos2(0.0, 20.0 + view_origin(size, 1.0)[1]);
        assert!(view_depth(rect, front).abs() < 1e-4);
        assert!((view_depth(rect, back) - 1.0).abs() < 1e-4);
    }
}
