//! The content of the clips: waveforms and notes as meshes that stay between the frames.

use eframe::egui::{self, Align2, Color32, Pos2, Rect, Stroke, Vec2};
use sounder_core::buffer::AudioBuffer;
use sounder_engine::ClipSource;
use sounder_model::{ClipParams, TimelineClip, TimelineContent, TrackModel};
use std::sync::Arc;

use super::ArrangementUi;
use crate::gui::label_font;
use crate::overview::Peaks;

/// A finished overview of a worker thread: the source address, the overview
/// and the source. The source stays alive until the view takes the overview,
/// so no new source gets its address before.
type PeaksDone = (usize, Arc<Peaks>, ClipSource);

/// The channel of the overviews that worker threads make.
pub(super) type PeaksChannel = (
    std::sync::mpsc::Sender<PeaksDone>,
    std::sync::mpsc::Receiver<PeaksDone>,
);

/// Give the address of the audio data of a clip source: the key of its overview.
fn source_key(source: &ClipSource) -> usize {
    match source {
        ClipSource::Memory(buffer) => Arc::as_ptr(buffer) as usize,
        ClipSource::Stream(cache) => Arc::as_ptr(cache) as usize,
    }
}

/// The values that a waveform shape depends on. A change of one of them
/// makes the shape again. The place of the clip on the screen is not part of
/// the key: a scroll moves the shape (see [`ClipMesh`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct WaveKey {
    buffer: usize,
    params: ClipParams,
    frames_per_tick: f64,
    points_per_tick: f64,
    /// The size of the clip body in points.
    size: Vec2,
}

/// What the note mesh of a MIDI clip depends on: the project revision (each
/// note edit changes it), the tempo, the zoom and the size of the clip body.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct NotesKey {
    revision: u64,
    tempo: f64,
    points_per_tick: f64,
    size: Vec2,
}

/// The shape of the content of a clip (the waveform or the notes) as one
/// mesh: one line for each pixel column or each note costs much to draw in
/// each frame while the transport plays.
///
/// The mesh is in clip coordinates (the body starts at 0, 0) and covers the
/// visible part of the body and a quarter of the view width on each side. A
/// scroll only moves it, so the shape is made again only for a zoom, an edit
/// or a scroll past the covered part.
pub(super) struct ClipMesh<K> {
    key: K,
    /// The part of the body that the mesh covers, in clip coordinates.
    covered: egui::Rangef,
    mesh: Arc<egui::Mesh>,
    /// The mesh at the place of the last frame on the screen.
    shown: (Vec2, Arc<egui::Mesh>),
}

impl<K: PartialEq> ClipMesh<K> {
    /// Give the mesh for the clip `body` on the screen if the cache has the
    /// shape `key` for the `visible` part, or `None`.
    fn place(&mut self, key: &K, body: Rect, visible: Rect) -> Option<Arc<egui::Mesh>> {
        let need = egui::Rangef::new(visible.left() - body.left(), visible.right() - body.left());
        if self.key != *key || need.min < self.covered.min || need.max > self.covered.max {
            return None;
        }
        // Whole points keep the columns of the waveform on the pixels.
        let offset = body.min.to_vec2().round();
        if self.shown.0 != offset {
            let mut moved = (*self.mesh).clone();
            moved.translate(offset);
            self.shown = (offset, Arc::new(moved));
        }
        Some(Arc::clone(&self.shown.1))
    }

    /// Make a cache entry for the shape `key` made by `make` for the clip
    /// `body` on the screen. `make` gets the body and the part to cover in
    /// clip coordinates. Give the mesh at its place.
    fn make(
        key: K,
        body: Rect,
        visible: Rect,
        view_width: f32,
        make: impl FnOnce(Rect, Rect) -> egui::Mesh,
    ) -> (Self, Arc<egui::Mesh>) {
        let local = Rect::from_min_size(Pos2::ZERO, body.size());
        // A margin of a quarter of the view: each vertex costs in each frame,
        // so a wide margin costs more than the shapes that it saves.
        let margin = view_width * 0.25;
        let covered = egui::Rangef::new(
            (visible.left() - body.left() - margin).max(0.0),
            (visible.right() - body.left() + margin).min(body.width()),
        );
        let part = Rect::from_x_y_ranges(covered, local.y_range());
        let mesh = Arc::new(make(local, part));
        let offset = body.min.to_vec2().round();
        let mut moved = (*mesh).clone();
        moved.translate(offset);
        let shown = Arc::new(moved);
        let entry = Self {
            key,
            covered,
            mesh,
            shown: (offset, Arc::clone(&shown)),
        };
        (entry, shown)
    }
}

