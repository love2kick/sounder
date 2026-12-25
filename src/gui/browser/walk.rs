//! The walk through the browser list with the keys: the next row, the rest of the
//! selection before a sound starts, and the marks of the heard rows.

use std::collections::{HashSet, VecDeque};
use std::time::Duration;

use eframe::egui;

/// The time in seconds that the selection rests on a row before its sound starts.
/// A held key scrolls faster, so it scrolls without sound.
pub const REST_SECONDS: f64 = 0.15;

/// The most rows with a mark. The oldest marks go first.
const MAX_HEARD: usize = 5_000;

/// The row that waits for its sound.
#[derive(Debug, Default)]
pub struct Rest {
    /// The key of the row, and the time in seconds when its sound starts.
    waiting: Option<(String, f64)>,
}

impl Rest {
    /// Let the row `key` wait from `now` (seconds). The row before does not wait any more.
    pub fn start(&mut self, key: &str, now: f64) {
        self.waiting = Some((key.to_owned(), now + REST_SECONDS));
    }

    /// Forget the row that waits.
    pub fn cancel(&mut self) {
        self.waiting = None;
    }

    /// Give the key of the row one time, when the selection rested on it. Before
    /// that, ask for a frame at the right time.
    pub fn ready(&mut self, ctx: &egui::Context) -> Option<String> {
        let (_, due) = self.waiting.as_ref()?;
        let left = due - ctx.input(|i| i.time);
        if left > 0.0 {
            ctx.request_repaint_after(Duration::from_secs_f64(left));
            return None;
        }
        self.waiting.take().map(|(key, _)| key)
    }
}

/// The keys of the rows whose sound the person heard in this program run.
#[derive(Debug, Default)]
pub struct Heard {
    keys: HashSet<String>,
    /// The keys, the oldest first.
    order: VecDeque<String>,
    /// The number of sound starts that the marks have (see `Controller::heard_item`).
    pub seen: u64,
}

impl Heard {
    /// Mark a row.
    pub fn add(&mut self, key: String) {
        if !self.keys.insert(key.clone()) {
            return;
        }
        self.order.push_back(key);
        if self.order.len() > MAX_HEARD
            && let Some(old) = self.order.pop_front()
        {
            self.keys.remove(&old);
        }
    }

    /// Tell if a row has a mark.
    pub fn has(&self, key: &str) -> bool {
        self.keys.contains(key)
    }

    /// The number of marked rows.
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    /// Remove all marks. The sound that plays now gets no new mark.
    pub fn clear(&mut self) {
        self.keys.clear();
        self.order.clear();
    }
}

/// Find the row `selected` in the list. One item can have two rows (for example in
/// "Favorites" and in its folder): the row nearest to the last place `near` counts.
pub fn position(rows: &[String], selected: Option<&str>, near: usize) -> Option<usize> {
    let selected = selected?;
    if rows.get(near).is_some_and(|key| key == selected) {
        return Some(near);
    }
    let same = rows.iter().enumerate().filter(|(_, key)| *key == selected);
    same.map(|(index, _)| index)
        .min_by_key(|index| index.abs_diff(near))
}

/// Give the row `steps` rows after `index` (before it with a negative number), or the
/// first row without a selection. The walk stops at the first and the last row.
/// `None` for an empty list.
pub fn step(count: usize, index: Option<usize>, steps: isize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    Some(index.map_or(0, |i| i.saturating_add_signed(steps).min(last)))
}

/// Give the row `steps` rows after `index` as [`step`] does, but go around: after the last
/// row comes the first one.
pub fn around(count: usize, index: Option<usize>, steps: isize) -> Option<usize> {
    let at = index.map_or(0, |i| {
        (i as isize + steps).rem_euclid(count.max(1) as isize)
    });
    (count > 0).then_some(at as usize)
}

/// Give the next row after `index` (or before it) that `wanted` takes. Without a
/// selection the search starts at the first row, or at the last row.
pub fn next_where(
    count: usize,
    index: Option<usize>,
    down: bool,
    wanted: impl Fn(usize) -> bool,
) -> Option<usize> {
    if down {
        (index.map_or(0, |i| i + 1)..count).find(|&i| wanted(i))
    } else {
        (0..index.unwrap_or(count).min(count))
            .rev()
            .find(|&i| wanted(i))
    }
}

