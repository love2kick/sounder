//! The note sequencer of Mono: the steps of the note lane of the Mod kit
//! (phase 110), under the modules of its one page (phase 114). A low panel
//! folds it into one row of step boxes ([`strip`]).
//!
//! Each step is a column: the note (semitones from the played key, a
//! vertical drag), the gate length (a click is a note or a rest, a
//! horizontal drag sets the length), the velocity (a vertical drag), and the
//! switches slide (S) and accent (A). Up to 16 steps go in one row. A drag
//! changes the lane at the release: one undo step for each drag. A frame
//! marks the step that plays now (phase 186).

use std::time::Duration;

use eframe::egui::{
    self, Align2, Color32, Id, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};
use sounder_engine::TrackId;
use sounder_modkit::performer::{MAX_NOTE, MAX_STEPS};
use sounder_modkit::{LaneDef, LaneMode, LaneSettings, ModPatch, Step};

use super::actions::{Action, InstrumentAction, SynthAction};
use super::mod_colors;
use crate::controller::Controller;
use crate::controller::mods::ModOwner;
use crate::gui::info::Hint;

/// The size of one step column in points.
const STEP: [f32; 2] = [26.0, 130.0];

/// The steps in one row.
const ROW: usize = 16;

/// The height of the note area of a step in points.
const NOTE_HEIGHT: f32 = 60.0;

/// The semitones of the note area: from -`SHOWN` to `SHOWN`.
const SHOWN: f32 = 24.0;

/// The height of the gate, velocity and switch cells in points.
const CELL: f32 = 12.0;

/// The step lengths of the lane, with their names: quarter notes per step.
const SYNCS: [(f32, &str); 5] = [
    (0.125, "1/32"),
    (0.25, "1/16"),
    (0.5, "1/8"),
    (1.0, "1/4"),
    (1.0 / 6.0, "1/16 T"),
];

/// The characters of the sync and length text of a lane: `1/16 T · 64 steps`.
const SYNC_TEXT_CHARS: usize = 17;

/// The drag of one step value that waits for the release.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Drag {
    step: usize,
    step_value: Step,
}

/// Show the note sequencer of the Mono of `track`.
pub fn show(ui: &mut Ui, controller: &Controller, track: TrackId, actions: &mut Vec<Action>) {
    let owner = ModOwner::Track(track);
    let Ok(place) = controller.mods(owner) else {
        return;
    };
    let mods = place.mods.into_owned();
    let Some(index) = mods
        .lanes
        .iter()
        .position(|l| l.settings.mode == LaneMode::Notes)
    else {
        no_lane(ui, owner, &mods, actions);
        return;
    };
    settings(ui, owner, &mods, index, actions);
    let playing = playing_step(ui, controller, track);
    steps(ui, owner, &mods, index, playing, actions);
}

/// The time between two frames while the sequencer plays: 30 frames a second.
const PLAY_FRAME: Duration = Duration::from_millis(33);

/// Give the step that the Mono of `track` plays now. While one plays, the window
/// draws again.
fn playing_step(ui: &Ui, controller: &Controller, track: TrackId) -> Option<usize> {
    let step = controller.live_step(track)?;
    ui.ctx().request_repaint_after(PLAY_FRAME);
    Some(step)
}

/// Mark the step in `rect` as the step that plays now.
fn playing_frame(ui: &Ui, rect: Rect) {
    let stroke = Stroke::new(2.0, ui.visuals().strong_text_color());
    ui.painter()
        .rect_stroke(rect, 2.0, stroke, StrokeKind::Inside);
}

/// The size of a step box of the folded sequencer in points.
const BOX: [f32; 2] = [22.0, 16.0];

