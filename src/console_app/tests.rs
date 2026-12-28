use super::*;
use crate::controller::{NewTrack, offline_controller};

/// Acceptance test 6 of phase 194: the console commands of the text notes.
#[test]
fn the_console_adds_shows_and_removes_text_notes() {
    let mut c = crate::controller::offline_controller();
    let mut run = |line: &str| run_window_line(&mut c, line);
    assert!(run("notes").unwrap().contains("No notes"));
    assert_eq!(run("note hat too loud").unwrap().trim(), "Note 1 added.");
    run("goto 5").unwrap();
    run("note 4 bars too long").unwrap();
    run("notedone 1").unwrap();
    let list = run("notes").unwrap();
    let lines: Vec<&str> = list.lines().map(str::trim).collect();
    assert_eq!(
        lines,
        ["2 [ ] 4 bars too long · bar 5", "1 [x] hat too loud"]
    );
    run("notedel 1").unwrap();
    assert!(run("notedel 1").is_err());
    assert_eq!(c.notes().len(), 1);
    assert_eq!(c.history_depth(), 0);
    c.stop_autosave();
}

#[test]
fn patch_sample_answers_when_the_sample_is_ready() {
    // D122: the answer came at the start of the import, so a render right
    // after the command played without the sample.
    let mut controller = offline_controller();
    run_window_line(&mut controller, "miditrack patch").unwrap();
    let track = controller.project().tracks().last().unwrap().id;
    let file =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("demo/audio/bass_sounder_120.wav");
    let answer = run_window_line(
        &mut controller,
        &format!("patch {track} sample 2 {}", file.display()),
    )
    .unwrap();
    assert!(
        answer.contains("Sample 2 is ready: bass_sounder_120.wav"),
        "{answer}"
    );
    assert_eq!(controller.sample_file(track, 1), Some(file.as_path()));
    assert_eq!(controller.pending_imports(), 0);
}

#[test]
fn a_granular_patch_on_a_short_word_warns_after_the_load() {
    // D123: the grains read the silence after the word, with no warning.
    let mut controller = offline_controller();
    run_window_line(&mut controller, "miditrack patch").unwrap();
    let track = controller.project().tracks().last().unwrap().id;
    run_window_line(
        &mut controller,
        &format!("patch {track} load factory:Granular cloud"),
    )
    .unwrap();
    let file =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("demo/audio/vocal_word_up.wav");
    let answer = run_window_line(
        &mut controller,
        &format!("patch {track} sample 1 {}", file.display()),
    )
    .unwrap();
    assert!(
        answer.contains("Warning: \"Grains\" reads sample 1"),
        "{answer}"
    );
    assert!(answer.contains("the position is 40 %"), "{answer}");
}

