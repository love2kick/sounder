//! The size of the panel: four fixed steps, so a value never moves a control.

use eframe::egui::{TextStyle, Ui, Vec2, vec2};
use sounder_ui::knob::KNOB_CELL;

use super::{GAP, MARGIN};
use crate::gui::synth_skin::{self, CHIP_DENSITY, HERO_DENSITY};

/// The number of blocks side by side on the page "Sound".
pub(super) const BLOCKS: f32 = 5.0;

/// The space that the frame of a block takes in points.
pub(super) const FRAME: f32 = 2.0 * MARGIN + 2.0;

/// The size of the controls and the texts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Step {
    /// The scale of the knobs.
    pub(super) knobs: f32,
    /// The scale of the small texts.
    pub(super) text: f32,
    /// The least width of a block in its frame: four knobs.
    block: f32,
    /// The lowest and the highest page in points. The pictures take the height that is left.
    heights: (f32, f32),
    /// The least height of the tables under the page "Sound" in the large window.
    tables: f32,
}

/// The device panel: five blocks fit into a window of 1400 points.
const COMPACT: Step = Step {
    knobs: CHIP_DENSITY,
    text: 1.0,
    block: 186.0,
    heights: (205.0, 320.0),
    tables: 250.0,
};

/// A tab on a small screen, or a high device panel.
const MEDIUM: Step = Step {
    knobs: synth_skin::CHIP_MEDIUM_DENSITY,
    text: 1.1,
    block: 212.0,
    heights: (248.0, 400.0),
    tables: 270.0,
};

/// A tab or a large window: the knobs have their full size.
const NORMAL: Step = Step {
    knobs: 1.0,
    text: 1.2,
    block: 246.0,
    heights: (300.0, 480.0),
    tables: 290.0,
};

/// A tab or a window on a wide screen.
const LARGE: Step = Step {
    knobs: HERO_DENSITY,
    text: 1.35,
    block: 296.0,
    heights: (380.0, 640.0),
    tables: 340.0,
};

/// The steps from the largest one.
const STEPS: [Step; 4] = [LARGE, NORMAL, MEDIUM, COMPACT];

/// The room of the panel in one frame.
#[derive(Clone, Copy, Debug)]
pub(super) struct Room {
    pub(super) step: Step,
    /// The width of a block in its frame in points.
    pub(super) block: f32,
    /// The height of the page in points, or of its part "Sound" in the large window.
    pub(super) height: f32,
    /// The height of the tables under the part "Sound", or 0 for a page.
    pub(super) tables: f32,
}

impl Room {
    /// Give the room of a page in the device panel or in its tab with a visible area of `size`.
    pub(super) fn of_page(size: Vec2) -> Self {
        let fits = |step: &Step| step.width() <= size.x && step.heights.0 <= size.y;
        let step = STEPS.into_iter().find(fits).unwrap_or(COMPACT);
        Self {
            step,
            block: step.block,
            height: size.y.clamp(step.heights.0, step.heights.1).floor(),
            tables: 0.0,
        }
    }

    /// Give the room of the large window with `size` for the panel: the blocks fill its width.
    pub(super) fn of_window(size: Vec2) -> Self {
        let fits = |step: &Step| {
            let height = step.heights.0 + step.tables + GAP + 2.0 * FRAME;
            step.width() <= size.x && height <= size.y
        };
        let step = STEPS.into_iter().find(fits).unwrap_or(COMPACT);
        let block = ((size.x - (BLOCKS - 1.0) * GAP) / BLOCKS - FRAME).floor();
        let rest = size.y - GAP - 2.0 * FRAME;
        let height = (rest * 0.5).min(rest - step.tables);
        let height = height.clamp(step.heights.0, step.heights.1).floor();
        Self {
            step,
            block: block.max(step.block),
            height,
            tables: (rest - height).max(step.tables).floor(),
        }
    }

    /// Give the size of the cell of a knob.
    pub(super) fn knob(&self) -> Vec2 {
        KNOB_CELL * self.step.knobs
    }

    /// Give a width that has `points` in the smallest block, for example of a button.
    pub(super) fn wide(&self, points: f32) -> f32 {
        points * self.block / COMPACT.block
    }

    /// Give the width of a block that is as wide as the page.
    pub(super) fn page(&self) -> f32 {
        BLOCKS * (self.block + FRAME) + (BLOCKS - 1.0) * GAP - FRAME
    }

    /// Give the height of a row of buttons, and make the small texts of `ui` as large as the step
    /// tells. "Larger text" makes both larger.
    pub(super) fn set_text(&self, ui: &mut Ui) -> f32 {
        let font = TextStyle::Small.resolve(ui.style());
        let size = font.size * self.step.text;
        set_small(ui, size);
        16.0_f32.max(size * 1.7).round()
    }
}

impl Step {
    /// Give the least width of the page with its frames.
    fn width(&self) -> f32 {
        BLOCKS * (self.block + FRAME) + (BLOCKS - 1.0) * GAP
    }
}

/// Set the size of the small texts in `ui`.
pub(super) fn set_small(ui: &mut Ui, size: f32) {
    if let Some(font) = ui.style_mut().text_styles.get_mut(&TextStyle::Small) {
        font.size = size;
    }
}

/// The smallest size of the content of the large window in points.
pub(super) fn least_window() -> Vec2 {
    let height = COMPACT.heights.0 + COMPACT.tables + GAP + 2.0 * FRAME;
    vec2(COMPACT.width(), height)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_free_size_selects_a_fixed_step() {
        let page = |x, y| Room::of_page(vec2(x, y));
        assert_eq!(page(1_280.0, 240.0).step, COMPACT);
        assert_eq!(page(1_100.0, 700.0).step, COMPACT, "too narrow");
        assert_eq!(page(1_200.0, 700.0).step, MEDIUM);
        assert_eq!(page(1_800.0, 240.0).step, COMPACT, "too low");
        assert_eq!(page(1_400.0, 700.0).step, NORMAL);
        assert_eq!(page(1_780.0, 800.0).step, LARGE);
        assert_eq!(page(200.0, 100.0).height, COMPACT.heights.0);
        assert_eq!(page(1_780.0, 2_000.0).height, LARGE.heights.1);
    }

    #[test]
    fn the_window_is_full_and_nothing_goes_over_its_edge() {
        let least = least_window();
        for (x, y) in [
            (least.x, least.y),
            (1_340.0, 760.0),
            (1_600.0, 700.0),
            (2_400.0, 1_300.0),
        ] {
            let room = Room::of_window(vec2(x, y));
            let width = room.page() + FRAME;
            assert!(width <= x && width > x - 2.0 * BLOCKS, "{x}: {width}");
            let height = room.height + room.tables + GAP + 2.0 * FRAME;
            assert!(height <= y, "{y}: {height}");
        }
        assert_eq!(Room::of_window(vec2(1_340.0, 760.0)).step, NORMAL);
    }
}
