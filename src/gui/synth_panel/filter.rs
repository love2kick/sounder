//! The Filter page: the curve of both filters with its handle and the editors of the drawn responses.

use eframe::egui::{self, Button, Id, Painter, Rect, RichText, Stroke, Ui, pos2, vec2};
use sounder_dsp::filter::{DRAWN_RANGE_DB, DrawnCoefficients, drawn_gains};
use sounder_dsp::synth2 as s2;
use sounder_ui::snap;

use super::Panel;
use crate::controller::LearnTarget;
use crate::controller::mods::ModOwner;
use crate::gui::actions::{Action, InstrumentAction, SynthAction};
use crate::gui::info::Hint;
use crate::gui::point_editor;
use crate::gui::synth_displays::{self, FilterView};

/// The size of the editor of a drawn filter response in points.
const DRAWN_EDITOR: [f32; 2] = [200.0, 80.0];

impl<L, A> Panel<'_, L, A>
where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    /// Show the page of the filters: the curve, the drawn responses and the knobs.
    pub(super) fn filter_page(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.horizontal_top(|ui| {
            self.filter_plot(ui, actions);
            let drawn: Vec<usize> = (0..2).filter(|f| self.is_drawn(*f)).collect();
            if !drawn.is_empty() {
                ui.separator();
                ui.vertical(|ui| {
                    for filter in drawn {
                        self.drawn_editor(ui, filter, actions);
                    }
                });
            }
            ui.separator();
            let first = s2::FILTER1;
            let params = (first..first + s2::FILTER_PARAMS).chain([s2::FILTER1_MORPH]);
            self.section(ui, "Filter 1", params, 4, actions);
            ui.separator();
            let second = s2::FILTER2;
            let params = (second..=s2::FILTER_BALANCE).chain([s2::FILTER2_MORPH]);
            // Five columns keep the nine knobs in two rows.
            self.section(ui, "Filter 2", params, 5, actions);
        });
    }

    /// Tell if filter `filter` (0 or 1) has the type "Drawn".
    fn is_drawn(&self, filter: usize) -> bool {
        let first = [s2::FILTER1, s2::FILTER2][filter];
        // The steps of filter 2 start with "Off".
        let step = self.values[first + s2::FILTER_TYPE] as usize;
        let step = if filter == 0 {
            Some(step)
        } else {
            step.checked_sub(1)
        };
        step.and_then(|step| s2::FILTER_TYPES.get(step)) == Some(&"Drawn")
    }

    /// Give the drawn responses of both filters (empty: the default response).
    fn responses(&self) -> [Vec<[f32; 2]>; 2] {
        self.controller
            .route(ModOwner::Track(self.track))
            .map(|route| route.responses.clone())
            .unwrap_or_default()
    }

    /// Show the editor of the drawn response of filter `filter` (0 or 1):
    /// the points from 4 octaves below the cutoff to 4 octaves above it and
    /// from -24 dB to +24 dB, over the response of the eight bands that play.
    fn drawn_editor(&self, ui: &mut Ui, filter: usize, actions: &mut Vec<Action>) {
        let owner = ModOwner::Track(self.track);
        let points = self.responses()[filter].clone();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("Filter {} curve", filter + 1))
                    .small()
                    .strong(),
            )
            .hint("The response of the \"Drawn\" filter around its cutoff");
            if ui
                .add_enabled(!points.is_empty(), Button::new("Default").small())
                .hint("Remove the points: the default curve, a low pass with a peak at the cutoff")
                .clicked()
            {
                actions.push(SynthAction::FilterResponse(owner, filter, Vec::new()).into());
            }
        });
        let shown = if points.is_empty() {
            sounder_core::route::DEFAULT_RESPONSE.to_vec()
        } else {
            points
        };
        let bands = BandLine::of(ui, &shown);
        let background = |painter: &Painter, rect: Rect| bands.paint(painter, rect);
        let id = Id::unique(("synth2 drawn curve", self.track.0, filter));
        let hint = "Drag to add or move a point, right-click a point to remove it. Left to right: 4 octaves below the cutoff to 4 octaves above it (the line in the middle). Bottom to top: -24 dB to +24 dB. The thin line is the response that plays.";
        let size = vec2(DRAWN_EDITOR[0], DRAWN_EDITOR[1]);
        let label = format!("Filter {} curve editor", filter + 1);
        if let Some(points) = point_editor::edit(ui, id, &label, size, &shown, hint, background) {
            actions.push(SynthAction::FilterResponse(owner, filter, points).into());
        }
    }

    /// Show the curve of the filters over the spectrum of the synth, with the
    /// handle of filter 1 and the curve that the filter envelope of the
    /// newest voice moves the filters to.
    fn filter_plot(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let rate = self.controller.sample_rate().unwrap_or(48_000) as f32;
        let responses = self.responses();
        let drawn = [&responses[0][..], &responses[1][..]];
        let spectrum = self.controller.instrument_spectrum(self.track);
        let level = spectrum.map(|s| move |hz: f32, width: f32| s.level_at(hz, width, rate));
        let response = |hz| s2::filter_response_db_with(self.values, &drawn, hz, rate);
        let moved_values = self.moved_filters();
        let moved = moved_values
            .as_ref()
            .map(|values| move |hz| s2::filter_response_db_with(values, &drawn, hz, rate));
        let view = FilterView {
            response: &response,
            moved: moved.as_ref().map(|f| f as &dyn Fn(f32) -> f32),
            spectrum: level.as_ref().map(|f| f as &dyn Fn(f32, f32) -> f32),
        };
        let cutoff = s2::FILTER1 + s2::CUTOFF;
        let resonance = s2::FILTER1 + s2::RESONANCE;
        let size = vec2(
            synth_displays::FILTER_SIZE[0],
            synth_displays::FILTER_SIZE[1],
        );
        let id = Id::unique(("synth2 filter handle", self.track.0));
        let (hz, res) = (self.values[cutoff], self.values[resonance]);
        let (handle, moved) = synth_displays::filter(ui, id, size, &view, hz, res);
        self.picture_menu(ui, &handle, &[cutoff, resonance], actions);
        if let Some((hz, res)) = moved {
            let settle = |index: usize, wanted: f32| {
                let id = handle.id.with(index);
                let value = self.values[index];
                snap::settle(ui, id, &s2::PARAMS[index], value, wanted)
            };
            let (hz, res) = (settle(cutoff, hz), settle(resonance, res));
            actions.push(Action::Instrument(InstrumentAction::Params(
                self.track,
                vec![(cutoff, hz), (resonance, res)],
            )));
        }
    }

    /// Give the values with the cutoffs that the filter envelope of the
    /// newest voice moves now, or `None` while no voice sounds.
    fn moved_filters(&self) -> Option<Vec<f32>> {
        let env = |offset: usize| self.values[s2::FILTER_ENV + offset];
        let times = [s2::ATTACK, s2::DECAY, s2::RELEASE].map(env);
        let level = self.voices.newest_level(times, env(s2::SUSTAIN))?;
        let mut values = self.values.to_vec();
        for first in [s2::FILTER1, s2::FILTER2] {
            let octaves = values[first + s2::ENV_AMOUNT] * level;
            let cutoff = &mut values[first + s2::CUTOFF];
            *cutoff = (*cutoff * 2_f32.powf(octaves)).clamp(20.0, 20_000.0);
        }
        Some(values)
    }
}

