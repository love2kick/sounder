//! The clip editor of an audio clip on the timeline: the waveform on a beat
//! axis, the transients and the warp markers.
//!
//! - A double-click adds a warp marker at the nearest transient (or at the
//!   pointer if no transient is near).
//! - A drag of a marker handle moves the marker to another beat: the audio
//!   between the markers plays faster or slower.
//! - A right-click on a marker handle removes it.

use std::sync::Arc;

use eframe::egui::{self, Align2, Color32, FontId, Id, Mesh, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use sounder_core::buffer::AudioBuffer;
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_model::{AudioTimelineClip, ClipId, ClipParams, ClipSource, TimelineContent};

use super::actions::{Action, EditAction};
use super::envelope::TimeAxis;
use crate::controller::{ClipRef, Controller};

/// The height of the marker handles.
const HANDLE_HEIGHT: f32 = 14.0;

/// The distance in points in which a double-click snaps to a transient.
const SNAP_POINTS: f32 = 8.0;

/// The view state: the zoom and the scroll.
#[derive(Debug, Clone, Copy)]
pub struct WarpView {
    /// Points for each quarter note.
    pub zoom: f32,
    /// The tick at the left edge.
    pub scroll: f64,
}

impl Default for WarpView {
    fn default() -> Self {
        Self {
            zoom: 60.0,
            scroll: 0.0,
        }
    }
}

/// The values that the waveform shape depends on.
#[derive(Debug, Clone, Copy, PartialEq)]
struct WaveKey {
    clip: ClipId,
    buffer: usize,
    render: u64,
    params: ClipParams,
    tempo: f64,
    scroll: f64,
    zoom: f32,
    area: Rect,
    ink: Color32,
}

/// Make the waveform of the source as one mesh: one rectangle of one point
/// for each pixel column, as high as the peak of the frames under it.
fn wave_mesh(
    audio: &AudioTimelineClip,
    buffer: &AudioBuffer,
    axis: &TimeAxis,
    waveform: Rect,
    key: &WaveKey,
) -> Mesh {
    let samples = buffer.channel(0).unwrap_or(&[]);
    let center = waveform.center().y;
    let half = waveform.height() / 2.0;
    let mut mesh = Mesh::default();
    let mut x = key.area.left();
    while x < key.area.right() {
        let from = audio.frame_of(axis.tick_of(x), key.tempo).max(0.0) as usize;
        let to =
            (audio.frame_of(axis.tick_of(x + 1.0), key.tempo).max(0.0) as usize).min(samples.len());
        if from < to {
            let step = ((to - from) / 64).max(1);
            let peak = samples[from..to]
                .iter()
                .step_by(step)
                .fold(0.0_f32, |m, s| m.max(s.abs()));
            let height = (peak.min(1.0) * half).max(0.5);
            // The same pixels as a line of one point at `x` (see the arrangement).
            mesh.add_colored_rect(
                Rect::from_x_y_ranges(x..=x + 1.0, center - height..=center + height),
                key.ink,
            );
        }
        x += 1.0;
    }
    mesh
}

/// Show the editor of audio clip `id`.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    view: &mut WarpView,
    id: ClipId,
    actions: &mut Vec<Action>,
) {
    let tempo = controller.settings().tempo;
    let Some((_, clip)) = controller.project().clip(id) else {
        return;
    };
    let TimelineContent::Audio(audio) = &clip.content else {
        return;
    };
    let ClipSource::Memory(buffer) = &audio.clip.source else {
        ui.weak("This clip streams from disk. Warp markers need a clip in memory.");
        return;
    };
    ui.horizontal(|ui| {
        ui.strong(&clip.name);
        match audio.warp {
            Some(bpm) => {
                ui.label(format!("Warp {bpm:.2} BPM, {}", audio.warp_mode.name()));
            }
            None => {
                ui.weak("Warp is off.");
                if ui.button("Turn warp on").clicked() {
                    actions.push(Action::WarpOn(id));
                }
            }
        }
        ui.weak(
            "Double-click: add a marker. Drag a marker: move it. Right-click a marker: remove it.",
        );
    });

    let area = ui.available_rect_before_wrap();
    let response = ui.allocate_rect(area, Sense::click());
    if response.hovered() {
        let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta()));
        view.zoom = (view.zoom * zoom).clamp(4.0, 2_000.0);
        let quarter = f64::from(TICKS_PER_QUARTER);
        view.scroll = (view.scroll
            - f64::from(scroll.x + scroll.y) * quarter / f64::from(view.zoom))
        .max(0.0);
    }
    let axis = TimeAxis {
        left: area.left(),
        scroll: view.scroll,
        points_per_tick: f64::from(view.zoom) / f64::from(TICKS_PER_QUARTER),
    };
    let painter = ui.painter_at(area);
    painter.rect_filled(area, 0.0, ui.visuals().extreme_bg_color);
    let waveform = Rect::from_min_max(area.min + Vec2::new(0.0, HANDLE_HEIGHT), area.max);

    // The beat grid.
    let quarter = f64::from(TICKS_PER_QUARTER);
    let mut beat = (axis.tick_of(area.left()) / quarter).floor() * quarter;
    while axis.x_of(beat) < area.right() {
        painter.vline(
            axis.x_of(beat),
            waveform.y_range(),
            Stroke::new(1.0, ui.visuals().faint_bg_color),
        );
        beat += quarter;
    }

    // The waveform of the source: each point column shows the peak of its frames.
    // The shape stays while the view and the clip do not change: the view
    // draws a frame for each move of the play position.
    let key = WaveKey {
        clip: id,
        buffer: Arc::as_ptr(buffer) as usize,
        render: audio.render_key(),
        params: audio.clip.params,
        tempo,
        scroll: view.scroll,
        zoom: view.zoom,
        area,
        ink: ui.visuals().text_color(),
    };
    let cache = Id::unique("warp view waveform");
    let mesh = match ui.data(|d| d.get_temp::<(WaveKey, Arc<Mesh>)>(cache)) {
        Some((old, mesh)) if old == key => mesh,
        _ => {
            let mesh = Arc::new(wave_mesh(audio, buffer, &axis, waveform, &key));
            ui.data_mut(|d| d.insert_temp(cache, (key, Arc::clone(&mesh))));
            mesh
        }
    };
    painter.add(egui::Shape::Mesh(mesh));
    // The play position, in the color of the play line of the piano roll.
    if let Some(tick) = controller.clip_play_position(ClipRef::Timeline(id)) {
        painter.vline(
            axis.x_of(tick),
            area.y_range(),
            Stroke::new(1.5, super::clip_editor::PLAY_COLOR),
        );
    }
    // The content range of the clip.
    let params = audio.clip.params;
    for frame in [params.source_start, params.source_end] {
        let x = axis.x_of(audio.tick_of(frame as f64, tempo));
        painter.vline(
            x,
            waveform.y_range(),
            Stroke::new(2.0, Color32::from_rgb(90, 170, 255)),
        );
    }

    // The transients.
    let transients = controller.clip_transients(id);
    let transient_color = Color32::from_white_alpha(50);
    for &frame in transients.iter() {
        let x = axis.x_of(audio.tick_of(frame as f64, tempo));
        if area.x_range().contains(x) {
            painter.vline(x, waveform.y_range(), Stroke::new(1.0, transient_color));
        }
    }

    // The warp markers with their handles.
    let marker_color = Color32::from_rgb(255, 200, 60);
    for (index, marker) in audio.markers.iter().enumerate() {
        let x = axis.x_of(marker.tick);
        let handle = Rect::from_center_size(
            Pos2::new(x, area.top() + HANDLE_HEIGHT / 2.0),
            Vec2::new(12.0, HANDLE_HEIGHT),
        );
        let drag = ui.interact(
            handle,
            Id::unique(("warp marker", id, index)),
            Sense::click_and_drag(),
        );
        let shown = match (drag.dragged(), ui.input(|i| i.pointer.hover_pos())) {
            (true, Some(pointer)) => pointer.x,
            _ => x,
        };
        painter.vline(shown, area.y_range(), Stroke::new(1.5, marker_color));
        painter.text(
            Pos2::new(shown, area.top()),
            Align2::CENTER_TOP,
            "▼",
            FontId::proportional(HANDLE_HEIGHT),
            marker_color,
        );
        if drag.drag_stopped() {
            actions.push(Action::Edit(EditAction::MoveMarker(
                id,
                index,
                axis.tick_of(shown),
            )));
        }
        drag.context_menu(|ui| {
            if ui.button("Remove warp marker").clicked() {
                actions.push(Action::Edit(EditAction::RemoveMarker(id, index)));
                ui.close();
            }
        });
    }

    if response.double_clicked()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let nearest = transients
            .iter()
            .map(|&frame| {
                (
                    frame,
                    (axis.x_of(audio.tick_of(frame as f64, tempo)) - pointer.x).abs(),
                )
            })
            .filter(|(_, distance)| *distance <= SNAP_POINTS)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(frame, _)| frame);
        let frame = nearest.unwrap_or_else(|| {
            audio
                .frame_of(axis.tick_of(pointer.x), tempo)
                .round()
                .max(1.0) as u64
        });
        if audio.warp.is_none() {
            actions.push(Action::WarpOn(id));
        }
        actions.push(Action::Edit(EditAction::AddMarker(id, frame)));
    }
}