/// Make the waveform of the visible part of a clip: one rectangle of one
/// point for each pixel column, as high as the highest sample of the frames
/// under the column.
fn wave_mesh(
    peaks: &Peaks,
    key: &WaveKey,
    body: Rect,
    visible: Rect,
    color: Color32,
) -> egui::Mesh {
    let WaveKey {
        params,
        frames_per_tick: fpt,
        points_per_tick,
        ..
    } = *key;
    let content = params.content_frames().max(1);
    let center = body.center().y;
    let half = body.height() / 2.0;
    let span = (fpt / points_per_tick).ceil() as u64;
    let mut mesh = egui::Mesh::default();
    let mut x = visible.left().floor();
    while x < visible.right() {
        let tick = f64::from(x - body.left()) / points_per_tick;
        let offset = (tick * fpt).max(0.0) as u64;
        let position = if params.looped {
            (offset + params.loop_offset) % content
        } else {
            offset
        };
        if position < content {
            let first = if params.reverse {
                (params.source_end - 1 - position).saturating_sub(span)
            } else {
                params.source_start + position
            };
            let level = peaks.max(first, span) * params.gain;
            let height = (level.min(1.0) * half).max(0.5);
            // The same pixels as a line of one point at `x`: egui puts such
            // a line on the pixel center right of `x`.
            mesh.add_colored_rect(
                Rect::from_x_y_ranges(x..=x + 1.0, center - height..=center + height),
                color,
            );
        }
        x += 1.0;
    }
    mesh
}

/// Draw the content of a clip: the waveform overview of audio in memory, or the MIDI notes.
pub(super) fn draw_content(
    painter: &egui::Painter,
    state: &mut ArrangementUi,
    clip: &TimelineClip,
    rect: Rect,
    tempo: f64,
    revision: u64,
    missing: &[std::path::PathBuf],
) {
    let body = Rect::from_min_max(
        Pos2::new(rect.left(), rect.top() + 16.0),
        rect.max - Vec2::new(0.0, 2.0),
    );
    let visible = body.intersect(state.timeline);
    if !visible.is_positive() {
        return;
    }
    let ink = Color32::from_black_alpha(150);
    match &clip.content {
        TimelineContent::Audio(audio) => {
            // The audio that plays: the render if it is ready. It plays at the
            // project tempo, so its frames per tick do not depend on warp.
            let played = audio.playback();
            // The audio of an opened project comes from the import threads:
            // a grey body until then, or the missing file.
            if played.source.is_placeholder() {
                let missing = clip
                    .file
                    .as_deref()
                    .is_some_and(|file| missing.iter().any(|m| m == file));
                painter.rect_filled(visible, 0.0, Color32::from_black_alpha(40));
                painter.text(
                    visible.left_center() + Vec2::new(4.0, 0.0),
                    Align2::LEFT_CENTER,
                    if missing {
                        "file is missing"
                    } else {
                        "loading…"
                    },
                    label_font(&painter.ctx().global_style()),
                    ink,
                );
                return;
            }
            // A clip that streams from disk draws the overview of its cache
            // file like a clip in memory (D94).
            let params = played.params;
            let fpt = sounder_model::frames_per_tick(played.sample_rate, tempo);
            let key = WaveKey {
                buffer: source_key(&played.source),
                params,
                frames_per_tick: fpt,
                points_per_tick: state.points_per_tick(),
                size: body.size(),
            };
            let cached =
                (state.waves.get_mut(&clip.id)).and_then(|wave| wave.place(&key, body, visible));
            let mesh = match cached {
                Some(mesh) => Some(mesh),
                None => state
                    .peaks_or_start(&played.source, painter.ctx())
                    .map(|peaks| {
                        let width = state.timeline.width();
                        let (entry, mesh) =
                            ClipMesh::make(key, body, visible, width, |body, part| {
                                wave_mesh(&peaks, &key, body, part, ink)
                            });
                        state.waves.insert(clip.id, entry);
                        mesh
                    }),
            };
            match mesh {
                Some(mesh) => {
                    painter.add(egui::Shape::Mesh(mesh));
                }
                // The overview of new audio comes from a worker thread.
                None => {
                    painter.rect_filled(visible, 0.0, Color32::from_black_alpha(40));
                }
            }
            let content = params.content_frames().max(1);
            let points_per_tick = state.points_per_tick();
            if params.looped && content > 0 {
                // Mark the start of each repeat of the content.
                let pass = content as f64 / fpt;
                let first = ((params.loop_offset as f64 / fpt) - pass).abs();
                let mut tick = if params.loop_offset == 0 { pass } else { first };
                while tick < clip.length(tempo) {
                    let x = rect.left() + (tick * points_per_tick) as f32;
                    if x > visible.left() && x < visible.right() {
                        painter.vline(
                            x,
                            body.y_range(),
                            Stroke::new(1.0, Color32::from_white_alpha(60)),
                        );
                    }
                    tick += pass;
                }
            }
        }
        TimelineContent::Midi(midi) => {
            // The notes are one mesh that changes only with the notes, the
            // tempo or the place: a dense pattern is thousands of rectangles.
            let key = NotesKey {
                revision,
                tempo,
                points_per_tick: state.points_per_tick(),
                size: body.size(),
            };
            let cached =
                (state.notes.get_mut(&clip.id)).and_then(|notes| notes.place(&key, body, visible));
            let mesh = cached.unwrap_or_else(|| {
                let length = clip.length(tempo);
                let width = state.timeline.width();
                let (entry, mesh) = ClipMesh::make(key, body, visible, width, |body, part| {
                    notes_mesh(midi, length, &key, body, part, ink)
                });
                state.notes.insert(clip.id, entry);
                mesh
            });
            painter.add(egui::Shape::Mesh(mesh));
        }
    }
}

