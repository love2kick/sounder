//! Song edits: locators, the tempo map, grooves, curves and clip selections.

use sounder_core::time::{TICKS_PER_QUARTER, TimeSignature};
use sounder_model::{AutomationOwner, AutomationTarget, ClipId, GrooveAmounts};

use super::args::{
    BarPosition, parse_automation_target, parse_bar_position, parse_clip, parse_grid, parse_index,
    parse_number, parse_owner, parse_percent, parse_tempo,
};
use super::{Access, Line, Subject};
use crate::controller::Controller;

/// The help lines of this subject.
pub(super) const HELP: &str = "  loc [<POSITION> [NAME]]  List the locators, or add one at a position (`loc 5 Verse`).
  locdel <N>          Remove locator N.  `locname <N> <NAME>` renames it.
  jump <N>|next|prev  Go to locator N, or to the next or previous locator.
  tempopoint <POSITION> <BPM> [ramp]  Add a tempo change. `ramp` moves the tempo in a line
                           to the next tempo point.
  tempodel <N>        Remove tempo point N.
  sigchange <POSITION> <N>/<D>  Change the time signature from the bar at the position.
  sigdel <N>          Remove time signature change N.
  tempomap            Show the tempo points and the time signature changes.
  capturemidi         Make clips of the notes that you played with no recording.
  grooves             Show the groove pool and the factory grooves.
  groove add <N>      Add factory groove N to the pool. `groove del <N>` removes groove N.
  groove extract <CLIP> [GRID] [STEPS]  Make a groove from a MIDI clip (default 1/16, 16 steps).
  groove commit <N> <CLIP> [TIMING%] [VELOCITY%] [QUANTIZE%]  Write groove N into a MIDI clip.
  groove live <N>|off <CLIP> [TIMING%] [VELOCITY%]  Play a MIDI clip with groove N. The notes do not change.
  curve <OWNER> <TARGET> <POINT> <CURVE>  Bend the segment after a point (-0.95 to 0.95).
  dupclips <CLIP>...  Copy clips to the end of their range. `delclips <CLIP>...` removes clips.
  moveclips <BEATS> <ROWS> <CLIP>...  Move clips by beats and track rows.
";

/// A song edit: locators, the tempo map, grooves, curves and clip selections.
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

