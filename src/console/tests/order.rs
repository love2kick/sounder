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
    // The commands with a path in a list of words are strict, the others take a tab too.
    for name in ["sample", "addclip", "loadslot", "mod", "route", "patch"] {
        let unknown = format!("Unknown command `{name}`. Type `help` to see the commands.");
        assert_eq!(error(name), unknown);
        assert_eq!(error(&format!("{name}\t1 1 a.wav")), unknown);
    }
    assert_eq!(parse("load\ta.wav"), parse("load a.wav"));
    assert_eq!(parse("  save\t\"a b\" "), parse("save a b"));
    // `cand add` keeps the spaces of a key, and `cand` has no text for wrong arguments.
    assert!(parse("cand add sample:/a  b.wav").is_ok());
    assert!(error("cand  add 1").starts_with("Unknown command `cand`"));
    assert!(error("cand add").starts_with("Type `cand add <N>`"));
}
