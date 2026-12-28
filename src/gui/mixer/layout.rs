//! The sizes of the mixer: the parts of a strip, the places of the tracks and the zoom.

use eframe::egui::{Pos2, Rect};
use sounder_engine::{ChannelTarget, TrackId};
use sounder_model::{Project, TrackModel};

use super::{MixerUi, StripSize, routing_rows, strip};
use crate::controller::Controller;
use crate::gui::groups::{self, BAND};
use crate::settings::{MAX_STRIP_WIDTH, MIN_STRIP_WIDTH};

/// The space between two strips in points.
pub(super) const GAP: f32 = 2.0;

/// The space before and after a group, also in another group, and between the three areas in points.
pub(super) const GROUP_GAP: f32 = 8.0;

/// The height of the row with the titles of the three areas in points.
pub(super) const HEADER: f32 = 22.0;

/// The smallest width of the area of the return tracks: its title fits.
const RETURNS_WIDTH: f32 = 2.0 * MIN_STRIP_WIDTH + GAP;

/// The largest part of the mixer for the return tracks while the tracks need
/// the room: more return tracks scroll.
const MAX_RETURNS_PART: f32 = 0.3;

/// The smallest height of the volume fader in points: a lower mixer area scrolls.
pub(super) const MIN_FADER: f32 = 120.0;

/// The height of the fader in points that all lines of the effects need: with a
/// lower fader the effects are one line.
const FULL_FADER: f32 = 200.0;

/// The height of the fader in points that the high rows need: with a lower
/// fader the rows are low.
const HIGH_ROWS_FADER: f32 = 140.0;

/// The lines of the effects of a strip in a high mixer area.
pub(super) const EFFECT_LINES: usize = 4;

/// The room for a scroll bar in points: under the strips and at the right.
const SCROLL_BAR_ROOM: f32 = 14.0;

/// The sizes of the strips for the mixer area: the same for each strip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Layout {
    /// The width of a strip in points.
    pub(super) width: f32,
    /// The rows of bands over the tracks: the nesting depth of the groups.
    pub(super) bands: usize,
    /// Tells if the routing rows show.
    pub(super) routing: bool,
    /// The lines of the effects: [`EFFECT_LINES`], or 1 in a low area.
    pub(super) effect_lines: usize,
    /// The heights of the rows.
    pub(super) rows: strip::Rows,
    /// The rows of the sends. The master has its loudness there.
    pub(super) send_rows: usize,
    /// The height of the fader in points.
    pub(super) fader: f32,
}

impl Layout {
    /// Give the place of the width between the smallest (0) and the largest (1).
    pub(super) fn wideness(&self) -> f32 {
        (self.width - MIN_STRIP_WIDTH) / (MAX_STRIP_WIDTH - MIN_STRIP_WIDTH)
    }

    /// Give the height of a strip in points.
    pub(super) fn strip_height(&self) -> f32 {
        self.fixed() + self.effects() + self.fader
    }

    /// Give the height of the effects in points.
    pub(super) fn effects(&self) -> f32 {
        self.effect_lines as f32 * self.rows.effect
    }

    /// Give the height of the parts of a strip that do not change with the area.
    fn fixed(&self) -> f32 {
        let routing = if self.routing {
            routing_rows::HEIGHT
        } else {
            0.0
        };
        self.rows.fixed() + routing + self.send_rows as f32 * self.rows.send
    }

    /// Give the height of all strips with the bands of the groups in points.
    pub(super) fn height(&self) -> f32 {
        self.bands as f32 * BAND + self.strip_height()
    }

    /// Set the lines of the effects, the rows and the fader for `room` points of height.
    pub(super) fn fit(mut self, room: f32) -> Self {
        let fader =
            |layout: &Self| room - layout.bands as f32 * BAND - layout.fixed() - layout.effects();
        self.effect_lines = EFFECT_LINES;
        self.rows = strip::Rows::HIGH;
        if fader(&self) < FULL_FADER {
            self.effect_lines = 1;
        }
        if fader(&self) < HIGH_ROWS_FADER {
            self.rows = strip::Rows::LOW;
        }
        self.fader = fader(&self).max(MIN_FADER).floor();
        self
    }
}

