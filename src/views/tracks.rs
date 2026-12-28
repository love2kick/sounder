//! Text views of the tracks and their timeline clips.

use sounder_core::time::{MusicalPosition, TimeSignature};
use sounder_engine::{ClipSource, EngineSettings};
use sounder_model::{Project, TimelineContent};

/// Show the tracks: kind, arm state and number of timeline clips.
pub fn print_tracks(project: &Project, _signature: TimeSignature, pending: usize) {
    for track in project.tracks() {
        let kind = match (&track.instrument, track.is_midi()) {
            (Some(instrument), _) => format!("MIDI, {}", instrument.kind.label()),
            (None, true) => "MIDI, no instrument".to_owned(),
            (None, false) => "audio".to_owned(),
        };
        let clips = match track.clips.len() {
            0 => "no timeline clips".to_owned(),
            1 => "1 timeline clip".to_owned(),
            count => format!("{count} timeline clips"),
        };
        say!(
            "{:>3}  {}  {kind}{}{}, {clips}",
            track.id,
            track.name,
            if track.armed { ", armed" } else { "" },
            if track.is_midi() {
                midi_route_text(track)
            } else {
                String::new()
            },
        );
    }
    if project.tracks().is_empty() {
        say!("No tracks. Type `load <PATH>` to load an audio file.");
    }
    if pending > 0 {
        say!("Files in progress: {pending}.");
    }
}

/// Give the monitor setting and the MIDI routes of a MIDI track, for the track list.
fn midi_route_text(track: &sounder_model::TrackModel) -> String {
    let channel = |c: Option<u8>| c.map_or_else(|| "all".to_owned(), |c| (c + 1).to_string());
    let input = format!(
        ", monitor {}, in {} ch {}",
        track.monitor.label(),
        track.midi_input.port.as_deref().unwrap_or("all"),
        channel(track.midi_input.channel)
    );
    let output = match &track.midi_output {
        Some(route) => format!(
            ", out {} ch {}",
            route.port.as_deref().unwrap_or("all"),
            route.channel + 1
        ),
        None => String::new(),
    };
    input + &output
}

/// Show the timeline clips of all tracks: ID, track, position, length and content.
pub fn print_clips(project: &Project, settings: &EngineSettings) {
    let signature = settings.time_signature;
    let tempo = settings.tempo;
    let ticks_per_bar = f64::from(signature.ticks_per_bar());
    let mut empty = true;
    for track in project.tracks() {
        for clip in &track.clips {
            empty = false;
            let start = MusicalPosition::from_ticks(clip.start(), signature);
            let end = MusicalPosition::from_ticks(clip.end(tempo), signature);
            let bars = clip.length(tempo) / ticks_per_bar;
            let detail = match &clip.content {
                TimelineContent::Audio(audio) => {
                    let storage = match &audio.clip.source {
                        ClipSource::Memory(_) => "in memory".to_owned(),
                        ClipSource::Stream(cache) => {
                            format!("stream, {} missed samples", cache.misses())
                        }
                    };
                    let mut warp = match audio.warp {
                        None => String::new(),
                        Some(bpm) => format!(", warp {bpm} BPM {}", audio.warp_mode.name()),
                    };
                    if audio.transpose != 0.0 {
                        warp += &format!(", {:+} st", audio.transpose);
                    }
                    if audio.clip.params.reverse {
                        warp += ", reverse";
                    }
                    let timeline = project.song().timeline(48_000.0, tempo, signature);
                    if audio.needs_render()
                        && !audio.is_rendered(&audio.clip_tempo(&timeline, clip.start()))
                    {
                        warp += " (render in progress)";
                    }
                    format!("audio, {storage}{warp}")
                }
                TimelineContent::Midi(midi) => format!("MIDI, {} notes", midi.clip.notes().len()),
            };
            let looped = if clip.is_looped() { ", looped" } else { "" };
            say!(
                "{:>4}  track {}  {start} to {end} ({bars:.2} bars{looped})  {}  {detail}",
                clip.id,
                track.id,
                clip.name
            );
        }
    }
    if empty {
        say!("No timeline clips.");
    }
}