/// Show the note sequencer of the Mono of `track` folded into one row: the
/// button `SEQ` and a box for each step. A click on a box switches the step
/// between a note and a rest. Give `true` when the user clicks `SEQ` (the
/// full sequencer opens or closes, `open` tells which one shows).
pub fn strip(
    ui: &mut Ui,
    controller: &Controller,
    track: TrackId,
    open: bool,
    actions: &mut Vec<Action>,
) -> bool {
    let owner = ModOwner::Track(track);
    let Ok(place) = controller.mods(owner) else {
        return false;
    };
    let mods = place.mods.into_owned();
    let lane = mods
        .lanes
        .iter()
        .position(|l| l.settings.mode == LaneMode::Notes);
    ui.horizontal(|ui| {
        let text = RichText::new(if open { "SEQ ▾" } else { "SEQ ▸" })
            .monospace()
            .strong();
        let toggle = ui
            .selectable_label(open, text)
            .hint(if open {
                "Fold the note sequencer into one row"
            } else {
                "Open the note sequencer: the note, the length, the velocity, slide and accent of each step"
            })
            .clicked();
        let Some(index) = lane else {
            ui.label(RichText::new("No note lane: SEQ ▸ adds one").small().weak());
            return toggle;
        };
        let lane = &mods.lanes[index];
        let color = mod_colors::kit(ui.visuals(), sounder_modkit::Source::Lane(index as u8));
        ui.spacing_mut().item_spacing.x = 2.0;
        let length = usize::from(lane.settings.length).min(ROW);
        let mut clicked = None;
        let playing = playing_step(ui, controller, track);
        for i in 0..length {
            let step = lane.steps.get(i).copied().unwrap_or_default();
            let (rect, response) = ui.allocate_exact_size(vec2(BOX[0], BOX[1]), Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::accesskit::Role::Button,
                    true,
                    step.gate > 0.0,
                    format!("Step {}", i + 1),
                )
            });
            let response = response.hint("Click: a note or a rest. Open the sequencer (SEQ) for the note and the length.");
            let visuals = ui.visuals();
            let rest = step.gate <= 0.0;
            let painter = ui.painter();
            painter.rect_filled(rect, 2.0, visuals.extreme_bg_color);
            if !rest {
                let height = (rect.height() - 2.0) * step.velocity.clamp(0.2, 1.0);
                let bar = Rect::from_min_max(
                    pos2(rect.left() + 1.0, rect.bottom() - 1.0 - height),
                    pos2(rect.right() - 1.0, rect.bottom() - 1.0),
                );
                painter.rect_filled(bar, 1.0, color.gamma_multiply(0.8));
            }
            let beat = i.is_multiple_of(4);
            painter.rect_stroke(
                rect,
                2.0,
                Stroke::new(if beat { 1.0 } else { 0.5 }, sounder_ui::widgets::dim_color(visuals)),
                StrokeKind::Inside,
            );
            if playing == Some(i) {
                playing_frame(ui, rect);
            }
            if !rest && step.note != 0 {
                painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    format!("{:+}", step.note),
                    super::small_mono(ui.style()),
                    visuals.strong_text_color(),
                );
            }
            if response.clicked() {
                let mut new = step;
                new.gate = if rest { 0.5 } else { 0.0 };
                clicked = Some((i, new));
            }
        }
        let text = format!("{} · {} steps", name_of(lane.settings.sync), length);
        sounder_ui::cell::small_value_text(ui, &text, SYNC_TEXT_CHARS);
        if let Some((i, step)) = clicked {
            let mut new = mods.clone();
            let steps = &mut new.lanes[index].steps;
            if steps.len() <= i {
                steps.resize(i + 1, Step::default());
            }
            steps[i] = step;
            actions.push(SynthAction::SetMods(owner, new).into());
        }
        toggle
    })
    .inner
}

/// Show the button that adds a note lane.
fn no_lane(ui: &mut Ui, owner: ModOwner, mods: &ModPatch, actions: &mut Vec<Action>) {
    ui.label(
        RichText::new("No note lane. The sequencer plays the first Mod kit lane in the note mode.")
            .small()
            .weak(),
    );
    let full = mods.lanes.len() >= sounder_modkit::source::MAX_LANES;
    let button = ui
        .add_enabled(!full, egui::Button::new("Add a note lane").small())
        .hint("Add a lane of 16 notes in 16th notes on the bars of the song, and switch the sequencer on");
    if button.clicked() {
        let mut new = mods.clone();
        new.lanes.push(LaneDef {
            settings: LaneSettings {
                retrigger: false,
                mode: LaneMode::Notes,
                ..LaneSettings::default()
            },
            steps: vec![Step::note(0, 0.5, false, false); 16],
        });
        actions.push(SynthAction::SetMods(owner, new).into());
        if let ModOwner::Track(track) = owner {
            actions
                .push(InstrumentAction::Param(track, sounder_mono::index::SEQUENCER, 1.0).into());
        }
    }
}

