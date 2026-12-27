//! The picture of the movement of an auto filter in octaves: one cycle of the LFO for both
//! sides, the envelope at the right edge, and where they are now.

use eframe::egui::{Color32, Rect, Ui, Vec2, pos2};
use sounder_dsp::LfoWave;
use sounder_dsp::effects::auto_filter as auto;
use sounder_dsp::lfo::LfoShape;
use sounder_ui::handle::GRIP;

use super::Panel;
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::lfo_picture::{self, Axes, CREST, Drag, LfoHandle, Sides};

/// The octaves at the top. At the bottom are the negative ones.
const TOP: f32 = 4.6;

/// The octaves with a line and a number. The handle of the phase is at the last one.
const LINES: [(f32, &str); 5] = [
    (0.0, "0"),
    (4.0, "+4"),
    (2.0, "+2"),
    (-2.0, "-2"),
    (-4.0, ""),
];

/// The width of the bar of the envelope in points.
const BAR: f32 = 5.0;

/// Give the colors of the LFO and of the envelope.
pub(super) fn colors(ui: &Ui) -> [Color32; 2] {
    let visuals = ui.visuals();
    [visuals.selection.stroke.color, visuals.text_color()]
}

impl Panel<'_> {
    /// Show the movement of the cutoff.
    pub(super) fn move_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let (rect, response) = lfo_picture::area(ui, size, "Filter movement picture");
        response.context_menu(|ui| self.menu(ui, actions));
        response.hint(
            "How far the cutoff moves in octaves, over one cycle of the LFO. Strong line: the left \
             side. Weak line: the right side, if Phase is not 0°. Dots: now. S&H and Random: an \
             example, and a line at the value of now. Bar at the right edge: the envelope of \
             now.\nRight-click for the menu.",
        );
        let axes = Axes::new(rect, TOP, -TOP);
        if ui.is_rect_visible(rect) {
            self.paint_move(ui, axes);
        }
        self.move_handles(ui, axes, actions);
    }

    /// Paint the grid, the cycle and the state of now.
    fn paint_move(&self, ui: &Ui, axes: Axes) {
        let rect = axes.rect;
        let values = &self.parts.values;
        lfo_picture::paint_grid(ui, rect, axes, &LINES);
        let amount = values[auto::LFO_AMOUNT];
        let sides = Sides {
            wave: &LfoWave::Fixed(LfoShape::from_step(values[auto::SHAPE])),
            ahead: values[auto::PHASE] / 360.0,
            now: self.now,
        };
        sides.paint(ui, axes, |lfo| amount * lfo);
        let Some(now) = self.now else {
            return;
        };
        let to = axes.y(now.envelope * values[auto::ENV_AMOUNT]);
        let bar = Rect::from_two_pos(
            pos2(rect.right() - BAR, axes.y(0.0)),
            pos2(rect.right(), to),
        );
        ui.painter_at(rect).rect_filled(bar, 0.0, colors(ui)[1]);
    }

    /// Show the handles "A" (amount of the LFO), "P" (phase) and "E" (amount of the envelope).
    fn move_handles(&self, ui: &Ui, axes: Axes, actions: &mut Vec<Action>) {
        let values = &self.parts.values;
        let (amount, envelope) = (values[auto::LFO_AMOUNT], values[auto::ENV_AMOUNT]);
        let rect = axes.rect;
        let octaves = |y: f32| axes.value(y);
        let degrees = |x: f32| axes.part(x) * 360.0;
        let list = [
            LfoHandle {
                name: "Phase handle",
                text: "P",
                index: auto::PHASE,
                at: lfo_picture::at_bottom(rect, axes.x(values[auto::PHASE] / 360.0)),
                is_off: amount == 0.0,
                help: "how far the LFO of the right side runs ahead",
                drag: Drag::Along(&degrees),
            },
            LfoHandle {
                name: "Env amount handle",
                text: "E",
                index: auto::ENV_AMOUNT,
                at: pos2(rect.right() - BAR - GRIP.x / 2.0, axes.y(envelope)),
                is_off: envelope == 0.0,
                help: "how far a loud input moves the cutoff",
                drag: Drag::Up(&octaves),
            },
            LfoHandle {
                name: "LFO amount handle",
                text: "A",
                index: auto::LFO_AMOUNT,
                at: pos2(axes.x(CREST), axes.y(amount)),
                is_off: amount == 0.0,
                help: "how far the LFO moves the cutoff up and down",
                drag: Drag::Up(&octaves),
            },
        ];
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        lfo_picture::handles(ui, &self.parts, rect, &list, actions, menu);
    }
}