/// Tell why no next row without a mark exists: `sounds` rows have a sound, and
/// `heard` of them have a mark.
pub fn no_next_text(sounds: usize, heard: usize, down: bool) -> String {
    match (sounds, heard) {
        (0, _) => "No row here has a sound.".to_owned(),
        (1, 1) => "The only row with a sound is heard.".to_owned(),
        _ if sounds == heard => format!("All {sounds} rows are heard."),
        _ if down => "No new sound below. Ctrl+Up looks above.".to_owned(),
        _ => "No new sound above. Ctrl+Down looks below.".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(names: &[&str]) -> Vec<String> {
        names.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn up_and_down_step_through_the_rows_and_stop_at_the_ends() {
        assert_eq!(step(3, None, 1), Some(0));
        assert_eq!(step(3, Some(0), 1), Some(1));
        assert_eq!(step(3, Some(0), 5), Some(2));
        assert_eq!(step(3, Some(2), 1), Some(2));
        assert_eq!(step(3, Some(1), -1), Some(0));
        assert_eq!(step(3, Some(0), -1), Some(0));
        assert_eq!(step(0, None, 1), None);
        assert_eq!(step(0, Some(4), 1), None);
        // A compare goes around.
        assert_eq!(around(3, Some(2), 1), Some(0));
        assert_eq!(around(3, Some(0), -1), Some(2));
        assert_eq!(around(3, Some(1), 4), Some(2));
        assert_eq!(around(3, None, 1), Some(0));
        assert_eq!(around(1, Some(0), 1), Some(0));
        assert_eq!(around(0, None, 1), None);
    }

    /// An item with two rows does not send the walk back to its first row.
    #[test]
    fn the_selected_row_is_the_one_near_the_last_place() {
        let rows = rows(&["a", "b", "x", "y", "b", "z"]);
        assert_eq!(position(&rows, Some("b"), 4), Some(4));
        assert_eq!(position(&rows, Some("b"), 5), Some(4));
        assert_eq!(position(&rows, Some("b"), 0), Some(1));
        assert_eq!(position(&rows, Some("gone"), 0), None);
        assert_eq!(position(&rows, None, 0), None);
    }

    #[test]
    fn the_next_row_jumps_over_the_rows_with_a_mark() {
        let heard = [true, false, true, true, false];
        let next = |index, down| next_where(5, index, down, |i| !heard[i]);
        assert_eq!(next(Some(1), true), Some(4));
        assert_eq!(next(Some(4), true), None);
        assert_eq!(next(Some(4), false), Some(1));
        assert_eq!(next(Some(1), false), None);
        assert_eq!(next(None, true), Some(1));
        assert_eq!(next(None, false), Some(4));
        assert_eq!(next(Some(9), false), Some(4));
        assert_eq!(no_next_text(48, 48, true), "All 48 rows are heard.");
        assert!(no_next_text(48, 47, true).starts_with("No new sound below"));
        assert!(no_next_text(48, 47, false).starts_with("No new sound above"));
        assert!(no_next_text(1, 1, true).starts_with("The only row"));
        assert!(no_next_text(0, 0, true).starts_with("No row"));
    }

    #[test]
    fn the_oldest_marks_go_first() {
        let mut heard = Heard::default();
        for n in 0..MAX_HEARD + 2 {
            heard.add(n.to_string());
            heard.add(n.to_string());
        }
        assert_eq!(heard.len(), MAX_HEARD);
        assert!(!heard.has("1") && heard.has("2"));
        heard.clear();
        assert_eq!(heard.len(), 0);
        assert!(!heard.has("2"));
    }

    #[test]
    fn a_row_is_ready_one_time_after_its_rest() {
        let ctx = egui::Context::default();
        let mut rest = Rest::default();
        let at = |rest: &mut Rest, time: f64| {
            let mut ready = None;
            let input = egui::RawInput {
                time: Some(time),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| ready = rest.ready(ui.ctx()));
            output.textures_delta.clear();
            ready
        };
        assert_eq!(at(&mut rest, 1.0), None);
        rest.start("a", 1.0);
        assert_eq!(at(&mut rest, 1.1), None);
        rest.start("b", 1.1);
        assert_eq!(at(&mut rest, 1.2), None);
        assert_eq!(at(&mut rest, 1.26).as_deref(), Some("b"));
        assert_eq!(at(&mut rest, 1.3), None);
        rest.start("c", 2.0);
        rest.cancel();
        assert_eq!(at(&mut rest, 3.0), None);
    }
}
