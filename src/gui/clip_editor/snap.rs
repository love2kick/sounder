//! The grid of the notes and the snap to it.

use eframe::egui::{ComboBox, Ui};
use sounder_core::time::{TICKS_PER_QUARTER, TimeSignature};

use super::ClipEditorUi;
use super::meter::Meter;
use crate::gui::info::Hint;

/// The smallest width of an "Auto" grid step in points.
const MIN_STEP_POINTS: f64 = 12.0;

/// The grid of the clip editor. The launch grid of the Session view is separate.
///
/// Each step also has a triplet form (the triplet switch of the editor).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EditGrid {
    Off,
    /// The step follows the zoom: the smallest step of at least
    /// [`MIN_STEP_POINTS`] points.
    Auto,
    Bar,
    Half,
    Quarter,
    Eighth,
    Sixteenth,
    ThirtySecond,
}

impl EditGrid {
    /// All grids, in the order of the menu.
    const ALL: [Self; 8] = [
        Self::Off,
        Self::Auto,
        Self::Bar,
        Self::Half,
        Self::Quarter,
        Self::Eighth,
        Self::Sixteenth,
        Self::ThirtySecond,
    ];

    /// The fixed steps from the smallest to the largest.
    const STEPS: [Self; 6] = [
        Self::ThirtySecond,
        Self::Sixteenth,
        Self::Eighth,
        Self::Quarter,
        Self::Half,
        Self::Bar,
    ];

    /// The step of a fixed grid in ticks (without triplets), or `None` for `Off` and `Auto`.
    fn fixed_ticks(self, signature: TimeSignature) -> Option<f64> {
        let quarter = f64::from(TICKS_PER_QUARTER);
        match self {
            Self::Off | Self::Auto => None,
            Self::Bar => Some(f64::from(signature.ticks_per_bar())),
            Self::Half => Some(quarter * 2.0),
            Self::Quarter => Some(quarter),
            Self::Eighth => Some(quarter / 2.0),
            Self::Sixteenth => Some(quarter / 4.0),
            Self::ThirtySecond => Some(quarter / 8.0),
        }
    }

    /// The fixed step that "Auto" uses at a zoom of `points_per_tick`.
    fn auto(points_per_tick: f64, triplet: bool) -> Self {
        let factor = if triplet { 2.0 / 3.0 } else { 1.0 };
        // The bar is the last choice: its length in 4/4 is enough to choose.
        let signature = TimeSignature::default();
        Self::STEPS
            .into_iter()
            .find(|step| {
                step.fixed_ticks(signature)
                    .is_some_and(|ticks| ticks * factor * points_per_tick >= MIN_STEP_POINTS)
            })
            .unwrap_or(Self::Bar)
    }

    /// The grid step in ticks, or `None` without a grid. "Auto" uses the
    /// zoom in `points_per_tick`.
    fn ticks(self, signature: TimeSignature, triplet: bool, points_per_tick: f64) -> Option<f64> {
        let fixed = match self {
            Self::Off => return None,
            Self::Auto => Self::auto(points_per_tick, triplet),
            fixed => fixed,
        };
        let ticks = fixed.fixed_ticks(signature)?;
        Some(if triplet { ticks * 2.0 / 3.0 } else { ticks })
    }

    /// The name in the menu. `auto` is the step that "Auto" uses now.
    pub(super) fn label(self, auto: Self, triplet: bool) -> String {
        let name = |grid: Self| match grid {
            Self::Off => "Off",
            Self::Auto => "Auto",
            Self::Bar => "1 bar",
            Self::Half => "1/2",
            Self::Quarter => "1/4",
            Self::Eighth => "1/8",
            Self::Sixteenth => "1/16",
            Self::ThirtySecond => "1/32",
        };
        let t = if triplet { "T" } else { "" };
        match self {
            Self::Off => "Off".to_owned(),
            Self::Auto => format!("Auto ({}{t})", name(auto)),
            grid => format!("{}{t}", name(grid)),
        }
    }
}