/// Show the length, the step length and the song sync of lane `index`.
fn settings(
    ui: &mut Ui,
    owner: ModOwner,
    mods: &ModPatch,
    index: usize,
    actions: &mut Vec<Action>,
) {
    let lane = &mods.lanes[index];
    let edit = |actions: &mut Vec<Action>, change: &dyn Fn(&mut LaneDef)| {
        let mut new = mods.clone();
        change(&mut new.lanes[index]);
        actions.push(SynthAction::SetMods(owner, new).into());
    };
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("Lane {}", index + 1)).small().strong());
        let mut length = usize::from(lane.settings.length);
        let drag = egui::DragValue::new(&mut length)
            .range(1..=MAX_STEPS)
            .suffix(" steps");
        // `64 steps`.
        if sounder_ui::cell::drag_box(ui, drag, 8)
            .hint("The number of steps that play")
            .changed()
        {
            edit(actions, &|l| {
                l.settings.length = length as u8;
                if l.steps.len() < length {
                    l.steps.resize(length, Step::note(0, 0.5, false, false));
                }
            });
        }
        let sync = lane.settings.sync;
        egui::ComboBox::from_id_salt(("seq sync", owner))
            .selected_text(name_of(sync))
            .width(64.0)
            .show_ui(ui, |ui| {
                for (beats, name) in SYNCS {
                    if ui.selectable_label(name == name_of(sync), name).clicked() {
                        edit(actions, &|l| l.settings.sync = beats);
                    }
                }
            })
            .response
            .hint("The length of one step");
        let mut song = !lane.settings.retrigger;
        if ui
            .checkbox(&mut song, "On the bars")
            .hint("On: the steps follow the song position while the transport plays. Off: the first key starts the lane at step 1.")
            .changed()
        {
            edit(actions, &|l| l.settings.retrigger = !song);
        }
    });
}

/// Give the name of the step length `sync` (see [`SYNCS`]).
fn name_of(sync: f32) -> &'static str {
    SYNCS
        .iter()
        .find(|(beats, _)| (beats - sync).abs() < 1e-4)
        .map_or("Free", |(_, name)| name)
}

/// Show the steps of lane `index` in rows of [`ROW`]. `playing` is the step that
/// plays now.
fn steps(
    ui: &mut Ui,
    owner: ModOwner,
    mods: &ModPatch,
    index: usize,
    playing: Option<usize>,
    actions: &mut Vec<Action>,
) {
    let lane = &mods.lanes[index];
    let length = usize::from(lane.settings.length);
    let drag_id = Id::unique(("seq step drag", owner));
    let mut drag = ui.data(|d| d.get_temp::<Drag>(drag_id));
    let mut released = None;
    let color = mod_colors::kit(ui.visuals(), sounder_modkit::Source::Lane(index as u8));
    for row in (0..length).step_by(ROW) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 1.0;
            for i in row..(row + ROW).min(length) {
                let saved = lane.steps.get(i).copied().unwrap_or_default();
                let shown = drag.filter(|d| d.step == i).map_or(saved, |d| d.step_value);
                let (rect, _) = ui.allocate_exact_size(vec2(STEP[0], STEP[1]), Sense::hover());
                let outcome = step_column(ui, rect, (owner, i), shown, color);
                if playing == Some(i) {
                    playing_frame(ui, rect);
                }
                match outcome {
                    Outcome::None => {}
                    Outcome::Dragging(step) => {
                        drag = Some(Drag {
                            step: i,
                            step_value: step,
                        })
                    }
                    Outcome::Released(step) | Outcome::Clicked(step) => {
                        drag = None;
                        if step != saved {
                            released = Some((i, step));
                        }
                    }
                }
            }
        });
    }
    ui.data_mut(|d| match drag {
        Some(drag) => {
            d.insert_temp(drag_id, drag);
        }
        None => d.remove::<Drag>(drag_id),
    });
    if let Some((i, step)) = released {
        let mut new = mods.clone();
        let steps = &mut new.lanes[index].steps;
        if steps.len() <= i {
            steps.resize(i + 1, Step::default());
        }
        steps[i] = step;
        actions.push(SynthAction::SetMods(owner, new).into());
    }
}

