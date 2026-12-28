//! The answer of `project_info`.

use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};
use sounder_core::buffer::AudioBuffer;
use sounder_engine::ChannelTarget;
use sounder_model::{AudioTimelineClip, ClipSource, SlotClip, TimelineContent};

use super::scenes::scene_json;
use super::sections::sections_json;
use crate::browser;
use crate::controller::Controller;
use crate::mcp::args::{beats, db};

/// Give the project as JSON.
/// Give the project as JSON, as the tool `project_info` gives it.
pub(in crate::mcp) fn project_info_json(c: &Controller) -> Value {
    project_info(c)
}

pub(in crate::mcp) fn project_info(c: &Controller) -> Value {
    let project = c.project();
    let settings = c.settings();
    let tempo = settings.tempo;
    let devices = |list: &[sounder_model::DeviceModel]| -> Vec<Value> {
        list.iter()
            .map(|d| {
                let mut device = json!({ "device": d.id.0, "name": d.name(), "bypass": d.bypass });
                if d.kind.is_modulator() {
                    let targets: Vec<Value> = d
                        .modulation
                        .iter()
                        .map(|m| {
                            json!({
                                "target": m.target.to_string(),
                                "name": c.modulation_target_name(d.id, m.target),
                                "amount": (f64::from(m.amount) * 1000.0).round() / 1000.0,
                                "bipolar": c.modulation_view(d, m).bipolar,
                            })
                        })
                        .collect();
                    device["modulation"] = json!(targets);
                }
                device
            })
            .collect()
    };
    let tracks: Vec<Value> = project
        .tracks()
        .iter()
        .map(|t| {
            let slots: Vec<Value> = t
                .slots
                .iter()
                .enumerate()
                .filter_map(|(scene, slot)| {
                    let slot = slot.as_ref()?;
                    let (kind, length, notes) = match &slot.clip {
                        SlotClip::Midi(clip) => {
                            ("midi", Some(beats(clip.length())), Some(clip.notes().len()))
                        }
                        SlotClip::Audio(audio) => {
                            ("audio", Some(beats(audio.content_ticks(tempo))), None)
                        }
                    };
                    let audio = slot.clip.audio();
                    Some(json!({
                        "scene": scene + 1,
                        "name": slot.name,
                        "kind": kind,
                        "length_beats": length,
                        "notes": notes,
                    "warp_bpm": audio.and_then(|a| a.warp),
                        "warp_mode": audio.filter(|a| a.warp.is_some()).map(|a| a.warp_mode.name()),
                        "warp": audio.map(AudioTimelineClip::warp_text),
                        "state": format!("{:?}", c.slot_state(t.id, scene)).to_lowercase(),
                    }))
                })
                .collect();
            let clips: Vec<Value> = t
                .clips
                .iter()
                .map(|clip| {
                    let (kind, notes, audio) = match &clip.content {
                        TimelineContent::Midi(midi) => {
                            ("midi", Some(midi.clip.notes().len()), None)
                        }
                        TimelineContent::Audio(audio) => ("audio", None, Some(audio)),
                    };
                    json!({
                        "clip": clip.id.0,
                        "name": clip.name,
                        "kind": kind,
                        "start_beat": beats(clip.start()),
                        "length_beats": beats(clip.length(tempo)),
                        "notes": notes,
                        "warp_bpm": audio.and_then(|a| a.warp),
                        "warp_mode": audio.filter(|a| a.warp.is_some()).map(|a| a.warp_mode.name()),
                        "warp": audio.map(AudioTimelineClip::warp_text),
                    })
                })
                .collect();
            let instrument = t.instrument.as_ref().map(|i| match &i.plugin {
                Some(plugin) => plugin.name.clone(),
                None => browser::instrument_name(i.kind).to_owned(),
            });
            let mut track = json!({
                "track": t.id.0,
                "name": t.name,
                "kind": if t.routing.group {
                    "group"
                } else if t.is_midi() {
                    "midi"
                } else {
                    "audio"
                },
                "instrument": instrument,
                "armed": t.armed,
                "keys": c.keys_track() == Some(t.id),
                "frozen": c.is_frozen(t.id),
                "mute": t.channel.mute,
                "solo": t.channel.solo,
                "volume_db": db(t.channel.volume),
                "pan": t.channel.pan,
                "devices": devices(&t.devices),
                "slots": slots,
                "clips": clips,
            });
            if let Some(source) = t.midi_input.track {
                track["midi_from_track"] = json!(source.0);
            }
            if let Some(mutes) = c.pad_mutes(t.id).filter(sounder_dsp::drums::PadMutes::any) {
                let pads = |on: &[bool]| -> Vec<usize> {
                    (1..)
                        .zip(on)
                        .filter(|(_, on)| **on)
                        .map(|(n, _)| n)
                        .collect()
                };
                track["muted_pads"] = json!(pads(&mutes.muted));
                track["soloed_pads"] = json!(pads(&mutes.soloed));
            }
            track
        })
        .collect();
    let returns: Vec<Value> = project
        .returns()
        .iter()
        .map(|r| json!({ "return": r.id.to_string(), "name": r.name, "devices": devices(&r.devices) }))
        .collect();
    let scenes: Vec<Value> = project
        .scenes()
        .iter()
        .enumerate()
        .map(|(i, _)| scene_json(c, i))
        .collect();
    let (undo, redo) = c.history_labels();
    json!({
        "file": c.project_path(),
        "name": c.project_name(),
        "tempo": tempo,
        "time_signature": settings.time_signature.to_string(),
        "playing": settings.playing,
        "source": match c.source() {
            sounder_engine::Source::Arrangement => "arrangement",
            sounder_engine::Source::Grid => "session",
        },
        "rendering": c.is_rendering(),
        "loading": c.pending_imports() > 0,
        "loop": {
            "enabled": settings.loop_enabled,
            "start_beat": beats(settings.loop_range.start()),
            "end_beat": beats(settings.loop_range.end()),
        },
        "metronome": settings.metronome,
        "scale": project.song().scale.map(|s| s.name()),
        "arrangement_end_beat": beats(project.arrangement_end(tempo)),
        "tracks": tracks,
        "returns": returns,
        "master_devices": devices(project.devices(ChannelTarget::Master).unwrap_or_default()),
        "audio_buffers": audio_buffers(project),
        "sections": sections_json(c),
        "scenes": scenes,
        "surfaces": c
            .surfaces()
            .iter()
            .map(|s| json!({
                "protocol": s.protocol.name(),
                "port": s.port,
                "first_track": s.first_track + 1,
                "first_scene": s.first_scene + 1,
            }))
            .collect::<Vec<_>>(),
        "undo": undo.iter().rev().take(10).collect::<Vec<_>>(),
        "redo": redo.iter().take(10).collect::<Vec<_>>(),
    })
}

