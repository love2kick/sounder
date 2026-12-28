//! The arithmetic of a time axis: ticks, points, the zoom and the scroll.
//!
//! A view keeps its zoom and its scroll and makes a [`TimeAxis`] from them. The limits of
//! the zoom, the input and the "Follow" rules belong to the view.

use sounder_core::time::TICKS_PER_QUARTER;

/// Give the zoom (points for one quarter note) that shows `ticks` in `width` points.
pub fn zoom_for(width: f64, ticks: f64) -> f32 {
    (width / ticks * f64::from(TICKS_PER_QUARTER)) as f32
}

/// The relation of ticks and x positions of a view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimeAxis {
    /// The x position of tick `scroll`.
    pub left: f32,
    /// The tick at `left`.
    pub scroll: f64,
    /// The points for one tick.
    pub points_per_tick: f64,
}

impl TimeAxis {
    /// Make the axis with tick `scroll` at `left`. `zoom` has the points for one quarter note.
    pub fn new(left: f32, scroll: f64, zoom: f32) -> Self {
        Self {
            left,
            scroll,
            points_per_tick: f64::from(zoom) / f64::from(TICKS_PER_QUARTER),
        }
    }

    /// The x position of a tick.
    pub fn x_of(&self, tick: f64) -> f32 {
        self.left + ((tick - self.scroll) * self.points_per_tick) as f32
    }

    /// The tick at an x position.
    pub fn tick_of(&self, x: f32) -> f64 {
        self.scroll + self.ticks_in(x - self.left)
    }

    /// The ticks that `width` points show.
    pub fn ticks_in(&self, width: f32) -> f64 {
        f64::from(width) / self.points_per_tick
    }

    /// Give the scroll that puts `tick` at `x`, or the start of the song if the scroll would
    /// be before it. A zoom around the pointer uses it.
    pub fn scroll_for(&self, tick: f64, x: f32) -> f64 {
        (tick - self.ticks_in(x - self.left)).max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_and_points_convert_both_ways() {
        // 24 points for a quarter note: tick 1920 is one quarter after the left edge.
        let axis = TimeAxis::new(100.0, 960.0, 24.0);
        assert_eq!(axis.x_of(1_920.0), 124.0);
        assert_eq!(axis.tick_of(124.0), 1_920.0);
        assert_eq!(axis.ticks_in(240.0), 9_600.0);
    }

    #[test]
    fn a_zoom_keeps_the_tick_under_the_pointer() {
        let axis = TimeAxis::new(100.0, 9_600.0, 24.0);
        let tick = axis.tick_of(340.0);
        let wide = TimeAxis::new(100.0, 0.0, 48.0);
        let scroll = wide.scroll_for(tick, 340.0);
        assert_eq!(TimeAxis { scroll, ..wide }.x_of(tick), 340.0);
        // The view never starts before the song.
        assert_eq!(wide.scroll_for(960.0, 340.0), 0.0);
    }

    #[test]
    fn a_zoom_shows_a_range_in_the_width() {
        let zoom = zoom_for(480.0, 9_600.0);
        assert_eq!(zoom, 48.0);
        assert_eq!(TimeAxis::new(0.0, 0.0, zoom).ticks_in(480.0), 9_600.0);
    }
}
