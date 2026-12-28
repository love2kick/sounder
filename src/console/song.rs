//! Song edits: locators, the tempo map, grooves, curves and clip selections.

use sounder_core::time::{TICKS_PER_QUARTER, TimeSignature};
use sounder_model::{AutomationOwner, AutomationTarget, ClipId, GrooveAmounts};

use super::args::{
    BarPosition, parse_automation_target, parse_bar_position, parse_clip, parse_grid, parse_number,
    parse_owner, parse_percent, parse_tempo,
};
use crate::console;
use crate::controller::Controller;

/// A song edit of the console.
#[derive(Debug, Clone, PartialEq)]
pub enum SongCommand {
    Locators,
    AddLocator(BarPosition, String),
    RemoveLocator(usize),
    RenameLocator(usize, String),
    GoTo(LocatorChoice),
    AddTempo(BarPosition, f64, bool),
    RemoveTempo(usize),
    AddSignature(BarPosition, TimeSignature),
    RemoveSignature(usize),
    TempoMap,
    CaptureMidi,
    Grooves,
    AddGroove(usize),
    RemoveGroove(usize),
    ExtractGroove(ClipId, f64, usize),
    CommitGroove(usize, ClipId, GrooveAmounts),
    LiveGroove(Option<usize>, ClipId, GrooveAmounts),
    Curve(AutomationOwner, AutomationTarget, usize, f32),
    DuplicateClips(Vec<ClipId>),
    DeleteClips(Vec<ClipId>),
    MoveClips(f64, isize, Vec<ClipId>),
}

/// The locator of `jump`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocatorChoice {
    Index(usize),
    Next,
    Previous,
}