/// A track strip and its place in the row of the tracks.
pub(super) struct TrackPlace<'a> {
    pub(super) track: &'a TrackModel,
    /// The place of the track in the project.
    pub(super) index: usize,
    /// The groups that hold the track, from the outer one. A group track is in its own group.
    pub(super) groups: Vec<TrackId>,
    /// The left edge in points from the start of the row.
    pub(super) left: f32,
}

/// Give the visible tracks with their groups. The left edges are the sums of the
/// gaps: [`place_tracks`] adds the widths.
pub(super) fn track_row(project: &Project) -> Vec<TrackPlace<'_>> {
    let mut row: Vec<TrackPlace<'_>> = Vec::new();
    for (index, track) in project.tracks().iter().enumerate() {
        if project.is_hidden(track.id) {
            continue;
        }
        let groups = groups::path(project, track);
        let left = row.last().map_or(0.0, |last| {
            let same = last.groups == groups;
            last.left + if same { GAP } else { GROUP_GAP }
        });
        row.push(TrackPlace {
            track,
            index,
            groups,
            left,
        });
    }
    row
}

/// Move the tracks of `row` to their places with strips of `width` points.
pub(super) fn place_tracks(row: &mut [TrackPlace<'_>], width: f32) {
    for (index, place) in row.iter_mut().enumerate() {
        place.left += index as f32 * width;
    }
}

/// Give the width of a strip, so that all channels fit into `area` points, but
/// at most `most` points: `gaps` are the gaps of the `tracks`, `returns` is the
/// count of the return tracks.
pub(super) fn fit_width(area: f32, (tracks, gaps): (usize, f32), returns: usize, most: f32) -> f32 {
    let fixed = gaps + 2.0 * GROUP_GAP;
    let (room, count) = if returns < 2 {
        (area - fixed - RETURNS_WIDTH, tracks + 1)
    } else {
        let gaps = (returns - 1) as f32 * GAP;
        (area - fixed - gaps, tracks + returns + 1)
    };
    (room / count as f32).floor().clamp(MIN_STRIP_WIDTH, most)
}

/// The places of the three areas and the width of a strip.
pub(super) struct Columns {
    /// The width of a strip in whole points: the edges stay sharp.
    pub(super) width: f32,
    /// The areas of the tracks, the return tracks and the master.
    pub(super) areas: [Rect; 3],
    /// The width of all tracks and of all return tracks in points.
    pub(super) contents: [f32; 2],
}

impl Columns {
    /// Divide `area`. `tracks` has the count and the gaps of the tracks,
    /// `returns` is the count of the return tracks.
    pub(super) fn new(area: Rect, strips: StripSize, tracks: (usize, f32), returns: usize) -> Self {
        let mut width = strips.width.round();
        if strips.fit {
            width = fit_width(area.width(), tracks, returns, width);
        }
        let tracks_width = tracks.1 + tracks.0 as f32 * width;
        let returns_width = (returns as f32 * (width + GAP) - GAP).max(0.0);
        let free = area.width() - width - 2.0 * GROUP_GAP - tracks_width;
        let most = free.max(area.width() * MAX_RETURNS_PART);
        let returns_room = returns_width.min(most).max(RETURNS_WIDTH);
        let part = |left: f32, right: f32| {
            Rect::from_x_y_ranges(left.max(area.left())..=right, area.y_range())
        };
        let master = part(area.right() - width, area.right());
        let end = master.left() - GROUP_GAP;
        let buses = part(end - returns_room, end);
        let end = (buses.left() - GROUP_GAP).max(area.left());
        Self {
            width,
            areas: [part(area.left(), end), buses, master],
            contents: [tracks_width, returns_width],
        }
    }

    /// Tell if the tracks and if the return tracks need a scroll.
    pub(super) fn scrolls(&self) -> [bool; 2] {
        [0, 1].map(|index| self.contents[index] > self.areas[index].width())
    }

    /// Give the room for the scroll bar under the strips in points.
    pub(super) fn bar(&self) -> f32 {
        if self.scrolls().contains(&true) {
            SCROLL_BAR_ROOM
        } else {
            0.0
        }
    }

    /// Give the largest scroll of the tracks in points.
    pub(super) fn max_offset(&self) -> f32 {
        (self.contents[0] - self.areas[0].width()).max(0.0)
    }
}

/// The places of all parts of the mixer in one frame.
pub(super) struct Places<'a> {
    /// The visible tracks: with the gaps only until [`place_tracks`].
    pub(super) row: Vec<TrackPlace<'a>>,
    pub(super) columns: Columns,
    pub(super) layout: Layout,
    /// The area under the titles.
    pub(super) body: Rect,
    /// Tells if the strips are higher than `body`: they scroll up and down.
    pub(super) tall: bool,
}