impl Subject for SongCommand {
    const WORDS: &'static [&'static str] = &[
        "loc",
        "locdel",
        "locname",
        "jump",
        "tempopoint",
        "tempodel",
        "sigchange",
        "sigdel",
        "tempomap",
        "capturemidi",
        "grooves",
        "groove",
        "curve",
        "dupclips",
        "delclips",
        "moveclips",
    ];

    fn parse(line: &Line) -> Result<Option<Self>, String> {
        Ok(Some(match (line.name, line.args.as_slice()) {
            ("loc", []) => Self::Locators,
            ("loc", [position, rest @ ..]) => {
                Self::AddLocator(parse_bar_position(position)?, rest.join(" "))
            }
            ("locdel", [n]) => Self::RemoveLocator(parse_index(n)?),
            ("locname", [n, rest @ ..]) if !rest.is_empty() => {
                Self::RenameLocator(parse_index(n)?, rest.join(" "))
            }
            ("jump", ["next"]) => Self::GoTo(LocatorChoice::Next),
            ("jump", ["prev" | "previous"]) => Self::GoTo(LocatorChoice::Previous),
            ("jump", [n]) => Self::GoTo(LocatorChoice::Index(parse_index(n)?)),
            ("tempopoint", [position, bpm, rest @ ..]) => Self::AddTempo(
                parse_bar_position(position)?,
                parse_tempo(bpm)?,
                match rest {
                    [] => false,
                    ["ramp"] => true,
                    _ => return Ok(None),
                },
            ),
            ("tempodel", [n]) => Self::RemoveTempo(parse_index(n)?),
            ("sigchange", [position, signature]) => {
                let (numerator, denominator) = signature
                    .split_once('/')
                    .ok_or_else(|| line.wrong_arguments())?;
                let signature =
                    TimeSignature::new(parse_number(numerator)?, parse_number(denominator)?)
                        .ok_or(
                            "The time signature is not valid: 1 to 32 over 1, 2, 4, 8, 16 or 32.",
                        )?;
                Self::AddSignature(parse_bar_position(position)?, signature)
            }
            ("sigdel", [n]) => Self::RemoveSignature(parse_index(n)?),
            ("tempomap", []) => Self::TempoMap,
            ("capturemidi", []) => Self::CaptureMidi,
            ("grooves", []) => Self::Grooves,
            ("groove", ["add", n]) => Self::AddGroove(parse_index(n)?),
            ("groove", ["del", n]) => Self::RemoveGroove(parse_index(n)?),
            ("groove", ["extract", clip, rest @ ..]) => return parse_extract(clip, rest),
            ("groove", ["live", n, clip, rest @ ..]) => return parse_live(n, clip, rest),
            ("groove", ["commit", n, clip, rest @ ..]) => return parse_commit(n, clip, rest),
            ("curve", [owner, target, point, curve]) => Self::Curve(
                parse_owner(owner)?,
                parse_automation_target(target)?,
                parse_index(point)?,
                parse_number(curve)?,
            ),
            ("dupclips", list) => Self::DuplicateClips(parse_clips(list)?),
            ("delclips", list) => Self::DeleteClips(parse_clips(list)?),
            ("moveclips", [beats, rows, list @ ..]) => Self::MoveClips(
                parse_number::<f64>(beats)? * f64::from(TICKS_PER_QUARTER),
                parse_number(rows)?,
                parse_clips(list)?,
            ),
            _ => return Ok(None),
        }))
    }

    fn run(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Locators => show_locators(controller),
            Self::AddLocator(position, name) => {
                let index = controller.add_locator(song_tick(controller, position), &name);
                say!("Locator {} added.", index + 1);
                Ok(())
            }
            Self::RemoveLocator(index) => controller.remove_locator(index),
            Self::RenameLocator(index, name) => controller.rename_locator(index, &name),
            Self::GoTo(choice) => match choice {
                LocatorChoice::Index(index) => controller.locate_locator(index),
                LocatorChoice::Next => controller.jump_to_locator(true).map(|_| ()),
                LocatorChoice::Previous => controller.jump_to_locator(false).map(|_| ()),
            },
            Self::AddTempo(position, bpm, ramp) => controller
                .add_tempo_point(song_tick(controller, position), bpm, ramp)
                .map(|_| ()),
            Self::RemoveTempo(index) => controller.remove_tempo_point(index),
            Self::AddSignature(position, signature) => controller
                .add_signature_change(song_tick(controller, position), signature)
                .map(|_| ()),
            Self::RemoveSignature(index) => controller.remove_signature_change(index),
            Self::TempoMap => show_tempo_map(controller),
            Self::CaptureMidi => {
                let count = controller.capture_midi()?.len();
                say!("Captured {count} clip(s).");
                Ok(())
            }
            Self::Grooves => show_grooves(controller),
            Self::AddGroove(index) => controller.add_factory_groove(index).map(|_| ()),
            Self::RemoveGroove(index) => controller.remove_groove(index),
            Self::ExtractGroove(clip, grid, steps) => extract_groove(controller, clip, grid, steps),
            Self::CommitGroove(index, clip, amounts) => {
                controller.commit_groove(index, crate::controller::ClipRef::Timeline(clip), amounts)
            }
            Self::LiveGroove(index, clip, amounts) => controller.set_live_groove(
                crate::controller::ClipRef::Timeline(clip),
                index,
                amounts,
            ),
            Self::Curve(owner, target, point, curve) => {
                controller.set_automation_curve(owner, target, point, curve)
            }
            Self::DuplicateClips(clips) => duplicate_clips(controller, clips),
            Self::DeleteClips(clips) => {
                controller.delete_clips(&clips);
                Ok(())
            }
            Self::MoveClips(ticks, rows, clips) => controller.move_clips(&clips, ticks, rows),
        }
    }

    fn access(&mut self) -> Access<'_> {
        match self {
            Self::Locators
            | Self::AddLocator(..)
            | Self::RemoveLocator(_)
            | Self::RenameLocator(..)
            | Self::GoTo(_)
            | Self::AddTempo(..)
            | Self::RemoveTempo(_)
            | Self::AddSignature(..)
            | Self::RemoveSignature(_)
            | Self::TempoMap
            | Self::CaptureMidi
            | Self::Grooves
            | Self::AddGroove(_)
            | Self::RemoveGroove(_)
            | Self::ExtractGroove(..)
            | Self::CommitGroove(..)
            | Self::LiveGroove(..)
            | Self::Curve(..)
            | Self::DuplicateClips(_)
            | Self::DeleteClips(_)
            | Self::MoveClips(..) => Access::Free,
        }
    }
}

