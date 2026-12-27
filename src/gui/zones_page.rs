//! The page "Zones" of Workstation: the sample zones on a key × velocity
//! map (phase 110).
//!
//! - The map: the keys from left to right, the velocity from the bottom to
//!   the top. Each zone is a box in the color of its round robin group. A
//!   click selects a zone. A drag on an edge of the selected zone moves the
//!   edge, a drag inside moves the zone (with its root). The change goes in
//!   at the release: one undo step. A box shows the waveform of its sample.
//! - Files from the file manager or samples from the browser that the user
//!   drops on the map become zones from the key under the pointer.
//! - The buttons: import files, a zone from a project clip, remove all.
//! - The fields of the selected zone: root, keys, velocities, tune, gain,
//!   group, loop.

use eframe::egui::{
    self, Align2, Color32, CursorIcon, Id, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui,
    pos2, vec2,
};
use sounder_core::zones::{MAX_GROUPS, ZoneDef, ZoneMap};
use sounder_engine::TrackId;

use super::actions::{Action, DialogAction, SynthAction};
use super::browser::BrowserDrag;
use super::{dnd, zone_waves};
use crate::browser::BrowserItem;
use crate::controller::zone_pictures::ZoneView;
use crate::controller::{Controller, DropPlan};
use crate::gui::info::Hint;

/// The widest key on the map in points.
const KEY_WIDTH: f32 = 8.0;

/// The narrowest key of the map in points (a narrow page makes the keys narrower).
const MIN_KEY_WIDTH: f32 = 4.0;

/// The height of the map in points.
const MAP_HEIGHT: f32 = 96.0;

/// The height of the key strip under the map in points.
const KEYS_HEIGHT: f32 = 14.0;

/// The distance in points from an edge at which a drag moves the edge.
const EDGE: f32 = 4.0;

/// The keys that the map always shows: the keys of a piano (A0 to C8).
const PIANO: (u8, u8) = (21, 108);

/// The key of new zones without a pointer on the map (C2).
const DEFAULT_KEY: u8 = 36;

/// The part of a zone that a drag moves.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Grip {
    Low,
    High,
    Soft,
    Loud,
    Body,
}

/// The state of the page between frames.
#[derive(Debug, Clone, Default)]
struct PageState {
    selected: Option<usize>,
    /// The zone that a drag changes now, as it is now.
    dragged: Option<(usize, Grip, ZoneDef)>,
}

/// The drop place of the map in the last frame, with the pass number of that frame.
#[derive(Clone, Copy)]
struct DropZone {
    pass: u64,
    rect: Rect,
    track: TrackId,
    /// The first key of the map.
    first: u8,
    /// The width of one key in points.
    key_width: f32,
}

fn drop_id() -> Id {
    Id::unique("workstation zones drop")
}

/// Give the track and the key of the zone map at `position` in the last
/// frame: files that the user drops there become zones.
pub fn zones_at(ctx: &egui::Context, position: Pos2) -> Option<(TrackId, u8)> {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<DropZone>(drop_id()))
        .filter(|zone| zone.pass + 1 >= pass && zone.rect.contains(position))
        .map(|zone| {
            let key = key_at(zone.rect, zone.first, zone.key_width, position.x);
            (zone.track, key)
        })
}

/// Put the zone map of `track` on `rect` for a test, for one frame. Each point is one key
/// from the key 60.
#[cfg(test)]
pub fn put_map(ctx: &egui::Context, rect: Rect, track: TrackId) {
    let zone = DropZone {
        pass: ctx.cumulative_pass_nr(),
        rect,
        track,
        first: 60,
        key_width: 1.0,
    };
    ctx.data_mut(|d| d.insert_temp(drop_id(), zone));
}

/// Give the width of one key of the zone map in the last frame in points.
#[cfg(test)]
pub fn key_width(ctx: &egui::Context) -> Option<f32> {
    ctx.data(|d| d.get_temp::<DropZone>(drop_id()))
        .map(|zone| zone.key_width)
}

/// Give the key at `x` on a map in `rect` that starts at key `first` with
/// keys of `width` points.
fn key_at(rect: Rect, first: u8, width: f32, x: f32) -> u8 {
    (f32::from(first) + (x - rect.left()) / width).clamp(0.0, 127.0) as u8
}

/// Give the color of round robin group `group`.
fn group_color(group: u8) -> Color32 {
    let hue = f32::from(group) / f32::from(MAX_GROUPS);
    egui::ecolor::Hsva::new(0.55 + hue, 0.55, 0.85, 1.0).into()
}