/// The grid that the notes snap to.
pub(super) struct SnapGrid {
    /// Tells if positions and lengths snap to the grid.
    pub(super) on: bool,
    pub(super) grid: EditGrid,
    /// Tells if the grid uses triplet steps.
    pub(super) triplet: bool,
    /// The bar lines of the clip: the time signatures of the tempo map over a
    /// timeline clip, or one time signature for a slot clip.
    pub(super) meter: Meter,
}

impl Default for SnapGrid {
    fn default() -> Self {
        Self {
            on: true,
            grid: EditGrid::Auto,
            triplet: false,
            meter: Meter::default(),
        }
    }
}

/// Give `tick` at the nearest step of `step` ticks, or at the nearest tick without a step.
pub(super) fn snap_tick(tick: f64, step: Option<f64>) -> f64 {
    match step {
        Some(step) => (tick / step).round() * step,
        None => tick.round(),
    }
}

/// The grid menu: the grid steps, "Auto" and the triplet switch.
pub(super) fn grid_menu(ui: &mut Ui, state: &mut ClipEditorUi, salt: &str) {
    let before = (state.snap.grid, state.snap.triplet);
    let points_per_tick = state.view.points_per_tick();
    let auto = EditGrid::auto(points_per_tick, state.snap.triplet);
    let text = state.snap.grid.label(auto, state.snap.triplet);
    ComboBox::from_id_salt(salt)
        .selected_text(format!("Grid {text}"))
        .show_ui(ui, |ui| {
            for grid in EditGrid::ALL {
                let label = grid.label(auto, state.snap.triplet);
                ui.selectable_value(&mut state.snap.grid, grid, label);
            }
            ui.separator();
            ui.checkbox(&mut state.snap.triplet, "Triplets")
                .hint("Three steps in the time of two");
        })
        .response
        .hint("The grid of the notes. \"Auto\" follows the zoom.");
    if (state.snap.grid, state.snap.triplet) != before {
        // A new grid gives new notes one grid step again.
        state.new_note.length = None;
    }
}

impl ClipEditorUi {
    /// The grid step in ticks, or `None` without a grid.
    pub(super) fn step(&self, signature: TimeSignature) -> Option<f64> {
        self.snap
            .grid
            .ticks(signature, self.snap.triplet, self.view.points_per_tick())
    }

    /// The snapped grid step in ticks: `None` without a grid or without snap.
    pub(super) fn snap_step(&self, signature: TimeSignature) -> Option<f64> {
        self.step(signature).filter(|_| self.snap.on)
    }

    /// Give `tick` on the grid (the nearest step) if the snap is on. The grid
    /// counts from the bar line of the time signature at `tick`.
    pub(super) fn snapped(&self, tick: f64, signature: TimeSignature) -> f64 {
        if !self.snap.on {
            return tick.round();
        }
        let (origin, signature) = self.snap.meter.at(tick).unwrap_or((0.0, signature));
        let Some(step) = self.step(signature) else {
            return tick.round();
        };
        let line = origin + snap_tick(tick - origin, Some(step));
        match self.snap.meter.next_change(tick) {
            Some(next) if line > next || next - tick < (tick - line).abs() => next,
            _ => line,
        }
    }

    /// The first tick of the grid cell at `tick`, or `tick` without a snap.
    pub(super) fn cell_start(&self, tick: f64, signature: TimeSignature) -> f64 {
        let (origin, signature) = self.snap.meter.at(tick).unwrap_or((0.0, signature));
        let start = match self.snap_step(signature) {
            Some(step) => origin + ((tick - origin) / step + 1e-6).floor() * step,
            None => tick.round(),
        };
        start.max(0.0)
    }

    /// The length of a new note: the last length that the user set, else one
    /// grid step, or a sixteenth note without a grid.
    pub(super) fn new_length(&self, signature: TimeSignature) -> f64 {
        self.new_note
            .length
            .unwrap_or_else(|| self.move_step(signature))
    }

    /// The step of the arrow keys: one grid step, or a sixteenth note without a grid.
    pub(super) fn move_step(&self, signature: TimeSignature) -> f64 {
        self.step(signature)
            .unwrap_or(f64::from(TICKS_PER_QUARTER) / 4.0)
    }
}

#[cfg(test)]
mod tests;
