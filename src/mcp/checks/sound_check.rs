//! The tool `sound_check`: one MIDI track alone against its notes.

use std::sync::Arc;

use serde_json::json;
use sounder_engine::TrackId;

use super::mono;
use super::notes::compare_notes;
use crate::controller::{Controller, Stem};
use crate::mcp::ears::{Export, Pictures, Task, folder, next_call, rate_of, request};
use crate::mcp::tools::checks::SoundCheckArgs;
use crate::mcp::{analysis, music};
use crate::project_io::ExportContent;

/// Give the time in a render of `rate` Hz of a tick from the render start.
fn seconds_of(c: &Controller, rate: f64, start: f64) -> impl Fn(f64) -> f64 + Send + use<> {
    let timeline = c.tempo_timeline(rate);
    let origin = timeline.ticks_to_samples(start);
    move |tick: f64| (timeline.ticks_to_samples(start + tick) - origin) / rate
}

/// Prepare `sound_check`: render one track and compare its sound with its notes.
///
/// # Errors
///
/// Gives a message for an incorrect input or a render that is too long.
pub fn sound_check(c: &mut Controller, args: SoundCheckArgs) -> Result<Task, String> {
    let (range, range_name) = crate::mcp::ears::range_of(args.range.as_deref())?;
    crate::mcp::ears::request::check_render_length(c, range, ExportContent::Mix, 0.0)?;
    let track = c
        .project()
        .track(TrackId(args.track))
        .ok_or_else(|| format!("Track {} does not exist.", args.track))?;
    let name = track.name.clone();
    let r = music::range_of(c, args.range.as_deref())?;
    // The note about the notes of this part, for example of a Mono sequencer (D116).
    let mut notices: Vec<String> = r
        .notices
        .iter()
        .filter(|(id, _)| id.0 == args.track)
        .map(|(_, n)| n.clone())
        .collect();
    // A Granular module on a sample with long silence plays silent grains:
    // the answer for a silent render tells the cause (D123).
    let grain_warnings = c.grain_warnings(TrackId(args.track));
    let mut part = r
        .parts
        .into_iter()
        .find(|p| p.name == name)
        .ok_or_else(|| format!("Track {} has no MIDI notes in the range.", args.track))?;
    // The notes of a sequencer slide glide into the next note: their pitch
    // moves (D129). The notes at both ends of a slide are not judged.
    if let Some((_, slides)) = r.slides.iter().find(|(id, _)| id.0 == args.track) {
        let count = part.notes.len();
        let at_slide = |tick: f64| slides.iter().any(|s| (s - tick).abs() < 1e-6);
        part.notes
            .retain(|n| !at_slide(n.start) && !at_slide(n.start + n.length));
        if part.notes.len() < count {
            notices.push(format!(
                "{} notes slide into or from the next step: their pitch is not judged.",
                count - part.notes.len()
            ));
        }
    }
    c.store_plugin_states();
    let project = c
        .stem_project(Stem::Track(TrackId(args.track)))
        .ok_or_else(|| format!("Track {} does not exist.", args.track))?;
    let renders = folder(c, crate::mcp::ears::files::RENDER_FOLDER)?;
    crate::mcp::ears::files::remove_old_files(&renders, "check-", ".wav", 2);
    let export: Export = Box::new(c.export_task_of(
        project,
        *c.settings(),
        request(
            renders.join(format!("check-{}.wav", next_call())),
            range,
            0.5,
            ExportContent::Mix,
        ),
        Arc::default(),
    ));
    let options = c.import_options(rate_of(c));
    let rate = f64::from(rate_of(c));
    let seconds = seconds_of(c, rate, r.start);
    let timeline = c.tempo_timeline(rate);
    let start = r.start;
    let place = move |tick: f64| {
        let p = timeline.position(start + tick);
        format!("{}.{}", p.bar, p.beat)
    };
    Ok(Box::new(move || {
        let summary = export()?;
        let file = summary.files.first().ok_or("The render gave no file.")?;
        let buffer = analysis::read_file(file, &options)?;
        let signal = mono(&buffer);
        let mut value = compare_notes(
            &part.notes,
            part.drums,
            &signal,
            f64::from(buffer.sample_rate()),
            &seconds,
            &place,
        );
        value["track"] = json!(name);
        value["range"] = json!(range_name);
        let mut notices = notices;
        if signal.iter().all(|x| x.abs() < 0.001) {
            notices.extend(grain_warnings);
        }
        music::add_notices(&mut value, &notices);
        Ok((value, Pictures::new()))
    }))
}