/// Show the zones of the Workstation of `track`.
pub fn show(ui: &mut Ui, controller: &Controller, track: TrackId, actions: &mut Vec<Action>) {
    let Some(view) = controller.zone_view(track) else {
        return;
    };
    let map = &*view.map;
    let state_id = Id::unique(("workstation zones page", track.0));
    let mut state = ui
        .data(|d| d.get_temp::<PageState>(state_id))
        .unwrap_or_default();
    state.selected = state.selected.filter(|i| *i < map.zones.len());
    buttons(ui, controller, track, map, state.selected, actions);
    let key = zone_map(ui, track, &view, &mut state, actions);
    ui.label(
        RichText::new(format!(
            "{} zones. Drop WAV files or browser samples on the map: they start at the key under the pointer{}.",
            map.zones.len(),
            key.map_or(String::new(), |k| format!(" ({})", key_name(k)))
        ))
        .small()
        .weak(),
    );
    if let Some(index) = state.selected {
        zone_fields(ui, track, map, index, actions);
    }
    ui.data_mut(|d| d.insert_temp(state_id, state));
}

/// Show the buttons of the page.
fn buttons(
    ui: &mut Ui,
    controller: &Controller,
    track: TrackId,
    map: &ZoneMap,
    selected: Option<usize>,
    actions: &mut Vec<Action>,
) {
    let key = selected
        .and_then(|i| map.zones.get(i))
        .map_or(DEFAULT_KEY, |z| z.keys.1.saturating_add(1).min(127));
    ui.horizontal(|ui| {
        if ui
            .small_button("Import…")
            .hint("Import WAV files as zones: one file spans an octave around its root (a note name in the file name, else the key), more files get one key each from the key")
            .clicked()
        {
            actions.push(DialogAction::Zones(track, key).into());
        }
        ui.menu_button(RichText::new("Clip").small(), |ui| {
            let clips = controller.audio_clips();
            if clips.is_empty() {
                ui.label("The project has no audio clips");
            }
            for (clip, clip_track, name) in clips {
                if ui.button(format!("{name} (track {clip_track})")).clicked() {
                    actions.push(SynthAction::AddZoneClip(track, clip, key).into());
                    ui.close();
                }
            }
        })
        .response
        .hint("Add a zone with the audio of a clip of the project (at most 20 s, kept in the project)");
        if !map.zones.is_empty()
            && ui
                .small_button("Remove all")
                .hint("Remove all zones")
                .clicked()
        {
            actions.push(SynthAction::SetZones(track, ZoneMap::default()).into());
        }
    });
}

