//! The step view of a drum clip: the pages of the clip and the parts of the view.

use std::ops::Range;

use eframe::egui::{self, Color32, Pos2, Rect, Ui, Vec2};
use sounder_dsp::drums::PADS;
use sounder_model::{MidiClip, TrackId};

use super::pads::{Kit, SMALL_PAD_SIZE, lights, pads};
use super::step_grid::StepGrid;
use super::step_paint::Pattern;
use super::step_toolbar::{repeat_button, toolbar};
use super::{selected_id, settings_of};
use crate::controller::{ClipRef, Controller};
use crate::gui::actions::Action;

/// The bars of a page that the user can select.
pub(super) const PAGE_BARS: [usize; 3] = [1, 2, 4];

/// The largest number of steps that the toolbar and the handle set.
pub(super) const MAX_STEPS: usize = 64;

/// What the step view shows: the clip, its track and the play position.
pub struct StepView {
    /// The clip.
    pub clip: ClipRef,
    /// The drum track of the clip.
    pub track: TrackId,
    /// The play position in the clip content in ticks, or `None`.
    pub play: Option<f64>,
    /// Tells if a click that sets a step also plays the pad.
    pub play_steps: bool,
    /// The length of a bar in ticks.
    pub bar: f64,
    /// Tells if the page follows the play position ("Follow").
    pub follow: bool,
}

/// The bars of a pattern and its pages. A step belongs to the bar of its start.
#[derive(Debug, Clone, Copy)]
pub(super) struct Pages {
    /// The steps in a bar. A step length that does not divide the bar gives a fraction.
    pub(super) bar_steps: f64,
    /// The steps of the pattern.
    pub(super) count: usize,
    /// The bars of a page.
    pub(super) size: usize,
}

impl Pages {
    /// The number of bars of the pattern. The last bar can be shorter.
    pub(super) fn bars(&self) -> usize {
        ((self.count as f64 / self.bar_steps) - 1e-6)
            .ceil()
            .max(1.0) as usize
    }

    /// The first step of `bar` (from 0), at most the end of the pattern.
    pub(super) fn start(&self, bar: usize) -> usize {
        let step = (bar as f64 * self.bar_steps - 1e-6).ceil().max(0.0);
        (step as usize).min(self.count)
    }

    /// The bar of `step`.
    pub(super) fn bar_of(&self, step: usize) -> usize {
        ((step as f64 + 1e-6) / self.bar_steps) as usize
    }

    /// The first bar of the page with `bar`.
    pub(super) fn first(&self, bar: usize) -> usize {
        bar.min(self.bars() - 1) / self.size * self.size
    }

    /// The steps of the page with `bar`.
    pub(super) fn steps(&self, bar: usize) -> Range<usize> {
        let first = self.first(bar);
        self.start(first)..self.start(first + self.size)
    }

    /// The step columns of a full page: all pages have cells of one width.
    pub(super) fn columns(&self) -> usize {
        self.steps(0).len().max(1)
    }
}

/// The page of the step view of one clip.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct PageState {
    /// A bar of the page that shows.
    pub(super) bar: usize,
    /// The first bar of the page that played in the last frame, or `None`.
    played: Option<usize>,
    /// The rows that "Used rows" shows. A row does not go away while the user
    /// clears its last step.
    pub(super) rows: [bool; PADS],
}

impl PageState {
    /// Turn the page when the song goes to another page. A page that the user
    /// selects stays until then. While a mouse button is down the page does
    /// not turn: a click or a drag goes to the steps under the pointer.
    pub(super) fn follow(&mut self, ui: &Ui, pages: &Pages, playing: Option<usize>) {
        if ui.input(|i| i.pointer.any_down() || i.pointer.any_released()) {
            return;
        }
        let page = playing.map(|step| pages.first(pages.bar_of(step)));
        if let Some(first) = page.filter(|_| page != self.played) {
            self.bar = first;
        }
        self.played = page;
    }
}