/// A buffer in memory, its file and the number of its users.
type BufferUse<'a> = (&'a Arc<AudioBuffer>, Option<&'a Path>, usize);

/// Count one user of `buffer`.
fn add_buffer<'a>(
    buffers: &mut Vec<BufferUse<'a>>,
    buffer: &'a Arc<AudioBuffer>,
    file: Option<&'a Path>,
) {
    match buffers.iter_mut().find(|(b, ..)| Arc::ptr_eq(b, buffer)) {
        Some((.., uses)) => *uses += 1,
        None => buffers.push((buffer, file, 1)),
    }
}

/// Give the decoded audio in memory: each buffer one time, with its file and
/// the number of clips, slots and samples that play it.
fn audio_buffers(project: &sounder_model::Project) -> Value {
    let mut buffers = Vec::new();
    for track in project.tracks() {
        let lanes = track.takes.iter().flat_map(|lane| &lane.clips);
        for clip in track.clips.iter().chain(lanes) {
            if let TimelineContent::Audio(audio) = &clip.content
                && let ClipSource::Memory(buffer) = &audio.clip.source
            {
                add_buffer(&mut buffers, buffer, clip.file.as_deref());
            }
        }
        for slot in track.slots.iter().flatten() {
            if let Some(audio) = slot.clip.audio()
                && let ClipSource::Memory(buffer) = &audio.clip.source
            {
                add_buffer(&mut buffers, buffer, slot.file.as_deref());
            }
        }
        let samples = track
            .instrument
            .iter()
            .flat_map(|i| i.samples.iter().flatten());
        for sample in samples {
            add_buffer(&mut buffers, &sample.buffer, sample.file.as_deref());
        }
    }
    let megabytes =
        |b: &AudioBuffer| (b.frames() * b.channel_count() * size_of::<f32>()) as f64 / 1e6;
    let round = |mb: f64| (mb * 10.0).round() / 10.0;
    // The placeholders of a load have no frames.
    buffers.retain(|(b, ..)| b.frames() > 0);
    json!({
        "count": buffers.len(),
        "mb": round(buffers.iter().map(|(b, ..)| megabytes(b)).sum()),
        "buffers": buffers
            .iter()
            .map(|(b, file, uses)| json!({
                "file": file.map(|f| f.display().to_string()),
                "uses": uses,
                "mb": round(megabytes(b)),
            }))
            .collect::<Vec<_>>(),
    })
}