/// Show the locators.
fn show_locators(controller: &Controller) -> Result<(), String> {
    let timeline = controller.tempo_timeline(48_000.0);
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

/// Show the tempo changes and the signature changes.
fn show_tempo_map(controller: &Controller) -> Result<(), String> {
    let timeline = controller.tempo_timeline(48_000.0);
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

/// Show the grooves of the project and the factory grooves.
fn show_grooves(controller: &Controller) -> Result<(), String> {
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

/// Take a groove from a clip into the pool.
fn extract_groove(
    controller: &mut Controller,
    clip: ClipId,
    grid: f64,
    steps: usize,
) -> Result<(), String> {
    let index =
        controller.extract_groove(crate::controller::ClipRef::Timeline(clip), grid, steps)?;
    say!("Groove {} added to the pool.", index + 1);
    Ok(())
}

/// Copy clips and tell the new IDs.
fn duplicate_clips(controller: &mut Controller, clips: Vec<ClipId>) -> Result<(), String> {
    let copies = controller.duplicate_clips(&clips);
    let names: Vec<String> = copies.iter().map(ToString::to_string).collect();
    say!("Copies: {}", names.join(" "));
    Ok(())
}

/// The locator of `jump`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocatorChoice {
    Index(usize),
    Next,
    Previous,
}

/// Read the words after `groove extract`: a clip, a grid and the number of steps.
fn parse_extract(clip: &str, rest: &[&str]) -> Result<Option<SongCommand>, String> {
    let (grid, steps) = match rest {
        [] => (f64::from(TICKS_PER_QUARTER) / 4.0, 16),
        [grid] => (parse_grid(grid)?, 16),
        [grid, steps] => (parse_grid(grid)?, parse_number(steps)?),
        _ => return Ok(None),
    };
    let clip = parse_clip(clip)?;
    Ok(Some(SongCommand::ExtractGroove(clip, grid, steps)))
}

/// Read the words after `groove live`: a groove or `off`, a clip, the timing and the velocity.
fn parse_live(n: &str, clip: &str, rest: &[&str]) -> Result<Option<SongCommand>, String> {
    if rest.len() > 2 {
        return Ok(None);
    }
    let mut amounts = parse_amounts(rest)?;
    amounts.quantize = 0.0;
    let groove = match n {
        "off" => None,
        n => Some(parse_index(n)?),
    };
    let clip = parse_clip(clip)?;
    Ok(Some(SongCommand::LiveGroove(groove, clip, amounts)))
}

/// Read the words after `groove commit`: a groove, a clip, the timing, the velocity and the
/// quantize amount.
fn parse_commit(n: &str, clip: &str, rest: &[&str]) -> Result<Option<SongCommand>, String> {
    if rest.len() > 3 {
        return Ok(None);
    }
    let amounts = parse_amounts(rest)?;
    let (groove, clip) = (parse_index(n)?, parse_clip(clip)?);
    Ok(Some(SongCommand::CommitGroove(groove, clip, amounts)))
}

/// Read the timing, the velocity and the quantize amount of a groove. A missing one keeps its default.
fn parse_amounts(values: &[&str]) -> Result<GrooveAmounts, String> {
    let mut amounts = GrooveAmounts::default();
    let parts = [
        &mut amounts.timing,
        &mut amounts.velocity,
        &mut amounts.quantize,
    ];
    for (value, part) in values.iter().zip(parts) {
        *part = parse_percent(value)?;
    }
    Ok(amounts)
}

/// Read the clips of a command for more than one clip.
fn parse_clips(values: &[&str]) -> Result<Vec<ClipId>, String> {
    if values.is_empty() {
        return Err("Type one or more clips, for example `c3 c4`.".into());
    }
    values.iter().map(|value| parse_clip(value)).collect()
}

/// Give the tick of a position in the song. The signature changes count.
fn song_tick(controller: &Controller, position: BarPosition) -> f64 {
    let timeline = controller.tempo_timeline(48_000.0);
    let bar = timeline.bar_tick(position.bar);
    let signature = timeline.state_at(bar).signature;
    bar + f64::from(position.beat.saturating_sub(1)) * f64::from(signature.ticks_per_beat())
        + f64::from(position.tick)
}