/// Show the step view of a MIDI clip on a drum track.
///
/// The pads are on the left: a click plays a pad and selects its row. Each
/// row of the grid is a pad, each column a step. A click sets or clears a
/// step, a drag sets or clears the steps of a row ([`StepPaint`](super::step_paint::StepPaint)), Shift+click changes the accent, Alt+drag changes the velocity, a
/// right-click opens the step settings. The lane under the grid shows the
/// velocities, the pitches, the pans or the decays of the selected row. A long clip shows one page of its bars
/// ([`Pages`]).
pub fn step_view(
    ui: &mut Ui,
    controller: &Controller,
    view: &StepView,
    midi: &MidiClip,
    actions: &mut Vec<Action>,
) {
    let track = view.track;
    let Some(instrument) = controller
        .project()
        .track(track)
        .and_then(|t| t.instrument.as_ref())
    else {
        return;
    };
    let Some(pitches) = controller.pad_notes(track) else {
        return;
    };
    let kit = Kit {
        controller,
        track,
        instrument,
    };
    let settings = settings_of(midi);
    let length = midi.length();
    let pattern = Pattern {
        clip: view.clip,
        track,
        midi,
        count: settings.count(length),
        settings,
        pitches,
        length,
    };
    let mut selected = ui
        .data(|d| d.get_temp::<usize>(selected_id(track)))
        .unwrap_or(0);
    let lit = lights(ui, controller, track);
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            pads(ui, kit, &mut selected, (SMALL_PAD_SIZE, &lit), actions);
            repeat_button(ui, controller, &pattern, actions);
        });
        ui.separator();
        ui.vertical(|ui| {
            let velocity = toolbar(ui, &pattern, actions);
            let grid = StepGrid {
                view,
                pattern: &pattern,
                instrument,
                lit,
                velocity,
            };
            grid.show(ui, &mut selected, actions);
        });
    });
    ui.data_mut(|d| d.insert_temp(selected_id(track), selected));
}

/// Draw a small picture of a MIDI clip in `rect`: the steps of each used
/// pad for a drum track (`pads` has the note of each pad), else the notes.
pub fn clip_picture(
    painter: &egui::Painter,
    rect: Rect,
    midi: &MidiClip,
    pads: Option<&[u8; PADS]>,
    color: Color32,
) {
    match pads {
        Some(pads) => steps_picture(painter, rect, midi, pads, color),
        None => notes_picture(painter, rect, midi, color),
    }
}

/// Draw the steps of each used pad: one row for each pad.
fn steps_picture(
    painter: &egui::Painter,
    rect: Rect,
    midi: &MidiClip,
    pads: &[u8; PADS],
    color: Color32,
) {
    let notes = midi.notes();
    let length = midi.length().max(1.0);
    let settings = settings_of(midi);
    let count = settings.count(length);
    let used: Vec<u8> = pads
        .iter()
        .copied()
        .filter(|&p| notes.iter().any(|n| n.pitch == p))
        .collect();
    if used.is_empty() {
        return;
    }
    let row_height = rect.height() / used.len() as f32;
    let cell = rect.width() / count as f32;
    for (row, &pitch) in used.iter().enumerate() {
        // Pad 1 is at the bottom, as in the step view.
        let top = rect.bottom() - (row + 1) as f32 * row_height;
        let steps = settings.used_steps(notes, pitch, count);
        for (index, is_used) in steps.into_iter().enumerate() {
            if is_used {
                let left = rect.left() + index as f32 * cell;
                let step = Rect::from_min_size(
                    Pos2::new(left, top),
                    Vec2::new((cell - 1.0).max(1.0), row_height.max(1.0)),
                );
                painter.rect_filled(step, 0.0, color);
            }
        }
    }
}

/// Draw the notes: the pitches of the clip fill the height.
fn notes_picture(painter: &egui::Painter, rect: Rect, midi: &MidiClip, color: Color32) {
    let notes = midi.notes();
    let length = midi.length().max(1.0);
    let Some(low) = notes.iter().map(|n| n.pitch).min() else {
        return;
    };
    let high = notes.iter().map(|n| n.pitch).max().unwrap_or(low);
    let range = f32::from(high - low + 1);
    let height = (rect.height() / range).clamp(1.0, 3.0);
    let x_of = |tick: f64| rect.left() + (tick / length) as f32 * rect.width();
    for note in notes.iter().filter(|n| n.start < length) {
        let y = rect.bottom() - (f32::from(note.pitch - low) + 1.0) / range * rect.height();
        let right = x_of((note.start + note.length).min(length));
        let note_rect = Rect::from_min_max(
            Pos2::new(x_of(note.start), y),
            Pos2::new(right.max(x_of(note.start) + 1.0), y + height),
        );
        painter.rect_filled(note_rect, 0.0, color);
    }
}