/// What the user did with one step column.
enum Outcome {
    None,
    /// A drag that goes on, with the step as it is now.
    Dragging(Step),
    /// The end of a drag.
    Released(Step),
    /// A click on a switch or the gate.
    Clicked(Step),
}

impl Outcome {
    /// Give the outcome of a drag of `part` that gives `step`.
    fn of_drag(part: &Response, step: Step) -> Self {
        if part.drag_stopped() {
            Self::Released(step)
        } else {
            Self::Dragging(step)
        }
    }
}

/// The parts of one step column on the screen.
struct ColumnPlace {
    column: Rect,
    /// The note area: 0 in the middle, a bar at the note.
    note: Rect,
    gate: Rect,
    velocity: Rect,
    slide: Rect,
    accent: Rect,
}

impl ColumnPlace {
    /// Give the parts of the column `rect`: the note area and the cells under it.
    fn of(rect: Rect) -> Self {
        let note = Rect::from_min_size(
            rect.left_top() + vec2(0.0, 10.0),
            vec2(rect.width(), NOTE_HEIGHT),
        );
        let mut top = note.bottom() + 2.0;
        let mut cell = |height: f32| {
            let r = Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width(), height));
            top += height + 2.0;
            r
        };
        Self {
            column: rect,
            note,
            gate: cell(CELL),
            velocity: cell(CELL + 2.0),
            slide: cell(CELL),
            accent: cell(CELL),
        }
    }

    /// Give the place of the note `note` from the top of the window.
    fn y_of(&self, note: f32) -> f32 {
        self.note.center().y - note.clamp(-SHOWN, SHOWN) / SHOWN * NOTE_HEIGHT * 0.5
    }
}

/// Show one step in `rect` and take the clicks and drags.
fn step_column(
    ui: &mut Ui,
    rect: Rect,
    id: (ModOwner, usize),
    step: Step,
    color: Color32,
) -> Outcome {
    let place = ColumnPlace::of(rect);
    paint_step(ui, &place, id.1, step, color);
    let note = ui
        .interact(place.note, Id::unique(("seq note", id)), Sense::click_and_drag())
        .hint("Drag up or down: the note in semitones from the key that plays the lane. Double-click: 0.");
    let gate = ui
        .interact(place.gate, Id::unique(("seq gate", id)), Sense::click_and_drag())
        .hint("The note length. Click: a note or a rest. Drag left or right: the length as a part of the step.");
    let velocity = ui
        .interact(
            place.velocity,
            Id::unique(("seq velocity", id)),
            Sense::drag(),
        )
        .hint("The velocity of the note: drag up or down");
    let slide = ui
        .interact(place.slide, Id::unique(("seq slide", id)), Sense::click())
        .hint("Slide: the note glides into the next note without a new envelope start (\"Seq slide\" is the time)");
    let accent = ui
        .interact(place.accent, Id::unique(("seq accent", id)), Sense::click())
        .hint("Accent: a louder note with more filter envelope (\"Seq accent\" is the amount)");

    let mut new = step;
    if note.double_clicked() {
        new.note = 0;
        return Outcome::Clicked(new);
    }
    if note.dragged() || note.drag_stopped() {
        let shown = place.y_of(f32::from(step.note));
        let pointer_y = note.interact_pointer_pos().map_or(shown, |p| p.y);
        let semitones = ((place.y_of(0.0) - pointer_y) / (NOTE_HEIGHT * 0.5) * SHOWN).round();
        new.note = (semitones as i8).clamp(-MAX_NOTE, MAX_NOTE);
        if new.gate <= 0.0 {
            new.gate = 0.5;
        }
        return Outcome::of_drag(&note, new);
    }
    if gate.clicked() {
        new.gate = if step.gate <= 0.0 { 0.5 } else { 0.0 };
        return Outcome::Clicked(new);
    }
    if gate.dragged() || gate.drag_stopped() {
        let x = gate
            .interact_pointer_pos()
            .map_or(place.gate.left(), |p| p.x);
        new.gate = ((x - place.gate.left()) / place.gate.width()).clamp(0.05, 1.0);
        return Outcome::of_drag(&gate, new);
    }
    if velocity.dragged() || velocity.drag_stopped() {
        let y = velocity
            .interact_pointer_pos()
            .map_or(place.velocity.bottom(), |p| p.y);
        new.velocity = ((place.velocity.bottom() - y) / place.velocity.height()).clamp(0.05, 1.0);
        return Outcome::of_drag(&velocity, new);
    }
    if slide.clicked() {
        new.glide = !new.glide;
        return Outcome::Clicked(new);
    }
    if accent.clicked() {
        new.accent = !new.accent;
        return Outcome::Clicked(new);
    }
    Outcome::None
}