/// Show the map and take the clicks, drags and drops. Give the key under the pointer.
fn zone_map(
    ui: &mut Ui,
    track: TrackId,
    view: &ZoneView,
    state: &mut PageState,
    actions: &mut Vec<Action>,
) -> Option<u8> {
    let map = &*view.map;
    // The piano keys and the keys of all zones.
    let first = map.zones.iter().map(|z| z.keys.0).fold(PIANO.0, u8::min);
    let last = map.zones.iter().map(|z| z.keys.1).fold(PIANO.1, u8::max);
    let keys = f32::from(last - first + 1);
    let key_width = (ui.available_width() / keys).clamp(MIN_KEY_WIDTH, KEY_WIDTH);
    let size = vec2(keys * key_width, MAP_HEIGHT + KEYS_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let map_rect = Rect::from_min_size(rect.min, vec2(size.x, MAP_HEIGHT));
    let pass = ui.ctx().cumulative_pass_nr();
    ui.data_mut(|d| {
        d.insert_temp(
            drop_id(),
            DropZone {
                pass,
                rect: map_rect,
                track,
                first,
                key_width,
            },
        );
    });
    let x_of = |key: f32| map_rect.left() + (key - f32::from(first)) * key_width;
    let key_at = |x: f32| key_at(map_rect, first, key_width, x);
    let y_of = |velocity: f32| map_rect.bottom() - velocity / 127.0 * MAP_HEIGHT;
    let zone_rect = |z: &ZoneDef| {
        Rect::from_min_max(
            pos2(x_of(f32::from(z.keys.0)), y_of(f32::from(z.velocities.1))),
            pos2(
                x_of(f32::from(z.keys.1) + 1.0),
                y_of(f32::from(z.velocities.0) - 1.0),
            ),
        )
    };
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals().clone();
    painter.rect_filled(map_rect, 2.0, visuals.extreme_bg_color);
    // The octaves and the key strip.
    for key in first..=last {
        let x = x_of(f32::from(key));
        let black = matches!(key % 12, 1 | 3 | 6 | 8 | 10);
        let strip = Rect::from_min_size(pos2(x, map_rect.bottom()), vec2(key_width, KEYS_HEIGHT));
        painter.rect_filled(
            strip.shrink2(vec2(0.3, 0.0)),
            0.0,
            if black {
                super::theme::KEY_BLACK
            } else {
                super::theme::KEY_WHITE
            },
        );
        if key % 12 == 0 {
            painter.vline(
                x,
                map_rect.y_range(),
                Stroke::new(
                    0.5,
                    sounder_ui::widgets::dim_color(&visuals).gamma_multiply(0.4),
                ),
            );
            painter.text(
                pos2(x + 2.0, map_rect.bottom() - 1.0),
                Align2::LEFT_BOTTOM,
                key_name(key),
                super::small_font(ui.style()),
                visuals.text_color(),
            );
        }
    }
    // The zones: the dragged zone as it is now.
    let shown = |i: usize| match &state.dragged {
        Some((d, _, zone)) if *d == i => zone.clone(),
        _ => map.zones[i].clone(),
    };
    for (i, wave) in view.waves.iter().enumerate().take(map.zones.len()) {
        let zone = shown(i);
        let r = zone_rect(&zone);
        let color = group_color(zone.group);
        let selected = state.selected == Some(i);
        painter.rect_filled(
            r,
            1.0,
            color.gamma_multiply(if selected { 0.55 } else { 0.3 }),
        );
        if let Some(wave) = wave
            && zone_waves::is_on_top(&map.zones, i, state.selected)
        {
            zone_waves::paint(&painter, r, wave, color.gamma_multiply(0.7));
        }
        let stroke = Stroke::new(if selected { 2.0 } else { 1.0 }, color);
        painter.rect_stroke(r, 1.0, stroke, StrokeKind::Inside);
        let root = x_of(f32::from(zone.root) + 0.5);
        painter.circle_filled(pos2(root, map_rect.bottom() - 3.0), 2.5, color);
        if r.width() > 24.0 {
            painter.text(
                r.left_top() + vec2(2.0, 1.0),
                Align2::LEFT_TOP,
                &zone.name,
                super::small_font(ui.style()),
                visuals.text_color(),
            );
        }
    }
    let pointer = response.hover_pos();
    let key = pointer
        .filter(|p| map_rect.contains(*p))
        .map(|p| key_at(p.x));
    let velocity_at = |y: f32| {
        ((map_rect.bottom() - y) / MAP_HEIGHT * 127.0)
            .round()
            .clamp(1.0, 127.0) as u8
    };
    // The grip under the pointer on the selected zone.
    let selected = state.selected;
    let grip_at = |p: Pos2| -> Option<(usize, Grip)> {
        let i = selected?;
        let r = zone_rect(&map.zones[i]);
        if !r.expand(EDGE).contains(p) {
            return None;
        }
        Some(if (p.x - r.left()).abs() < EDGE {
            (i, Grip::Low)
        } else if (p.x - r.right()).abs() < EDGE {
            (i, Grip::High)
        } else if (p.y - r.bottom()).abs() < EDGE {
            (i, Grip::Soft)
        } else if (p.y - r.top()).abs() < EDGE {
            (i, Grip::Loud)
        } else {
            (i, Grip::Body)
        })
    };
    if let Some((_, grip)) = pointer.and_then(grip_at) {
        ui.ctx().set_cursor_icon(match grip {
            Grip::Low | Grip::High => CursorIcon::ResizeHorizontal,
            Grip::Soft | Grip::Loud => CursorIcon::ResizeVertical,
            Grip::Body => CursorIcon::Grab,
        });
    }
    if response.clicked()
        && let Some(p) = response.interact_pointer_pos()
    {
        // The last zone under the pointer is on top.
        state.selected = (0..map.zones.len())
            .rev()
            .find(|&i| zone_rect(&map.zones[i]).contains(p));
    }
    if response.drag_started()
        && let Some(p) = ui.input(|i| i.pointer.press_origin())
        && let Some((i, grip)) = grip_at(p)
    {
        state.dragged = Some((i, grip, map.zones[i].clone()));
    }
    if let (Some((i, grip, zone)), Some(p)) = (&mut state.dragged, response.interact_pointer_pos())
    {
        let old = &map.zones[*i];
        let key = key_at(p.x);
        let velocity = velocity_at(p.y);
        match grip {
            Grip::Low => zone.keys.0 = key.min(old.keys.1),
            Grip::High => zone.keys.1 = key.max(old.keys.0),
            Grip::Soft => zone.velocities.0 = velocity.min(old.velocities.1),
            Grip::Loud => zone.velocities.1 = velocity.max(old.velocities.0),
            Grip::Body => {
                let start = ui
                    .input(|input| input.pointer.press_origin())
                    .map_or(key, |o| key_at(o.x));
                let shift = (i32::from(key) - i32::from(start))
                    .clamp(-i32::from(old.keys.0), 127 - i32::from(old.keys.1));
                let moved = |k: u8| (i32::from(k) + shift).clamp(0, 127) as u8;
                zone.keys = (moved(old.keys.0), moved(old.keys.1));
                zone.root = moved(old.root);
            }
        }
    }
    if response.drag_stopped()
        && let Some((i, _, zone)) = state.dragged.take()
        && zone != map.zones[i]
    {
        let mut new = map.clone();
        new.zones[i] = zone;
        actions.push(SynthAction::SetZones(track, new).into());
    }
    // A sample from the browser becomes a zone at the key under the pointer.
    dnd::target::<BrowserDrag>(ui, &response, |drag| match &drag.0 {
        BrowserItem::Sample(path) => Ok(DropPlan {
            doing: format!("Add a zone with {}", file_name(path)),
            done: format!("Zone with {} added", file_name(path)),
        }),
        _ => Err("Drop a sample here".into()),
    });
    if let Some(drag) = dnd::take::<BrowserDrag>(&response)
        && let BrowserItem::Sample(path) = &drag.0
    {
        actions.push(Action::Synth(SynthAction::AddZoneFiles(
            track,
            vec![path.clone()],
            key.unwrap_or(DEFAULT_KEY),
        )));
    }
    response.hint("The zones with the waveforms of their samples: keys from left to right, velocity from the bottom up. Click a zone to select it. Drag its edges or the zone. Drop WAV files or browser samples here.");
    key
}

/// Give the file name of `path` for people.
fn file_name(path: &std::path::Path) -> String {
    path.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// Give the name of `key` (C4 = 60).
fn key_name(key: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!(
        "{}{}",
        NAMES[usize::from(key % 12)],
        i32::from(key / 12) - 1
    )
}

/// Show the fields of zone `index`.
fn zone_fields(
    ui: &mut Ui,
    track: TrackId,
    map: &ZoneMap,
    index: usize,
    actions: &mut Vec<Action>,
) {
    let mut zone = map.zones[index].clone();
    let before = zone.clone();
    let mut remove = false;
    ui.horizontal_wrapped(|ui| {
        let source = match (&zone.file, &zone.data) {
            (Some(file), _) => file.clone(),
            (None, Some(data)) => format!(
                "embedded, {:.1} s",
                data.frames.len() as f32 / data.rate.max(1.0)
            ),
            (None, None) => "no sample".into(),
        };
        ui.label(
            RichText::new(format!("Zone {}: {}", index + 1, zone.name))
                .small()
                .strong(),
        )
        .hint(source);
        let field = |ui: &mut Ui,
                     label: &str,
                     value: &mut u8,
                     range: std::ops::RangeInclusive<u8>,
                     hint: &str| {
            ui.label(RichText::new(label).small());
            ui.add(egui::DragValue::new(value).range(range)).hint(hint);
        };
        field(
            ui,
            "Root",
            &mut zone.root,
            0..=127,
            "The key at which the sample plays at its own pitch",
        );
        field(ui, "Keys", &mut zone.keys.0, 0..=127, "The lowest key");
        field(ui, "–", &mut zone.keys.1, 0..=127, "The highest key");
        field(
            ui,
            "Velocity",
            &mut zone.velocities.0,
            1..=127,
            "The lowest velocity: velocity layers have ranges side by side",
        );
        field(
            ui,
            "–",
            &mut zone.velocities.1,
            1..=127,
            "The highest velocity",
        );
        field(
            ui,
            "Group",
            &mut zone.group,
            0..=MAX_GROUPS - 1,
            "The round robin group: the notes play the groups one after the other",
        );
        ui.label(RichText::new("Tune").small());
        ui.add(
            egui::DragValue::new(&mut zone.tune)
                .range(-1_200.0..=1_200.0)
                .suffix(" ct"),
        )
        .hint("The tune in cents");
        ui.label(RichText::new("Gain").small());
        ui.add(
            egui::DragValue::new(&mut zone.gain)
                .range(-48.0..=12.0)
                .speed(0.1)
                .suffix(" dB"),
        )
        .hint("The gain of the zone");
        let mut looped = zone.looped.is_some();
        if ui
            .checkbox(&mut looped, "Loop")
            .hint("Loop the sample between the start and the end frame while the note is held")
            .changed()
        {
            let frames = zone.data.as_ref().map_or(48_000, |d| d.frames.len() as u32);
            zone.looped = looped.then_some((0, frames));
        }
        if let Some((start, end)) = &mut zone.looped {
            ui.add(egui::DragValue::new(start).speed(100.0))
                .hint("The loop start in frames");
            ui.add(egui::DragValue::new(end).speed(100.0))
                .hint("The loop end in frames");
        }
        remove = ui.small_button("✕").hint("Remove the zone").clicked();
    });
    if remove {
        let mut new = map.clone();
        new.zones.remove(index);
        actions.push(SynthAction::SetZones(track, new).into());
    } else if zone != before {
        let mut new = map.clone();
        new.zones[index] = zone;
        actions.push(SynthAction::SetZones(track, new).into());
    }
}
