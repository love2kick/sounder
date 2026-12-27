//! The waveforms in the zone boxes of Workstation (phase 186).

use eframe::egui::{Color32, Mesh, Painter, Rect};
use sounder_core::zones::ZoneDef;

use crate::controller::zone_pictures::ZoneWave;

/// The height of the zone name at the top of a box in points: the waveform is under it.
const NAME: f32 = 13.0;

/// The height of the root dots at the bottom of the map in points.
const DOT: f32 = 6.0;

/// The lowest waveform in points.
const MIN_HEIGHT: f32 = 6.0;

/// Tell if zone `index` shows its waveform: no zone over it has the same keys and
/// velocities. The `selected` zone is over all others, else the last one is.
pub fn is_on_top(zones: &[ZoneDef], index: usize, selected: Option<usize>) -> bool {
    let place = |n: usize| (zones[n].keys, zones[n].velocities);
    let is_over = |n: usize| match selected {
        Some(selected) if selected == index => false,
        Some(selected) if selected == n => true,
        _ => n > index,
    };
    !(0..zones.len()).any(|n| is_over(n) && place(n) == place(index))
}

/// Paint `wave` into the zone box `zone` with one column for each point: the
/// whole sample over the width of the box. A box that is too low has no waveform.
pub fn paint(painter: &Painter, zone: Rect, wave: &ZoneWave, color: Color32) {
    let area = Rect::from_min_max(
        zone.min + eframe::egui::vec2(1.0, NAME),
        zone.max - eframe::egui::vec2(1.0, DOT),
    );
    let columns = area.width().floor().max(0.0) as usize;
    if area.height() < MIN_HEIGHT || columns == 0 {
        return;
    }
    let (middle, half) = (area.center().y, area.height() / 2.0);
    let mut mesh = Mesh::default();
    for column in 0..columns {
        let (low, high) = ends(wave, column, columns);
        let x = area.left() + column as f32;
        // Silence is a line of one point.
        let (top, bottom) = (middle - high * half, middle - low * half);
        let bottom = bottom.max(top + 1.0);
        mesh.add_colored_rect(Rect::from_x_y_ranges(x..=x + 1.0, top..=bottom), color);
    }
    painter.add(mesh);
}

/// Give the lowest and the highest value of the part of `wave` under `column` of `columns`.
fn ends(wave: &ZoneWave, column: usize, columns: usize) -> (f32, f32) {
    let first = column * wave.len() / columns;
    let end = ((column + 1) * wave.len() / columns).max(first + 1);
    let part = &wave[first..end.min(wave.len())];
    let join = |a: (f32, f32), b: &(f32, f32)| (a.0.min(b.0), a.1.max(b.1));
    part.iter().fold((1.0, -1.0), join)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_column_has_the_ends_of_its_part_of_the_sample() {
        let wave: ZoneWave = [(-0.1, 0.1), (-0.5, 0.2), (0.0, 0.9), (-0.3, 0.0)].into();
        assert_eq!(ends(&wave, 0, 2), (-0.5, 0.2));
        assert_eq!(ends(&wave, 1, 2), (-0.3, 0.9));
        // More columns than values: a value fills some columns.
        assert_eq!(ends(&wave, 0, 8), ends(&wave, 1, 8));
        assert_eq!(ends(&wave, 7, 8), (-0.3, 0.0));
    }

    #[test]
    fn the_selected_zone_or_the_last_zone_of_a_place_shows_its_waveform() {
        let zone = |keys| ZoneDef {
            keys,
            ..ZoneDef::default()
        };
        let zones = [zone((10, 20)), zone((10, 20)), zone((30, 40))];
        let shown = |selected| [0, 1, 2].map(|n| is_on_top(&zones, n, selected));
        assert_eq!(shown(None), [false, true, true]);
        assert_eq!(shown(Some(0)), [true, false, true]);
        assert_eq!(shown(Some(2)), [false, true, true]);
    }
}
