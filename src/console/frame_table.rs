//! The frame tables of an MDRC.

use sounder_engine::TrackId;

use super::args::{parse_number, parse_track, quoted_words};
use super::synth::SynthCommand;
use crate::controller::Controller;
use crate::controller::mods::ModOwner;
use crate::controller::table_edit::{TableEdit, TableName};

/// The help lines of this subject.
pub(super) const HELP: &str =
    "  frametable <TRACK>  Show the frame tables of the MDRC of a track. They change a note on the
                      frames of its frame clock.
  frametable <TRACK> wave|pitch|pulse|cutoff <STEPS>|off [speed=N] [loop=N|off]
                      [release=N|off] [osc=1,2,3]  Set a table. Steps with commas:
                      wave: T S P N (triangle, saw, pulse, noise), - (no wave), . (the knob),
                      then r y t (ring, sync, test). pitch: +7 -12 (semitones), =36 (a key),
                      k1 to k8 (held keys, voice mode Mono). pulse (0 to 4095) and cutoff
                      (0 to 2047): =2048 (set), +24*40 (add 24 at each of 40 moves).
                      Without steps, only the settings change.
";

/// A change of the frame tables of an MDRC (console `frametable`).
#[derive(Debug, Clone, PartialEq)]
pub enum FrameTableCommand {
    /// Show the tables.
    List,
    /// Change one table.
    Set(TableName, TableEdit),
}

/// Read the words after `frametable`.
pub(super) fn parse_frame_table(rest: &str) -> Result<SynthCommand, String> {
    const USAGE: &str = "Type `frametable <TRACK>` or `frametable <TRACK> \
                         wave|pitch|pulse|cutoff <STEPS>|off [speed=N] [loop=N|off] \
                         [release=N|off] [osc=1,2,3]`.";
    let words = quoted_words(rest)?;
    let (track, command) = match words.as_slice() {
        [track] => (track, FrameTableCommand::List),
        [track, table, changes @ ..] if !changes.is_empty() => {
            let name = TableName::parse(table).ok_or_else(|| {
                format!("`{table}` is not a frame table. Type wave, pitch, pulse or cutoff.")
            })?;
            let mut edit = TableEdit::default();
            for (at, word) in changes.iter().enumerate() {
                read_word(word, at == 0, &mut edit)?;
            }
            (track, FrameTableCommand::Set(name, edit))
        }
        _ => return Err(USAGE.into()),
    };
    Ok(SynthCommand::FrameTable(parse_track(track)?, command))
}

/// Read one word of a change into `edit`. The steps can only be the `first` word.
fn read_word(word: &str, first: bool, edit: &mut TableEdit) -> Result<(), String> {
    let place = |value: &str| match value {
        "off" => Ok(None),
        number => parse_number(number).map(Some),
    };
    match word.split_once('=') {
        Some(("speed", value)) => edit.speed = Some(parse_number(value)?),
        Some(("loop", value)) => edit.loop_step = Some(place(value)?),
        Some(("release", value)) => edit.release = Some(place(value)?),
        Some(("osc", value)) => {
            edit.oscillators = Some(
                value
                    .split(',')
                    .map(parse_number)
                    .collect::<Result<_, _>>()?,
            );
        }
        _ if first && word == "off" => edit.steps = Some(Vec::new()),
        _ if first => edit.steps = Some(word.split(',').map(str::to_owned).collect()),
        _ => {
            return Err(format!(
                "`{word}` is not a setting of a table. Type speed=, loop=, release= or osc=."
            ));
        }
    }
    Ok(())
}

/// Run a console `frametable` command and show the tables of the track.
pub(super) fn run_frame_table(
    controller: &mut Controller,
    track: TrackId,
    command: FrameTableCommand,
) -> Result<(), String> {
    let owner = ModOwner::Track(track);
    let mut tables = controller.frame_tables(owner)?;
    if let FrameTableCommand::Set(name, edit) = command {
        edit.apply(name, &mut tables).map_err(|errors| {
            let lines = errors
                .iter()
                .map(|(field, text)| format!("{field}: {text}"));
            lines.collect::<Vec<_>>().join("\n")
        })?;
        controller.set_frame_tables(owner, &tables)?;
    }
    for name in TableName::ALL {
        say!("  {:<7} {}", name.name(), line(&name.read(&tables)));
    }
    Ok(())
}

/// Give a table as the words of the command.
fn line(table: &TableEdit) -> String {
    let steps = table.steps.as_deref().unwrap_or_default();
    if steps.is_empty() {
        return "off".to_owned();
    }
    let mut words = vec![steps.join(",")];
    words.extend(table.speed.map(|speed| format!("speed={speed}")));
    words.extend(table.loop_step.flatten().map(|step| format!("loop={step}")));
    words.extend(
        table
            .release
            .flatten()
            .map(|step| format!("release={step}")),
    );
    words.extend(table.oscillators.as_ref().map(|list| {
        let numbers: Vec<String> = list.iter().map(ToString::to_string).collect();
        format!("osc={}", numbers.join(","))
    }));
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::console_app::run_window_line;
    use crate::controller::{InstrumentChoice, NewTrack, offline_controller};

    fn parsed(rest: &str) -> FrameTableCommand {
        match parse_frame_table(rest).unwrap() {
            SynthCommand::FrameTable(track, command) => {
                assert_eq!(track, TrackId(2));
                command
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_words_give_the_change() {
        assert_eq!(parsed("2"), FrameTableCommand::List);
        let edit = TableEdit {
            steps: Some(vec!["=90".into(), "-1".into()]),
            speed: Some(3),
            loop_step: Some(Some(1)),
            release: Some(None),
            oscillators: Some(vec![1, 2]),
        };
        assert_eq!(
            parsed("2 pitch =90,-1 speed=3 loop=1 release=off osc=1,2"),
            FrameTableCommand::Set(TableName::Pitch, edit)
        );
        let only_speed = TableEdit {
            speed: Some(2),
            ..TableEdit::default()
        };
        assert_eq!(
            parsed("2 wave speed=2"),
            FrameTableCommand::Set(TableName::Wave, only_speed)
        );
        for bad in [
            "",
            "2 wave",
            "2 lamp N",
            "2 wave N P",
            "2 wave N speed=x",
            "x",
        ] {
            assert!(parse_frame_table(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_command_shows_and_changes_the_tables() {
        crate::controller::register_builtin_synths();
        let mut c = offline_controller();
        c.set_plugin_catalog(sounder_plugin::catalog::scan(
            &[],
            &sounder_plugin::catalog::Scanner::InProcess,
            None,
            false,
        ));
        let choice = InstrumentChoice::Plugin(sounder_mdrc::ID.to_owned());
        c.add_track(NewTrack::Midi(Some(choice)), None).unwrap();
        let track = c.project().tracks().len();
        let mut run = |rest: &str| run_window_line(&mut c, &format!("frametable {track} {rest}"));
        assert!(run("").unwrap().contains("wave    off"));
        let shown = run("pulse =2048,+24*40 loop=2 osc=1").unwrap();
        let line = "pulse   =2048,+24*40 speed=1 loop=2 osc=1";
        assert!(shown.contains(line), "{shown}");
        assert!(run("pulse x").unwrap_err().contains("steps[0]"));
        assert!(run("pulse off").unwrap().contains("pulse   off"));
    }
}