pub(super) fn parse_song(name: &str, args: &[&str]) -> Result<SongCommand, String> {
    let wrong = || format!("Incorrect arguments for `{name}`. Type `help` to see the commands.");
    let index = |value: &str| -> Result<usize, String> {
        parse_number::<usize>(value)?
            .checked_sub(1)
            .ok_or_else(|| "Numbers start at 1.".to_owned())
    };
    let clips = |values: &[&str]| -> Result<Vec<ClipId>, String> {
        if values.is_empty() {
            return Err("Type one or more clips, for example `c3 c4`.".into());
        }
        values.iter().map(|v| parse_clip(v)).collect()
    };
    Ok(match (name, args) {
        ("loc", []) => SongCommand::Locators,
        ("loc", [position, rest @ ..]) => {
            SongCommand::AddLocator(parse_bar_position(position)?, rest.join(" "))
        }
        ("locdel", [n]) => SongCommand::RemoveLocator(index(n)?),
        ("locname", [n, rest @ ..]) if !rest.is_empty() => {
            SongCommand::RenameLocator(index(n)?, rest.join(" "))
        }
        ("jump", ["next"]) => SongCommand::GoTo(LocatorChoice::Next),
        ("jump", ["prev" | "previous"]) => SongCommand::GoTo(LocatorChoice::Previous),
        ("jump", [n]) => SongCommand::GoTo(LocatorChoice::Index(index(n)?)),
        ("tempopoint", [position, bpm, rest @ ..]) => SongCommand::AddTempo(
            parse_bar_position(position)?,
            parse_tempo(bpm)?,
            match rest {
                [] => false,
                ["ramp"] => true,
                _ => return Err(wrong()),
            },
        ),
        ("tempodel", [n]) => SongCommand::RemoveTempo(index(n)?),
        ("sigchange", [position, signature]) => {
            let (numerator, denominator) = signature.split_once('/').ok_or_else(wrong)?;
            let signature =
                TimeSignature::new(parse_number(numerator)?, parse_number(denominator)?)
                    .ok_or("The time signature is not valid: 1 to 32 over 1, 2, 4, 8, 16 or 32.")?;
            SongCommand::AddSignature(parse_bar_position(position)?, signature)
        }
        ("sigdel", [n]) => SongCommand::RemoveSignature(index(n)?),
        ("tempomap", []) => SongCommand::TempoMap,
        ("capturemidi", []) => SongCommand::CaptureMidi,
        ("grooves", []) => SongCommand::Grooves,
        ("groove", ["add", n]) => SongCommand::AddGroove(index(n)?),
        ("groove", ["del", n]) => SongCommand::RemoveGroove(index(n)?),
        ("groove", ["extract", clip, rest @ ..]) => {
            let (grid, steps) = match rest {
                [] => (f64::from(TICKS_PER_QUARTER) / 4.0, 16),
                [grid] => (parse_grid(grid)?, 16),
                [grid, steps] => (parse_grid(grid)?, parse_number(steps)?),
                _ => return Err(wrong()),
            };
            SongCommand::ExtractGroove(parse_clip(clip)?, grid, steps)
        }
        ("groove", ["live", n, clip, rest @ ..]) => {
            let mut amounts = GrooveAmounts::default();
            let parts = [&mut amounts.timing, &mut amounts.velocity];
            if rest.len() > parts.len() {
                return Err(wrong());
            }
            for (value, part) in rest.iter().zip(parts) {
                *part = parse_percent(value)?;
            }
            amounts.quantize = 0.0;
            let groove = if *n == "off" { None } else { Some(index(n)?) };
            SongCommand::LiveGroove(groove, parse_clip(clip)?, amounts)
        }
        ("groove", ["commit", n, clip, rest @ ..]) => {
            let mut amounts = GrooveAmounts::default();
            let parts = [
                &mut amounts.timing,
                &mut amounts.velocity,
                &mut amounts.quantize,
            ];
            if rest.len() > parts.len() {
                return Err(wrong());
            }
            for (value, part) in rest.iter().zip(parts) {
                *part = parse_percent(value)?;
            }
            SongCommand::CommitGroove(index(n)?, parse_clip(clip)?, amounts)
        }
        ("curve", [owner, target, point, curve]) => SongCommand::Curve(
            parse_owner(owner)?,
            parse_automation_target(target)?,
            index(point)?,
            parse_number(curve)?,
        ),
        ("dupclips", list) => SongCommand::DuplicateClips(clips(list)?),
        ("delclips", list) => SongCommand::DeleteClips(clips(list)?),
        ("moveclips", [beats, rows, list @ ..]) => SongCommand::MoveClips(
            parse_number::<f64>(beats)? * f64::from(TICKS_PER_QUARTER),
            parse_number(rows)?,
            clips(list)?,
        ),
        _ => return Err(wrong()),
    })
}