impl<'a> Places<'a> {
    /// Divide `area` for the channels of the project.
    pub(super) fn new(area: Rect, mixer: &MixerUi, controller: &'a Controller) -> Self {
        let project = controller.project();
        let returns = project.returns().len();
        let row = track_row(project);
        let gaps = row.last().map_or(0.0, |last| last.left);
        let divide = |area: Rect| Columns::new(area, mixer.strips, (row.len(), gaps), returns);
        let body = area.with_min_y(area.top() + HEADER);
        let mut columns = divide(area);
        let mut layout = Layout {
            width: columns.width,
            bands: row.iter().map(|t| t.groups.len()).max().unwrap_or(0),
            routing: mixer.routing,
            effect_lines: 1,
            rows: strip::Rows::HIGH,
            // The master shows its loudness in two rows and the cue volume in the third one.
            send_rows: returns.max(2 + usize::from(controller.cue_db().is_some())),
            fader: MIN_FADER,
        }
        .fit(body.height() - columns.bar());
        // A low area scrolls: its scroll bar is at the right edge.
        let tall = layout.height() + columns.bar() > body.height();
        if tall {
            columns = divide(area.with_max_x(area.right() - SCROLL_BAR_ROOM));
            layout.width = columns.width;
        }
        Self {
            row,
            columns,
            layout,
            body,
            tall,
        }
    }
}

/// Give the scroll of the tracks after the width of a strip goes from `old` to
/// `new`, so that the point of the strips at `x` points in the view stays at its
/// place. `row` has the gaps only, `offset` is the scroll before.
fn anchored_offset(row: &[TrackPlace<'_>], [old, new]: [f32; 2], offset: f32, x: f32) -> f32 {
    let at = offset + x;
    let left = |index: usize, width: f32| row[index].left + index as f32 * width;
    let index = (0..row.len()).rev().find(|i| left(*i, old) <= at);
    let Some(index) = index else {
        return offset;
    };
    let inside = at - left(index, old);
    let part = inside.min(old);
    left(index, new) + part / old * new + (inside - part) - x
}

/// Give the scroll of the tracks for the new width in `columns`. The strip under
/// the pointer stays at its place while the wheel (`pointer`) changes the width,
/// else the selected strip if it shows, else the center of the view.
pub(super) fn zoomed_offset(
    row: &[TrackPlace<'_>],
    mixer: &MixerUi,
    columns: &Columns,
    pointer: Option<Pos2>,
) -> f32 {
    let widths = [mixer.shown_width, columns.width];
    let view = columns.areas[0];
    let offset = mixer.offset;
    if let Some(pointer) = pointer.filter(|p| view.x_range().contains(p.x)) {
        return anchored_offset(row, widths, offset, pointer.x - view.left());
    }
    let selected = row
        .iter()
        .position(|t| mixer.selected == Some(ChannelTarget::Track(t.track.id)));
    if let Some(index) = selected {
        let left = |width: f32| row[index].left + index as f32 * width;
        let center = left(widths[0]) + widths[0] / 2.0 - offset;
        if (0.0..=view.width()).contains(&center) {
            let new = anchored_offset(row, widths, offset, center);
            // The full strip stays in the view.
            let last = left(widths[1]);
            return new.max(last + widths[1] - view.width()).min(last);
        }
    }
    anchored_offset(row, widths, offset, view.width() / 2.0)
}