#[test]
fn patch_lines_build_an_instrument_and_an_effect() {
    let mut controller = offline_controller();
    let run = |c: &mut Controller, line: &str| run_window_line(c, line);
    run(&mut controller, "miditrack patch").unwrap();
    let track = controller.project().tracks().last().unwrap().id;
    let t = track.to_string();
    let lines = [
        "patch T clear",
        "patch T add voice name=Voice",
        "patch T add osc",
        "patch T add adsr",
        "patch T add mul",
        "patch T add out",
        "patch T connect 1.Pitch 2.Pitch",
        "patch T connect 1.Gate 3.Gate",
        "patch T connect 2.Out 4.A",
        "patch T connect 3.Out 4.B",
        "patch T set 2 Wave Square",
    ];
    for line in lines {
        run(&mut controller, &line.replace('T', &t)).unwrap();
    }
    // A value is a number or the name of a step.
    assert!(run(&mut controller, &format!("patch {t} set 2 Wave Noise")).is_err());
    let answer = run(&mut controller, &format!("patch {t} connect 4.Out 5.L")).unwrap();
    assert!(
        answer.contains("The patch compiles: 5 modules, 8 voice(s)"),
        "{answer}"
    );
    let answer = run(&mut controller, &format!("patch {t} add lfo")).unwrap();
    assert!(answer.contains("Module 6 (lfo)"), "{answer}");
    let answer = run(&mut controller, &format!("patch {t} connect 2.Out 6.Rate")).unwrap();
    assert!(answer.contains("does not compile"), "{answer}");
    assert!(answer.contains("tocontrol"), "{answer}");
    run(&mut controller, &format!("patch {t} remove 6")).unwrap();
    run(&mut controller, &format!("patch {t} add core")).unwrap();
    run(
        &mut controller,
        &format!("patch {t} code 6 \"in x; out y; y = tanh(x * 2);\""),
    )
    .unwrap();
    let answer = run(
        &mut controller,
        &format!("patch {t} code 6 \"out y; y = q;\""),
    );
    assert!(answer.unwrap_err().contains("line 1, column 12"));
    let shown = run(&mut controller, &format!("patch {t}")).unwrap();
    assert!(
        shown.contains("2 osc \"Oscillator 2\"  Wave=Square"),
        "{shown}"
    );
    assert!(shown.contains("1.Pitch -> 2.Pitch"), "{shown}");
    assert!(
        run(&mut controller, &format!("patch {t} kinds"))
            .unwrap()
            .contains("wavetable")
    );
    // An effect patch on the same track, from the factory.
    run(&mut controller, &format!("addfx {t} patchfx")).unwrap();
    let device = controller.project().track(track).unwrap().devices[0].id;
    let answer = run(
        &mut controller,
        &format!("patch {device} load \"factory:Dub delay\""),
    )
    .unwrap();
    assert!(
        answer.contains("1 cable(s) with one block of delay"),
        "{answer}"
    );
    assert!(run(&mut controller, &format!("patch {device} voices 4")).is_err());
    // The panel: a knob, a scope of a module output, a move, a removal.
    assert!(
        run(
            &mut controller,
            &format!("patch {device} panel add knob 2 at 0,0")
        )
        .is_err()
    );
    let answer = run(
        &mut controller,
        &format!("patch {device} panel add knob 2 at 18,0"),
    );
    assert!(answer.unwrap().contains("Panel item 8."));
    run(
        &mut controller,
        &format!("patch {device} panel add scope 9.1"),
    )
    .unwrap();
    assert!(
        run(
            &mut controller,
            &format!("patch {device} panel add scope 99.1")
        )
        .is_err()
    );
    run(
        &mut controller,
        &format!("patch {device} panel move 8 18,4 2x2"),
    )
    .unwrap();
    let panel = run(&mut controller, &format!("patch {device} panel")).unwrap();
    assert!(panel.contains("scope 9.1"), "{panel}");
    assert!(panel.contains("at 18,4 size 2x2"), "{panel}");
    run(&mut controller, &format!("patch {device} panel remove 8")).unwrap();
    run(&mut controller, &format!("patch {device} arrange")).unwrap();
    assert!(run(&mut controller, &format!("patch {device} sample 1 x.wav")).is_err());
    assert!(run(&mut controller, &format!("patch {t} sample 9 x.wav")).is_err());
    controller.shutdown();
}

#[test]
fn route_lines_build_the_route_of_the_stop_condition() {
    use sounder_core::route::Node;
    let mut controller = offline_controller();
    let track = controller
        .add_track(
            crate::controller::NewTrack::Midi(Some(crate::controller::InstrumentChoice::Builtin(
                sounder_engine::InstrumentKind::Synth2,
            ))),
            None,
        )
        .unwrap();
    // Osc 1 → filter 1 → fold → filter 2, next to osc 2 → comb.
    for line in [
        "route N unlink osc2 filter1",
        "route N unlink filter1 filter2",
        "route N link filter1 fx1",
        "route N link fx1 filter2",
        "route N link osc2 fx2",
        "route N link fx2 out",
        "param N 199 4",
        "param N 205 6",
    ] {
        let line = line.replace('N', &track.to_string());
        run_window_line(&mut controller, &line).unwrap();
    }
    let answer = run_window_line(&mut controller, &format!("route {track}")).unwrap();
    assert!(
        answer.contains("Order: Filter 1, FX 1, Filter 2, FX 2, Out"),
        "{answer}"
    );
    assert!(answer.contains("FX 2 -> Out  1.00"), "{answer}");
    let owner = crate::controller::mods::ModOwner::Track(track);
    let route = controller.route(owner).unwrap();
    assert_eq!(route.level(Node::Osc(1), Node::Filter(0)), None);
    assert!(run_window_line(&mut controller, &format!("route {track} link out osc1")).is_err());
    controller.shutdown();
}

#[test]
fn window_lines_run_commands_and_give_errors() {
    let mut controller = offline_controller();
    assert_eq!(
        run_window_line(&mut controller, "tempo 100"),
        Ok(String::new())
    );
    assert_eq!(controller.settings().tempo, 100.0);
    assert_eq!(run_window_line(&mut controller, ""), Ok(String::new()));
    // The answer of a list command comes back as text, not on the terminal.
    let answer = run_window_line(&mut controller, "pos").unwrap();
    assert!(answer.contains("Tempo:     100 BPM"), "{answer}");
    assert!(run_window_line(&mut controller, "quit").is_err());
    assert!(run_window_line(&mut controller, "nosuchcommand").is_err());
    assert!(run_window_line(&mut controller, "tempo 5").is_err());
    controller.shutdown();
}

