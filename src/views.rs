//! Text views for the console: position, tracks, mixer and meters.

use sounder_core::level::gain_to_db;
use sounder_core::time::{MusicalPosition, TimeSignature};
use sounder_engine::{ChannelTarget, ClipSource, EngineSettings};
use sounder_model::{ChannelModel, Project};

use crate::controller::Meters;

/// Show the transport position, the tempo, the loop and the metronome.
pub fn print_position(settings: &EngineSettings) {
    let signature = settings.time_signature;
    let position = MusicalPosition::from_ticks(settings.position, signature);
    let state = if settings.playing {
        "playing"
    } else {
        "stopped"
    };
    let range = settings.loop_range;
    let loop_start = MusicalPosition::from_ticks(range.start(), signature);
    let loop_end = MusicalPosition::from_ticks(range.end(), signature);
    let loop_state = if settings.loop_enabled { "on" } else { "off" };
    let metronome = if settings.metronome { "on" } else { "off" };
    println!("Position:  {position} ({state})");
    println!("Tempo:     {} BPM, {signature}", settings.tempo);
    println!("Loop:      {loop_start} to {loop_end} ({loop_state})");
    println!("Metronome: {metronome}");
}

/// Show the tracks with their clips.
pub fn print_tracks(project: &Project, signature: TimeSignature, pending: usize) {
    let ticks_per_bar = f64::from(signature.ticks_per_bar());
    for track in project.tracks() {
        let Some(clip) = &track.clip else {
            println!("{:>3}  {}  (no clip)", track.id, track.name);
            continue;
        };
        let params = &clip.params;
        let start = MusicalPosition::from_ticks(params.start, signature);
        let length = if params.looped {
            format!("loop of {:.1} bars", params.loop_length / ticks_per_bar)
        } else {
            let seconds = params.content_frames() as f64 / f64::from(clip.sample_rate);
            format!("{seconds:.1} s")
        };
        let storage = match &clip.source {
            ClipSource::Memory(_) => "in memory".to_owned(),
            ClipSource::Stream(cache) => format!("stream, {} missed samples", cache.misses()),
        };
        println!(
            "{:>3}  {}  start {start}, {length}, {storage}",
            track.id, track.name
        );
    }
    if project.tracks().is_empty() {
        println!("No tracks. Type `load <PATH>` to load an audio file.");
    }
    if pending > 0 {
        println!("Files in progress: {pending}.");
    }
}

/// Give the volume, pan, mute and solo of a channel as text.
fn channel_text(channel: &ChannelModel) -> String {
    let mut text = format!(
        "vol {:>6.1} dB, pan {:>+5.2}",
        gain_to_db(channel.volume),
        channel.pan
    );
    if channel.mute {
        text.push_str(", MUTE");
    }
    if channel.solo {
        text.push_str(", SOLO");
    }
    text
}

/// Show all mixer channels: tracks with sends, return tracks and the master track.
pub fn print_mixer(project: &Project) {
    for track in project.tracks() {
        let sends: Vec<String> = track
            .sends
            .iter()
            .map(|send| {
                let mode = if send.pre_fader { "pre" } else { "post" };
                format!("{} {:.1} dB {mode}", send.target, gain_to_db(send.level))
            })
            .collect();
        let latency = if track.test_latency > 0 {
            format!(", test device {} frames", track.test_latency)
        } else {
            String::new()
        };
        let sends = if sends.is_empty() {
            String::new()
        } else {
            format!(", sends: {}", sends.join("; "))
        };
        println!(
            "{:>6}  {:<20} {}{sends}{latency}",
            track.id,
            track.name,
            channel_text(&track.channel)
        );
    }
    for ret in project.returns() {
        println!(
            "{:>6}  {:<20} {}",
            ret.id,
            ret.name,
            channel_text(&ret.channel)
        );
    }
    println!(
        "{:>6}  {:<20} {}",
        "master",
        "Master",
        channel_text(project.master())
    );
}

/// Show the last levels and the peak hold of all channels.
pub fn print_meters(project: &Project, meters: &Meters) {
    let targets = project
        .tracks()
        .iter()
        .map(|t| ChannelTarget::Track(t.id))
        .chain(
            project
                .returns()
                .iter()
                .map(|r| ChannelTarget::Return(r.id)),
        )
        .chain([ChannelTarget::Master]);
    println!(
        "{:>6}  {:>14}  {:>14}  {:>14}",
        "", "peak L/R dB", "RMS L/R dB", "hold L/R dB"
    );
    for target in targets {
        let levels = meters.levels.get(&target).copied().unwrap_or_default();
        let hold = meters.hold.get(&target).copied().unwrap_or_default();
        let pair = |values: [f32; 2]| {
            format!(
                "{:>6.1} {:>6.1}",
                gain_to_db(values[0]),
                gain_to_db(values[1])
            )
        };
        println!(
            "{:>6}  {:>14}  {:>14}  {:>14}",
            target.to_string(),
            pair(levels.peak),
            pair(levels.rms),
            pair(hold)
        );
    }
}
