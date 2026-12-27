//! The transport, the tempo, the test tone and the lines that are no command.

use super::*;

#[test]
fn empty_line_is_no_command() {
    assert_eq!(parse("   "), Ok(None));
}

#[test]
fn reads_transport_commands() {
    assert_eq!(parse("play"), Ok(Some(ConsoleCommand::Play)));
    assert_eq!(parse("stop"), Ok(Some(ConsoleCommand::Stop)));
    assert_eq!(parse("pos"), Ok(Some(ConsoleCommand::Position)));
    assert_eq!(parse("goto 5"), Ok(Some(ConsoleCommand::Goto(5))));
    assert!(parse("goto 0").is_err());
    assert!(parse("play now").is_err());
}

#[test]
fn reads_tempo() {
    assert_eq!(parse("tempo 128.5"), Ok(Some(ConsoleCommand::Tempo(128.5))));
    assert!(parse("tempo 10").is_err());
    assert!(parse("tempo 1000").is_err());
    assert!(parse("tempo").is_err());
}

#[test]
fn reads_time_signature() {
    let six_eight = TimeSignature::new(6, 8).unwrap();
    assert_eq!(
        parse("sig 6/8"),
        Ok(Some(ConsoleCommand::Signature(six_eight)))
    );
    assert!(parse("sig 4/3").is_err());
    assert!(parse("sig 4").is_err());
    assert!(parse("sig x/4").is_err());
}

#[test]
fn reads_loop_commands() {
    assert_eq!(
        parse("loop 3 4"),
        Ok(Some(ConsoleCommand::Loop {
            start_bar: 3,
            bars: 4
        }))
    );
    assert_eq!(
        parse("loop on"),
        Ok(Some(ConsoleCommand::LoopEnabled(true)))
    );
    assert_eq!(
        parse("loop off"),
        Ok(Some(ConsoleCommand::LoopEnabled(false)))
    );
    assert!(parse("loop 0 4").is_err());
    assert!(parse("loop 1 0").is_err());
    assert!(parse("loop maybe").is_err());
    assert!(parse("loop").is_err());
}

#[test]
fn reads_metronome_switch() {
    assert_eq!(
        parse("metro off"),
        Ok(Some(ConsoleCommand::Metronome(false)))
    );
    assert!(parse("metro").is_err());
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
fn reads_other_commands() {
    assert_eq!(parse("peak"), Ok(Some(ConsoleCommand::Peak)));
    assert_eq!(parse("info"), Ok(Some(ConsoleCommand::Info)));
    assert_eq!(parse("cpu"), Ok(Some(ConsoleCommand::Cpu)));
    assert_eq!(parse("devices"), Ok(Some(ConsoleCommand::Devices)));
    assert_eq!(parse("help"), Ok(Some(ConsoleCommand::Help)));
    assert_eq!(parse("quit"), Ok(Some(ConsoleCommand::Quit)));
    assert!(parse("quit now").is_err());
}

#[test]
fn rejects_unknown_command() {
    assert!(parse("rewind").is_err());
    assert!(parse("freq 440 880").is_err());
}