/// Paint the step `index`: its number, its note, its gate, its velocity and its switches.
fn paint_step(ui: &Ui, place: &ColumnPlace, index: usize, step: Step, color: Color32) {
    let painter = ui.painter_at(place.column);
    let visuals = ui.visuals();
    let rest = step.gate <= 0.0;
    let fill = if rest {
        visuals.extreme_bg_color
    } else {
        visuals.faint_bg_color
    };
    painter.rect_filled(place.column, 2.0, fill);
    let beat = index.is_multiple_of(4);
    painter.text(
        place.column.left_top() + vec2(2.0, 1.0),
        Align2::LEFT_TOP,
        (index + 1).to_string(),
        super::small_mono(ui.style()),
        if beat {
            visuals.strong_text_color()
        } else {
            visuals.weak_text_color()
        },
    );
    painter.hline(
        place.note.x_range(),
        place.y_of(0.0),
        Stroke::new(0.5, sounder_ui::widgets::dim_color(visuals)),
    );
    let note_color = if rest {
        sounder_ui::widgets::dim_color(visuals)
    } else {
        color
    };
    let y = place.y_of(f32::from(step.note));
    painter.rect_filled(
        Rect::from_center_size(
            pos2(place.note.center().x, y),
            vec2(place.column.width() - 6.0, 5.0),
        ),
        1.0,
        note_color,
    );
    painter.text(
        pos2(place.note.center().x, place.note.bottom() - 1.0),
        Align2::CENTER_BOTTOM,
        format!("{:+}", step.note),
        super::small_font(ui.style()),
        visuals.text_color(),
    );
    painter.rect_filled(
        Rect::from_min_size(
            place.gate.left_top(),
            vec2(place.gate.width() * step.gate, place.gate.height()),
        ),
        1.0,
        note_color,
    );
    painter.rect_stroke(
        place.gate,
        1.0,
        Stroke::new(0.5, sounder_ui::widgets::dim_color(visuals)),
        StrokeKind::Inside,
    );
    let height = place.velocity.height() * step.velocity;
    painter.rect_filled(
        Rect::from_min_max(
            pos2(
                place.velocity.left() + 6.0,
                place.velocity.bottom() - height,
            ),
            pos2(place.velocity.right() - 6.0, place.velocity.bottom()),
        ),
        1.0,
        note_color.gamma_multiply(0.7),
    );
    for (r, on, text) in [
        (place.slide, step.glide, "S"),
        (place.accent, step.accent, "A"),
    ] {
        let fill = if on { color } else { visuals.extreme_bg_color };
        painter.rect_filled(r.shrink(1.0), 2.0, fill);
        painter.text(
            r.center(),
            Align2::CENTER_CENTER,
            text,
            super::small_font(ui.style()),
            if on {
                Color32::BLACK
            } else {
                visuals.weak_text_color()
            },
        );
    }
}
