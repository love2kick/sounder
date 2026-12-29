//! Names that begin alike, names of two subjects and lines that keep their spaces.

use super::*;

/// Give the error text of a line.
fn error(line: &str) -> String {
    match parse(line) {
        Err(text) => text,
        other => panic!("{line}: {other:?}"),
    }
}

#[test]
fn names_that_begin_alike_are_different_commands() {
    // The first name takes the rest of the line as a path.
    let pairs = [
        ("load x 1 a.wav", "loadslot 1 1 a.wav"),
        ("save 1 a", "savekit 1 a"),
        ("save 1 a", "savetrack 1 a"),
        ("save a", "savetemplate a"),
        ("export 1:1 a.wav", "exportmidi 1:1 a.wav"),
        ("export a.wav", "exportsong a.wav"),
        ("export 1 a", "exportsyx 1 a"),
        ("sample 1 on", "samplewarp 1 on"),
    ];
    for (short, long) in pairs {
        let (short, long) = (parse(short).unwrap(), parse(long).unwrap());
        assert_ne!(short, long);
        assert!(short.is_some() && long.is_some());
    }
    for line in ["loadx a.wav", "savex a", "openx a", "exportx a", "refs on"] {
        assert!(error(line).starts_with("Unknown command"), "{line}");
    }
}

#[test]
fn a_note_is_a_text_or_a_key() {
    let text = |line: &str| parse(line).map(|command| format!("{command:?}"));
    for line in ["note 60 loud", "note 4 bars too long", "note 60 100 1 x"] {
        assert!(text(line).unwrap().contains("AddTextNote"), "{line}");
    }
    assert!(text("note 60 100").unwrap().contains("Note(60, 100)"));
    // A word that reads as a number is no text.
    assert_eq!(error("note nan"), "`nan` is not a correct number.");
    assert!(error("note 60 100 1").starts_with("Incorrect arguments for `note`"));
    assert!(error("note").starts_with("Incorrect arguments for `note`"));
    assert!(text("notes").unwrap().contains("TextNotes"));
    assert!(text("notes 1:1").unwrap().contains("Notes(Slot("));
    assert!(error("notes 1:1 2").starts_with("Incorrect arguments for `notes`"));
}

#[test]
fn a_command_that_takes_the_line_needs_one_space_after_its_name() {
    // Without arguments, the answer tells how to type the command (D201).
    let names = [
        "sample",
        "addclip",
        "loadslot",
        "mod",
        "wavetable",
        "route",
        "frametable",
        "synthfx",
        "patch",
    ];
    for name in names {
        let usage = error(name);
        assert!(usage.starts_with(&format!("Type `{name} <")), "{usage}");
        assert_eq!(error(&format!("{name} ")), usage);
    }
    for (tab, space) in [
        ("sample\t1 a  b.wav", "sample 1 a  b.wav"),
        ("addclip\t1 1 a.wav", "addclip 1 1 a.wav"),
        ("patch\t1 kinds", "patch 1 kinds"),
    ] {
        assert!(matches!(parse(tab), Ok(Some(_))), "{tab}");
        assert_eq!(parse(tab), parse(space));
    }
    assert_eq!(parse("load\ta.wav"), parse("load a.wav"));
    assert_eq!(parse("  save\t\"a b\" "), parse("save a b"));
    // `cand add` keeps the spaces of a key.
    assert!(parse("cand add sample:/a  b.wav").is_ok());
    assert!(error("cand  add 1").starts_with("Incorrect arguments for `cand`"));
    assert!(error("cand add").starts_with("Type `cand add <N>`"));
}

#[test]
fn each_command_has_one_subject_and_a_help_line() {
    let mut seen = std::collections::BTreeMap::new();
    for (subject, words) in ConsoleCommand::WORDS {
        for word in *words {
            seen.entry(*word).or_insert_with(Vec::new).push(*subject);
        }
    }
    let shared: Vec<_> = seen.iter().filter(|(_, list)| list.len() > 1).collect();
    // `note` and `notes` are texts of the project or the notes of the keys and the clips.
    assert_eq!(
        shared,
        [
            (&"note", &vec!["TextNotes", "Midi"]),
            (&"notes", &vec!["TextNotes", "Notes"])
        ]
    );
    let mut c = crate::controller::offline_controller();
    let help = parse("help").unwrap().unwrap();
    let (result, text) = crate::console_out::capture(|| help.run(&mut c));
    assert_eq!((result, text.trim_end()), (Ok(()), HELP));
    let help: std::collections::BTreeSet<&str> = HELP
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let hidden: Vec<_> = seen.keys().filter(|word| !help.contains(**word)).collect();
    // The help shows `quit`, and `del` only as a word of `marker`.
    assert_eq!(hidden, [&"exit"]);
    // Each help line starts with a command.
    for line in HELP
        .lines()
        .filter(|line| line.starts_with("  ") && !line.starts_with("   "))
    {
        let names = line.split_whitespace().next().unwrap();
        for word in names.split('|') {
            assert!(seen.contains_key(word), "{line}");
        }
    }
}
