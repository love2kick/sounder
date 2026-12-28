//! Listening: what a person hears, not the project.

use std::path::PathBuf;

use super::args::{parse_number, path_after};
use super::{Access, Line, Subject};
use crate::controller::Controller;

/// The help lines of the cue output.
pub(super) const HELP_CUE: &str =
    "  cue on|off|<DB>     The browser preview plays on the outputs 3 and 4 (headphones),
                      with a volume in dB. The output device needs 4 or more channels.
";

/// The help lines of this subject.
pub(super) const HELP: &str = "\
Listening (changes only what you hear, not the meters, the project or an export):
  dim on|off|<DB>     Make the output quieter, or set how much: 1 to 40 dB (12 at the start).
  mono on|off         Hear the sum of left and right on both sides.
  ref <FILE>          Choose a reference: a WAV, FLAC or MP3 file of at most 12 minutes.
  ref on|off          Hear the reference in place of the mix, at the loudness of the mix.
";

/// A command of the listening tools.
#[derive(Debug, Clone, PartialEq)]
pub enum ListeningCommand {
    /// Turn "Dim" on or off.
    Dim(bool),
    /// Set the level of "Dim" in dB (under 0) and turn it on.
    DimLevel(f32),
    /// Turn "Mono" on or off.
    Mono(bool),
    /// Choose the reference file.
    ReferenceFile(PathBuf),
    /// Play the reference in place of the mix, or the mix.
    Reference(bool),
    /// Turn the cue output on with a volume in dB, or off (`None`).
    Cue(Option<f32>),
}

impl Subject for ListeningCommand {
    const WORDS: &'static [&'static str] = &["dim", "mono", "cue", "ref"];

    fn parse(line: &Line) -> Result<Option<Self>, String> {
        if let Some(rest) = path_after(line.text, "ref") {
            return match rest.as_str() {
                "on" => Ok(Some(Self::Reference(true))),
                "off" => Ok(Some(Self::Reference(false))),
                "" => Err("Type `ref <FILE>`, `ref on` or `ref off`.".into()),
                path => Ok(Some(Self::ReferenceFile(PathBuf::from(path)))),
            };
        }
        Ok(Some(match (line.name, line.args.as_slice()) {
            ("dim", ["on"]) => Self::Dim(true),
            ("dim", ["off"]) => Self::Dim(false),
            ("dim", [db]) => {
                let db: f32 = parse_number(db.trim_end_matches("dB"))?;
                if !(1.0..=40.0).contains(&db.abs()) {
                    return Err("Type `dim <DB>` with 1 to 40, for example `dim 12`.".into());
                }
                Self::DimLevel(-db.abs())
            }
            ("mono", ["on"]) => Self::Mono(true),
            ("mono", ["off"]) => Self::Mono(false),
            ("cue", ["off"]) => Self::Cue(None),
            ("cue", ["on"]) => Self::Cue(Some(0.0)),
            ("cue", [db]) => Self::Cue(Some(parse_number(db.trim_end_matches("dB"))?)),
            _ => return Ok(None),
        }))
    }

    fn run(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Cue(db) => set_cue(controller, db),
            Self::Dim(on) => {
                controller.set_dim(on);
                say_dim(controller);
                Ok(())
            }
            Self::DimLevel(db) => {
                controller.set_dim_db(db);
                controller.set_dim(true);
                say_dim(controller);
                Ok(())
            }
            Self::Mono(on) => set_mono(controller, on),
            Self::ReferenceFile(path) => choose_reference(controller, path),
            Self::Reference(on) => hear_reference(controller, on),
        }
    }

    fn access(&mut self) -> Access<'_> {
        match self {
            // This path has no check yet.
            Self::ReferenceFile(_) => Access::Free,
            Self::Dim(_)
            | Self::DimLevel(_)
            | Self::Mono(_)
            | Self::Reference(_)
            | Self::Cue(_) => Access::Free,
        }
    }
}

/// Turn the cue output on or off and tell what plays there.
fn set_cue(controller: &mut Controller, db: Option<f32>) -> Result<(), String> {
    controller.set_cue(db);
    match db {
        Some(db) if controller.cue_active() => {
            say!("Cue output on: {db:.1} dB on the outputs 3 and 4.")
        }
        Some(_) => say!(
            "Cue output on. The output device has fewer than 4 channels: the preview plays in the master."
        ),
        None => say!("Cue output off."),
    }
    Ok(())
}

/// Turn "Mono" on or off.
fn set_mono(controller: &mut Controller, on: bool) -> Result<(), String> {
    controller.set_mono(on);
    if on {
        say!("You hear the sum of left and right on both sides.");
    } else {
        say!("You hear stereo.");
    }
    Ok(())
}

/// Choose the reference file.
fn choose_reference(controller: &mut Controller, path: PathBuf) -> Result<(), String> {
    if path.is_file() {
        say!("{} loads. `ref on` plays it.", path.display());
        controller.choose_reference(path);
        Ok(())
    } else {
        Err(format!("There is no file {}.", path.display()))
    }
}

/// Play the reference or the mix, and tell which.
fn hear_reference(controller: &mut Controller, on: bool) -> Result<(), String> {
    controller.hear_reference(on).map(|()| {
        if on && controller.reference_loads() {
            say!("The file loads. You hear the reference when it is ready.");
        } else if on {
            say!(
                "You hear the reference. {}",
                controller.reference_loudness_text()
            );
        } else {
            say!("You hear the mix.");
        }
    })
}

/// Tell the state of "Dim".
fn say_dim(controller: &Controller) {
    if controller.dim() {
        let level = -controller.monitor_choices().dim_db;
        say!("The output is {level:.0} dB quieter. The meters and the export do not change.");
    } else {
        say!("The output has its full level.");
    }
}