/// The background of the editor of a drawn response: the grid, the cutoff in
/// the middle and the response of the eight bands that play.
struct BandLine {
    bands: DrawnCoefficients,
    grid: Stroke,
    center: Stroke,
    line: Stroke,
}

impl BandLine {
    /// Take the bands of the response `points` and the colors of `ui`.
    fn of(ui: &Ui, points: &[[f32; 2]]) -> Self {
        let visuals = ui.visuals();
        Self {
            bands: DrawnCoefficients::new(1_000.0, &drawn_gains(points), 48_000.0),
            grid: Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color),
            center: Stroke::new(1.0, visuals.widgets.active.bg_stroke.color),
            line: Stroke::new(1.0, sounder_ui::widgets::dim_color(visuals)),
        }
    }

    /// Paint the background in `rect`.
    fn paint(&self, painter: &Painter, rect: Rect) {
        point_editor::grid(painter, rect, 8, 4, self.grid);
        painter.line_segment([rect.center_top(), rect.center_bottom()], self.center);
        let line: Vec<egui::Pos2> = (0..=64)
            .map(|n| {
                let x = n as f32 / 64.0;
                let hz = 1_000.0 * 2_f32.powf(8.0 * x - 4.0);
                let db = self.bands.response_db(hz, 48_000.0);
                let y = (0.5 + db / (2.0 * DRAWN_RANGE_DB)).clamp(0.0, 1.0);
                pos2(
                    rect.left() + x * rect.width(),
                    rect.bottom() - y * rect.height(),
                )
            })
            .collect();
        painter.add(egui::Shape::line(line, self.line));
    }
}
