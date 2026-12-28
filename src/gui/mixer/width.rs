//! The width of the strips: the controls and the zoom with the wheel.

use eframe::egui::{Button, Pos2, Rect, Role, Sense, Slider, Ui, Vec2, WidgetInfo, vec2};

use super::MixerUi;
use super::layout::{Columns, Places, zoomed_offset};
use crate::gui::info::Hint;
use crate::settings::{DEFAULT_STRIP_WIDTH, MAX_STRIP_WIDTH, MIN_STRIP_WIDTH};

/// The step of "−" and "+" for the width of the strips in points.
const WIDTH_STEP: f32 = 10.0;

/// The width of the slider for the width of the strips in points.
const WIDTH_SLIDER: f32 = 80.0;

/// The part of the zoom of egui that a turn of the wheel with Ctrl gives: one
/// step of a wheel changes the width by about 13 %.
pub(super) const WHEEL_ZOOM: f32 = 0.5;

/// The pointer over the mixer in one frame.
pub(super) struct Pointer {
    /// Tells if the pointer is over the mixer.
    pub(super) over: bool,
    /// The zoom of the wheel with Ctrl: 1 for no zoom.
    pub(super) zoom: f32,
    /// The place of the pointer if it is over the mixer.
    place: Option<Pos2>,
}

impl Pointer {
    /// Read the pointer. `area` is the area of the mixer.
    pub(super) fn new(ui: &Ui, area: Rect) -> Self {
        let over = ui.rect_contains_pointer(area);
        let (zoom, place) = ui.input(|i| (i.zoom_delta(), i.pointer.latest_pos()));
        Self {
            over,
            zoom: if over { zoom } else { 1.0 },
            place: place.filter(|_| over),
        }
    }
}

impl MixerUi {
    /// Note the width of the strips, and take the wheel. Give the new scroll of the tracks
    /// after a change of the width or a turn of the wheel.
    pub(super) fn take_scroll(
        &mut self,
        ui: &Ui,
        places: &Places<'_>,
        pointer: &Pointer,
    ) -> Option<f32> {
        let columns = &places.columns;
        let mut offset = None;
        if self.shown_width > 0.0 && self.shown_width != columns.width {
            let zoomed = pointer.place.filter(|_| pointer.zoom != 1.0);
            offset = Some(zoomed_offset(&places.row, self, columns, zoomed));
        }
        self.shown_width = columns.width;
        if let Some(place) = pointer.place
            && !(places.body.contains(place) && scrolls_itself(columns, place))
        {
            let way = take_wheel(ui, places.tall);
            if way != 0.0 {
                offset = Some(offset.unwrap_or(self.offset) - way);
            }
        }
        offset.map(|offset| offset.clamp(0.0, columns.max_offset()))
    }
}

/// Tell if the area of the strips at `pointer` takes the wheel for its own scroll.
fn scrolls_itself(columns: &Columns, pointer: Pos2) -> bool {
    let mut areas = columns.areas.iter().zip(columns.scrolls());
    areas.any(|(area, scrolls)| scrolls && area.x_range().contains(pointer.x))
}

/// Take the way of the wheel to the side in points. While the strips scroll up
/// and down (`tall`), the wheel without Shift is for that.
fn take_wheel(ui: &Ui, tall: bool) -> f32 {
    ui.input_mut(|input| {
        let delta = &mut input.smooth_scroll_delta;
        let way = if tall { delta.x } else { delta.x + delta.y };
        *delta = if tall { vec2(0.0, delta.y) } else { Vec2::ZERO };
        way
    })
}

/// Show the controls for the width of the strips in the tab bar, from the right:
/// "Fit all", "+", the slider and "−".
pub fn width_controls(ui: &mut Ui, mixer: &mut MixerUi) {
    let fit = mixer.strips.fit;
    if ui
        .selectable_label(fit, "Fit all")
        .hint(
            "Make the strips narrower until all channels show. Click again for the width \
             of the slider",
        )
        .clicked()
    {
        mixer.strips.fit = !fit;
    }
    let step = |ui: &mut Ui, text: &str, name: &str, hint: &str| {
        let response = ui.add(Button::new(text).min_size(vec2(20.0, 20.0)));
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
        response.hint(hint).clicked()
    };
    if step(
        ui,
        "+",
        "Wider strips",
        "Make the strips of the mixer wider",
    ) {
        mixer.set_width(mixer.width() + WIDTH_STEP);
    }
    let mut width = mixer.width();
    let slider = Slider::new(&mut width, MIN_STRIP_WIDTH..=MAX_STRIP_WIDTH)
        .step_by(1.0)
        .show_value(false);
    ui.spacing_mut().slider_width = WIDTH_SLIDER;
    let response = ui.add(slider);
    response.widget_info(|| WidgetInfo::slider(true, f64::from(width), "Strip width"));
    // The slider of egui takes drags only.
    let response = response.union(response.interact(Sense::click())).hint(
        "The width of the mixer strips. Ctrl+wheel over the strips changes it too. \
         Double-click: the width of the first start",
    );
    if response.double_clicked() {
        mixer.set_width(DEFAULT_STRIP_WIDTH);
    } else if response.changed() {
        mixer.set_width(width);
    }
    if step(
        ui,
        "−",
        "Narrower strips",
        "Make the strips of the mixer narrower",
    ) {
        mixer.set_width(mixer.width() - WIDTH_STEP);
    }
    ui.label("Width");
}
