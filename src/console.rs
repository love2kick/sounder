//! Text commands from the console.
//!
//! This is the temporary user interface until the window interface is ready.

use sounder_core::level::db_to_gain;
use sounder_engine::{MAX_FREQUENCY, MIN_FREQUENCY};

/// The help text for the console commands.
pub const HELP: &str = "\
Commands:
  freq <HZ>       Set the tone frequency (20 to 20000 Hz).
  vol <GAIN>      Set the volume (0 to 1), for example `vol 0.5`.
  vol <DB>db      Set the volume in dB, for example `vol -12db`.
  peak            Show the peak level since the last `peak` command.
  info            Show the output device and the stream format.
  devices         Show the output devices.
  help            Show this text.
  quit            Stop Sounder.";

/// A console command.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ConsoleCommand {
    /// Set the tone frequency in Hz.
    Frequency(f32),
    /// Set the volume as a linear gain.
    Volume(f32),
    /// Show the peak level.
    Peak,
    /// Show the output device and the stream format.
    Info,
    /// Show the output devices.
    Devices,
    /// Show the help text.
    Help,
    /// Stop Sounder.
    Quit,
}

/// Read one console line.
///
/// Gives `Ok(None)` for an empty line.
///
/// # Errors
///
/// Gives a message for the user if the line is not a valid command.
pub fn parse(line: &str) -> Result<Option<ConsoleCommand>, String> {
    let mut words = line.split_whitespace();
    let Some(name) = words.next() else {
        return Ok(None);
    };
    let argument = words.next();
    if words.next().is_some() {
        return Err("Too many arguments. Type `help` to see the commands.".into());
    }

    let command = match (name, argument) {
        ("freq", Some(value)) => ConsoleCommand::Frequency(parse_frequency(value)?),
        ("vol", Some(value)) => ConsoleCommand::Volume(parse_volume(value)?),
        ("freq" | "vol", None) => return Err(format!("`{name}` needs a value.")),
        ("peak", None) => ConsoleCommand::Peak,
        ("info", None) => ConsoleCommand::Info,
        ("devices", None) => ConsoleCommand::Devices,
        ("help", None) => ConsoleCommand::Help,
        ("quit" | "exit", None) => ConsoleCommand::Quit,
        (_, Some(_)) if ["peak", "info", "devices", "help", "quit", "exit"].contains(&name) => {
            return Err(format!("`{name}` has no arguments."));
        }
        _ => {
            return Err(format!(
                "Unknown command `{name}`. Type `help` to see the commands."
            ));
        }
    };
    Ok(Some(command))
}

fn parse_frequency(value: &str) -> Result<f32, String> {
    let hz: f32 = value
        .parse()
        .map_err(|_| format!("`{value}` is not a number."))?;
    if !(MIN_FREQUENCY..=MAX_FREQUENCY).contains(&hz) {
        return Err(format!(
            "The frequency must be {MIN_FREQUENCY} to {MAX_FREQUENCY} Hz."
        ));
    }
    Ok(hz)
}

/// Read a volume as a linear gain (`0.5`) or in decibels (`-6db`).
fn parse_volume(value: &str) -> Result<f32, String> {
    let lower = value.to_ascii_lowercase();
    let gain = match lower.strip_suffix("db") {
        Some(db) => {
            let db: f32 = db
                .parse()
                .map_err(|_| format!("`{value}` is not a level in dB."))?;
            if db > 0.0 {
                return Err("The level must be 0 dB or less.".into());
            }
            db_to_gain(db)
        }
        None => lower
            .parse()
            .map_err(|_| format!("`{value}` is not a number."))?,
    };
    if !(0.0..=1.0).contains(&gain) {
        return Err("The volume must be 0 to 1.".into());
    }
    Ok(gain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_line_is_no_command() {
        assert_eq!(parse("   "), Ok(None));
    }

    #[test]
    fn reads_frequency() {
        assert_eq!(
            parse("freq 220"),
            Ok(Some(ConsoleCommand::Frequency(220.0)))
        );
        assert!(parse("freq 5").is_err());
        assert!(parse("freq abc").is_err());
        assert!(parse("freq").is_err());
    }

    #[test]
    fn reads_linear_volume() {
        assert_eq!(parse("vol 0.5"), Ok(Some(ConsoleCommand::Volume(0.5))));
        assert!(parse("vol 1.5").is_err());
        assert!(parse("vol -0.1").is_err());
    }

    #[test]
    fn reads_volume_in_db() {
        let Ok(Some(ConsoleCommand::Volume(gain))) = parse("vol -6dB") else {
            panic!("`vol -6dB` must give a volume");
        };
        assert!((gain - 0.501).abs() < 1e-3);
        assert!(parse("vol 3db").is_err());
        assert!(parse("vol xdb").is_err());
    }

    #[test]
    fn reads_commands_without_arguments() {
        assert_eq!(parse("peak"), Ok(Some(ConsoleCommand::Peak)));
        assert_eq!(parse("info"), Ok(Some(ConsoleCommand::Info)));
        assert_eq!(parse("devices"), Ok(Some(ConsoleCommand::Devices)));
        assert_eq!(parse("help"), Ok(Some(ConsoleCommand::Help)));
        assert_eq!(parse("quit"), Ok(Some(ConsoleCommand::Quit)));
        assert!(parse("quit now").is_err());
    }

    #[test]
    fn rejects_unknown_command() {
        assert!(parse("play").is_err());
        assert!(parse("freq 440 880").is_err());
    }
}