/// Run an audio edit, a take command or a recording setting.
/// Run a song edit of the console.
pub(crate) fn run_song(controller: &mut Controller, command: SongCommand) -> Result<(), String> {
    let timeline = controller.tempo_timeline(48_000.0);
    let ticks = |position: console::BarPosition| {
        let state = timeline.state_at(timeline.bar_tick(position.bar));
        timeline.bar_tick(position.bar)
            + f64::from(position.beat.saturating_sub(1))
                * f64::from(state.signature.ticks_per_beat())
            + f64::from(position.tick)
    };
    match command {
        SongCommand::Locators => {
            let song = controller.project().song();
            if song.locators.is_empty() {
                say!("No locators. Type `loc <POSITION> [NAME]` to add one.");
            }
            for (n, locator) in song.locators.iter().enumerate() {
                say!(
                    "  {}: {} at {}",
                    n + 1,
                    locator.name,
                    timeline.position(locator.tick)
                );
            }
            Ok(())
        }
        SongCommand::AddLocator(position, name) => {
            let index = controller.add_locator(ticks(position), &name);
            say!("Locator {} added.", index + 1);
            Ok(())
        }
        SongCommand::RemoveLocator(index) => controller.remove_locator(index),
        SongCommand::RenameLocator(index, name) => controller.rename_locator(index, &name),
        SongCommand::GoTo(choice) => match choice {
            console::LocatorChoice::Index(index) => controller.locate_locator(index),
            console::LocatorChoice::Next => controller.jump_to_locator(true).map(|_| ()),
            console::LocatorChoice::Previous => controller.jump_to_locator(false).map(|_| ()),
        },
        SongCommand::AddTempo(position, bpm, ramp) => controller
            .add_tempo_point(ticks(position), bpm, ramp)
            .map(|_| ()),
        SongCommand::RemoveTempo(index) => controller.remove_tempo_point(index),
        SongCommand::AddSignature(position, signature) => controller
            .add_signature_change(ticks(position), signature)
            .map(|_| ()),
        SongCommand::RemoveSignature(index) => controller.remove_signature_change(index),
        SongCommand::TempoMap => {
            let song = controller.project().song();
            let settings = controller.settings();
            say!(
                "Start: {:.2} BPM, {}",
                settings.tempo,
                settings.time_signature
            );
            for (n, point) in song.tempo.iter().enumerate() {
                let ramp = if point.ramp { " (ramp to next)" } else { "" };
                say!(
                    "  tempo {}: {:.2} BPM at {}{ramp}",
                    n + 1,
                    point.tempo,
                    timeline.position(point.tick)
                );
            }
            for (n, change) in song.signatures.iter().enumerate() {
                say!(
                    "  signature {}: {}/{} at {}",
                    n + 1,
                    change.numerator,
                    change.denominator,
                    timeline.position(change.tick)
                );
            }
            say!(
                "Tempo at the play position: {:.2} BPM",
                controller.tempo_at_position()
            );
            Ok(())
        }
        SongCommand::CaptureMidi => {
            let count = controller.capture_midi()?.len();
            say!("Captured {count} clip(s).");
            Ok(())
        }
        SongCommand::Grooves => {
            let song = controller.project().song();
            say!("Groove pool:");
            if song.grooves.is_empty() {
                say!("  (empty)");
            }
            for (n, groove) in song.grooves.iter().enumerate() {
                say!(
                    "  {}: {} ({} steps)",
                    n + 1,
                    groove.name,
                    groove.timing.len()
                );
            }
            say!("Factory grooves (`groove add <N>`):");
            for (n, groove) in sounder_model::Groove::factory().iter().enumerate() {
                say!("  {}: {}", n + 1, groove.name);
            }
            Ok(())
        }
        SongCommand::AddGroove(index) => controller.add_factory_groove(index).map(|_| ()),
        SongCommand::RemoveGroove(index) => controller.remove_groove(index),
        SongCommand::ExtractGroove(clip, grid, steps) => {
            let index = controller.extract_groove(
                crate::controller::ClipRef::Timeline(clip),
                grid,
                steps,
            )?;
            say!("Groove {} added to the pool.", index + 1);
            Ok(())
        }
        SongCommand::CommitGroove(index, clip, amounts) => {
            controller.commit_groove(index, crate::controller::ClipRef::Timeline(clip), amounts)
        }
        SongCommand::LiveGroove(index, clip, amounts) => {
            controller.set_live_groove(crate::controller::ClipRef::Timeline(clip), index, amounts)
        }
        SongCommand::Curve(owner, target, point, curve) => {
            controller.set_automation_curve(owner, target, point, curve)
        }
        SongCommand::DuplicateClips(clips) => {
            let copies = controller.duplicate_clips(&clips);
            let names: Vec<String> = copies.iter().map(ToString::to_string).collect();
            say!("Copies: {}", names.join(" "));
            Ok(())
        }
        SongCommand::DeleteClips(clips) => {
            controller.delete_clips(&clips);
            Ok(())
        }
        SongCommand::MoveClips(ticks, rows, clips) => controller.move_clips(&clips, ticks, rows),
    }
}