/// Phase 196: the monitor from the console. It makes no undo step.
#[test]
fn the_console_changes_what_the_person_hears() {
    let mut c = offline_controller();
    let mut run = |line: &str| run_window_line(&mut c, line);
    assert!(run("dim 20").unwrap().contains("20 dB quieter"));
    assert!(run("dim off").unwrap().contains("full level"));
    assert!(run("mono on").unwrap().contains("both sides"));
    assert!(run("ref on").unwrap_err().contains("Choose a reference"));
    assert!(run("ref /nowhere/a.wav").unwrap_err().contains("no file"));
    let song = concat!(env!("CARGO_MANIFEST_DIR"), "/demo/audio/vocal_word_up.wav");
    assert!(run(&format!("ref {song}")).unwrap().contains("loads"));
    assert!(run("ref on").unwrap().contains("ou hear the reference"));
    assert!(c.hears_reference() && c.mono() && !c.dim());
    assert_eq!(c.monitor_choices().dim_db, -20.0);
    assert_eq!(c.history_depth(), 0);
    c.shutdown();
}

/// LS-14: the candidates from the console. They make no undo step.
#[test]
fn the_console_shows_and_changes_the_candidates() {
    let mut c = offline_controller();
    let mut run = |line: &str| run_window_line(&mut c, line);
    assert!(run("cand").unwrap().contains("0 of 32 candidates."));
    assert!(run("cand add effect:eq").unwrap().contains("eq is a"));
    assert!(run("cand add 1").unwrap().contains("is a candidate"));
    assert!(run("cand add effect:nothing").is_err());
    assert!(run("cand add 999999").is_err());
    let list = run("cand").unwrap();
    assert!(list.contains("1  eq  (effect:eq)"), "{list}");
    assert!(list.contains("2 of 32 candidates."), "{list}");
    run("cand del 1").unwrap();
    assert!(run("cand del 2").unwrap_err().contains("There are 1"));
    assert!(run("cand clear").unwrap().contains("1 candidates removed"));
    assert!(run("cand").unwrap().contains("0 of 32"));
    assert_eq!(c.history_depth(), 0);
}

/// RP-2: a number in the range is the stored value as before, a larger one
/// is a percent. A step number stays a number.
#[test]
fn parameter_lines_take_percent_and_units() {
    let mut c = offline_controller();
    let mut run = |line: &str| run_window_line(&mut c, line);
    run("addfx master chorus").unwrap();
    for (value, text) in [
        ("0.8", "Mix: 80 %"),
        ("50 %", "Mix: 50 %"),
        ("50%", "Mix: 50 %"),
        ("50", "Mix: 50 %"),
        ("1", "Mix: 100 %"),
    ] {
        let answer = run(&format!("fxparam d1 7 {value}")).unwrap();
        assert!(answer.contains(text), "{value}: {answer}");
    }
    let answer = run("fxparam d1 2 0.3 Hz").unwrap();
    assert!(answer.contains("Rate: 0.30 Hz"), "{answer}");
    assert!(run("fxparam d1 7 loud").unwrap_err().contains("`loud`"));
    assert!(run("fxparam d1 99 1").unwrap_err().contains("99"));
    assert!(run("fxparam d9 1 1").is_err());

    run("autopoint master d1:7 1 40 %").unwrap();
    run("autopoint master d1:7 2 0.7").unwrap();
    let answer = run("auto master").unwrap();
    assert!(
        answer.contains("40 %") && answer.contains("70 %"),
        "{answer}"
    );

    run("addfx master distortion").unwrap();
    // Step number 2 is 3 bands, the name `2` is 2 bands.
    let answer = run("fxparam d2 4 2").unwrap();
    assert!(answer.contains("Bands: 3"), "{answer}");
    let answer = run("fx master").unwrap();
    assert!(
        answer.contains("Band 4 does not run: `Bands` is 3."),
        "{answer}"
    );
    assert!(!answer.contains("Band 3 does not run"), "{answer}");
}

/// D201: the text named no device and no track.
#[test]
fn window_names_the_owner_that_does_not_exist() {
    let mut controller = offline_controller();
    let mut error = |line: &str| run_window_line(&mut controller, line).unwrap_err();
    assert_eq!(error("window d99"), "There is no device d99.");
    assert_eq!(error("window 99"), "There is no track 99.");
    let track = controller.add_track(NewTrack::Audio, None).unwrap();
    let error = run_window_line(&mut controller, &format!("window {track}")).unwrap_err();
    assert_eq!(error, format!("Track {track} has no instrument."));
}
