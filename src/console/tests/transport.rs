//! The transport, the tempo, the test tone and the lines that are no command.

use super::*;

#[test]
fn empty_line_is_no_command() {
    assert_eq!(parse("   "), Ok(None));
}

#[test]
fn reads_transport_commands() {
    assert_eq!(
        parse("play"),
        Ok(Some(ConsoleCommand::Transport(TransportCommand::Play)))
    );
    assert_eq!(
        parse("stop"),
        Ok(Some(ConsoleCommand::Transport(TransportCommand::Stop)))
    );
    assert_eq!(
        parse("pos"),
        Ok(Some(ConsoleCommand::Transport(TransportCommand::Position)))
    );
    assert_eq!(
        parse("goto 5"),
        Ok(Some(ConsoleCommand::Transport(TransportCommand::Goto(5))))
    );
    assert!(parse("goto 0").is_err());
    assert!(parse("play now").is_err());
}

#[test]
fn reads_tempo() {
    assert_eq!(
        parse("tempo 128.5"),
        Ok(Some(ConsoleCommand::Transport(TransportCommand::Tempo(
            128.5
        ))))
    );
    assert!(parse("tempo 10").is_err());
    assert!(parse("tempo 1000").is_err());
    assert!(parse("tempo").is_err());
}

#[test]
fn reads_time_signature() {
    let six_eight = TimeSignature::new(6, 8).unwrap();
    assert_eq!(
        parse("sig 6/8"),
        Ok(Some(ConsoleCommand::Transport(
            TransportCommand::Signature(six_eight)
        )))
    );
    assert!(parse("sig 4/3").is_err());
    assert!(parse("sig 4").is_err());
    assert!(parse("sig x/4").is_err());
}

#[test]
fn reads_loop_commands() {
    assert_eq!(
        parse("loop 3 4"),
        Ok(Some(ConsoleCommand::Transport(TransportCommand::Loop {
            start_bar: 3,
            bars: 4
        })))
    );
    assert_eq!(
        parse("loop on"),
        Ok(Some(ConsoleCommand::Transport(
            TransportCommand::LoopEnabled(true)
        )))
    );
    assert_eq!(
        parse("loop off"),
        Ok(Some(ConsoleCommand::Transport(
            TransportCommand::LoopEnabled(false)
        )))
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
        Ok(Some(ConsoleCommand::Transport(
            TransportCommand::Metronome(false)
        )))
    );
    assert!(parse("metro").is_err());
}

#[test]
fn reads_frequency() {
    assert_eq!(
        parse("freq 220"),
        Ok(Some(ConsoleCommand::Program(ProgramCommand::Frequency(
            220.0
        ))))
    );
    assert!(parse("freq 5").is_err());
    assert!(parse("freq abc").is_err());
    assert!(parse("freq").is_err());
}

#[test]
fn reads_linear_volume() {
    assert_eq!(
        parse("vol 0.5"),
        Ok(Some(ConsoleCommand::Program(ProgramCommand::Volume(0.5))))
    );
    assert!(parse("vol 1.5").is_err());
    assert!(parse("vol -0.1").is_err());
}

#[test]
fn reads_volume_in_db() {
    let Ok(Some(ConsoleCommand::Program(ProgramCommand::Volume(gain)))) = parse("vol -6dB") else {
        panic!("`vol -6dB` must give a volume");
    };
    assert!((gain - 0.501).abs() < 1e-3);
    assert!(parse("vol 3db").is_err());
    assert!(parse("vol xdb").is_err());
}

#[test]
fn reads_other_commands() {
    assert_eq!(
        parse("peak"),
        Ok(Some(ConsoleCommand::Program(ProgramCommand::Peak)))
    );
    assert_eq!(
        parse("info"),
        Ok(Some(ConsoleCommand::Program(ProgramCommand::Info)))
    );
    assert_eq!(
        parse("cpu"),
        Ok(Some(ConsoleCommand::Program(ProgramCommand::Cpu)))
    );
    assert_eq!(
        parse("devices"),
        Ok(Some(ConsoleCommand::Program(ProgramCommand::Devices)))
    );
    assert_eq!(
        parse("help"),
        Ok(Some(ConsoleCommand::Program(ProgramCommand::Help)))
    );
    assert_eq!(
        parse("quit"),
        Ok(Some(ConsoleCommand::Program(ProgramCommand::Quit)))
    );
    assert!(parse("quit now").is_err());
}

#[test]
fn rejects_unknown_command() {
    assert!(parse("rewind").is_err());
    assert!(parse("freq 440 880").is_err());
}
