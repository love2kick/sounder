//! The notes of MIDI clips.

use super::args::parse_position;
use crate::controller::{self, Controller};
use crate::views;

/// Split words into plain arguments and `key=value` options.
pub(super) fn split_options<'a>(words: &[&'a str]) -> (Vec<&'a str>, Vec<(&'a str, &'a str)>) {
    let mut args = Vec::new();
    let mut options = Vec::new();
    for word in words {
        match word.split_once('=') {
            Some(option) => options.push(option),
            None => args.push(*word),
        }
    }
    (args, options)
}

/// Read note numbers from 1, separated by commas (`1,3,4`). Give indices from 0.
pub(super) fn parse_note_numbers(value: &str) -> Result<Vec<usize>, String> {
    value.split(',').map(parse_position).collect()
}

/// Show the notes of a MIDI clip.
pub(crate) fn show_notes(controller: &Controller, clip: controller::ClipRef) -> Result<(), String> {
    let (_, midi) = controller
        .midi_clip(clip)
        .ok_or("The clip is not a MIDI clip.")?;
    views::print_notes(&midi, controller.settings().time_signature);
    Ok(())
}

/// Fill a MIDI clip from `from` to `to` (default: the whole clip) with generated notes.
pub(crate) fn generate(
    controller: &mut Controller,
    clip: controller::ClipRef,
    generator: &controller::Generator,
    from: Option<crate::console::BarPosition>,
    to: Option<crate::console::BarPosition>,
    add: bool,
) -> Result<(), String> {
    let signature = controller.settings().time_signature;
    let (_, midi) = controller
        .midi_clip(clip)
        .ok_or("The clip is not a MIDI clip.")?;
    let start = from.map_or(0.0, |p| p.ticks(signature));
    let end = to.map_or(midi.length(), |p| p.ticks(signature));
    let notes = controller.generate_notes(clip, generator, start, end, !add)?;
    say!("{} new notes.", notes.len());
    Ok(())
}

/// Change notes of a MIDI clip with a tool: all notes, or the notes with
/// the indices `numbers` (from 0).
pub(crate) fn transform(
    controller: &mut Controller,
    clip: controller::ClipRef,
    tool: controller::NoteTool,
    numbers: Option<Vec<usize>>,
) -> Result<(), String> {
    let (_, midi) = controller
        .midi_clip(clip)
        .ok_or("The clip is not a MIDI clip.")?;
    let group = numbers
        .map(|numbers| {
            numbers
                .into_iter()
                .map(|i| {
                    midi.notes()
                        .get(i)
                        .copied()
                        .ok_or_else(|| format!("No note {}.", i + 1))
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?;
    // Each call gives other random amounts.
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |time| time.as_nanos() as u64);
    let changed = controller.apply_note_tool(clip, group.as_deref(), tool, seed)?;
    say!("{}: {} notes.", tool.label(), changed.len());
    Ok(())
}

/// Change the note list of a MIDI clip with `edit` and store it as one undo step.
pub(crate) fn edit_notes(
    controller: &mut Controller,
    clip: controller::ClipRef,
    label: &str,
    edit: impl FnOnce(&mut Vec<sounder_model::Note>) -> Result<(), String>,
) -> Result<(), String> {
    let (_, midi) = controller
        .midi_clip(clip)
        .ok_or("The clip is not a MIDI clip.")?;
    let mut notes = midi.notes().to_vec();
    edit(&mut notes)?;
    controller.set_notes(clip, notes, label)
}
