//! Places of windows in the screen coordinates of macOS: points, with y up.

/// A rectangle on the screen. `x` and `y` are its left and bottom edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Area {
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) width: f64,
    pub(super) height: f64,
}

impl Area {
    fn right(&self) -> f64 {
        self.x + self.width
    }

    fn top(&self) -> f64 {
        self.y + self.height
    }

    /// Give this window with `width` and `height`. The left and the top edge stay.
    pub(super) fn resized(&self, width: f64, height: f64) -> Self {
        Self {
            x: self.x,
            y: self.top() - height,
            width,
            height,
        }
    }

    /// Tell if the user can take the title bar of this window on `screen`.
    pub(super) fn is_reachable_on(&self, screen: &Self) -> bool {
        let top = self.top();
        self.x < screen.right() && self.right() > screen.x && top > screen.y && top <= screen.top()
    }

    /// Give this window in the middle of `around` and inside `screen`. A window larger than
    /// the screen keeps its title bar on it.
    pub(super) fn centered(&self, around: &Self, screen: &Self) -> Self {
        let x = around.x + (around.width - self.width) / 2.0;
        let y = around.y + (around.height - self.height) / 2.0;
        Self {
            x: x.min(screen.right() - self.width).max(screen.x).round(),
            y: y.max(screen.y).min(screen.top() - self.height).round(),
            ..*self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(x: f64, y: f64, width: f64, height: f64) -> Area {
        Area {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn a_new_window_is_in_the_middle_of_the_main_window() {
        let screen = area(0.0, 0.0, 1440.0, 875.0);
        let main = area(100.0, 50.0, 1000.0, 800.0);
        let window = area(0.0, 0.0, 400.0, 200.0);
        let placed = window.centered(&main, &screen);
        assert_eq!(placed, area(400.0, 350.0, 400.0, 200.0));
        // A window that is too large keeps its left and its top edge on the screen.
        let large = area(0.0, 0.0, 3000.0, 2000.0).centered(&main, &screen);
        assert_eq!((large.x, large.top()), (0.0, 875.0));
        // A screen at the left of the first one has negative places.
        let left = area(-1920.0, 0.0, 1920.0, 1080.0);
        assert_eq!(window.centered(&left, &left).x, -1160.0);
        // The main window is partly under the edge of the screen.
        let low = area(0.0, -700.0, 1000.0, 800.0);
        assert_eq!(window.centered(&low, &screen).y, 0.0);
    }

    #[test]
    fn another_size_keeps_the_title_bar_at_its_place() {
        let window = area(10.0, 100.0, 300.0, 200.0);
        let larger = window.resized(500.0, 260.0);
        assert_eq!(larger, area(10.0, 40.0, 500.0, 260.0));
    }

    #[test]
    fn a_place_counts_only_if_its_title_bar_shows() {
        let screen = area(0.0, 0.0, 1440.0, 875.0);
        assert!(area(10.0, -50.0, 300.0, 200.0).is_reachable_on(&screen));
        assert!(!area(10.0, -250.0, 300.0, 200.0).is_reachable_on(&screen));
        assert!(!area(1500.0, 100.0, 300.0, 200.0).is_reachable_on(&screen));
        assert!(!area(10.0, 800.0, 300.0, 200.0).is_reachable_on(&screen));
    }
}