/// Make the mesh of the notes of a MIDI clip in the part `visible` of its
/// `body`. `length` is the clip length in ticks. The clip starts at the left
/// edge of the body.
fn notes_mesh(
    midi: &sounder_model::MidiArrangementClip,
    length: f64,
    key: &NotesKey,
    body: Rect,
    visible: Rect,
    ink: Color32,
) -> egui::Mesh {
    let mut mesh = egui::Mesh::default();
    let left = body.left();
    let notes = midi.clip.notes();
    let Some(low) = notes.iter().map(|n| n.pitch).min() else {
        return mesh;
    };
    let high = notes.iter().map(|n| n.pitch).max().unwrap_or(low);
    let range = f32::from(high - low + 1);
    let note_height = (body.height() / range).clamp(1.5, 6.0);
    let content = midi.clip.length();
    let points_per_tick = key.points_per_tick;
    // Each pass of the content, from the offset of the clip.
    let mut pass_start = -midi.offset;
    while pass_start < length {
        for note in notes {
            let start = pass_start + note.start;
            let end = (start + note.length).min(length);
            if end <= 0.0 || start >= length {
                continue;
            }
            let y = body.bottom() - (f32::from(note.pitch - low) + 1.0) / range * body.height();
            let note_rect = Rect::from_min_max(
                Pos2::new(left + (start.max(0.0) * points_per_tick) as f32, y),
                Pos2::new(left + (end * points_per_tick) as f32, y + note_height),
            );
            let shown = note_rect.intersect(visible);
            if shown.is_positive() {
                mesh.add_colored_rect(shown, ink);
            }
        }
        if !midi.clip.looped || content <= 0.0 {
            break;
        }
        pass_start += content;
    }
    mesh
}

impl ArrangementUi {
    /// Give the waveform overview of an audio buffer. The first call makes it.
    #[cfg(test)]
    fn peaks_of(&mut self, buffer: &Arc<AudioBuffer>) -> Arc<Peaks> {
        let key = Arc::as_ptr(buffer) as usize;
        Arc::clone(
            self.peaks
                .entry(key)
                .or_insert_with(|| Arc::new(Peaks::new(buffer))),
        )
    }

    /// Give the overview of `source` if it is ready. Else start it on a
    /// worker thread that asks `ctx` for a frame when it ends, and give `None`:
    /// the view draws a grey body until then. A stream reads its cache file
    /// once (D94), or the overview file next to it.
    fn peaks_or_start(&mut self, source: &ClipSource, ctx: &egui::Context) -> Option<Arc<Peaks>> {
        while let Ok((key, peaks, _source)) = self.peaks_done.1.try_recv() {
            self.peaks_pending.remove(&key);
            self.peaks.insert(key, peaks);
        }
        let key = source_key(source);
        if let Some(peaks) = self.peaks.get(&key) {
            return Some(Arc::clone(peaks));
        }
        if self.peaks_pending.insert(key) {
            let source = source.clone();
            let done = self.peaks_done.0.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                // A stream without a readable file draws a flat line.
                let peaks = Peaks::of_source(&source).unwrap_or_else(|error| {
                    tracing::debug!(%error, "No waveform overview");
                    Peaks::new(&AudioBuffer::new(48_000, Vec::new()))
                });
                let _ = done.send((key, Arc::new(peaks), source));
                ctx.request_repaint();
            });
        }
        None
    }

    /// Remove the overviews of audio that no clip plays now, and the
    /// waveform shapes of removed clips.
    pub(super) fn forget_unused_peaks(&mut self, tracks: &[TrackModel]) {
        // The render of a warped clip is the audio that plays and that the
        // view draws: keep its overview, not only the one of the source.
        let mut used = std::collections::HashSet::new();
        let mut clips = std::collections::HashSet::new();
        for clip in tracks.iter().flat_map(|t| &t.clips) {
            clips.insert(clip.id);
            if let TimelineContent::Audio(audio) = &clip.content {
                used.insert(source_key(&audio.playback().source));
            }
        }
        self.peaks.retain(|key, _| used.contains(key));
        self.waves.retain(|id, _| clips.contains(id));
        self.notes.retain(|id, _| clips.contains(id));
    }
}

#[cfg(test)]
mod tests;
