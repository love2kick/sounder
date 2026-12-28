use super::*;

fn version(text: &str) -> Version {
    Version::parse(text).unwrap_or_else(|| panic!("no version {text}"))
}

/// Give the answer of GitHub for a release with `tag` and more JSON fields.
fn answer(tag: &str, more: &str) -> String {
    format!(r#"{{"id": 1, "tag_name": "{tag}", "assets": [{{"size": 9}}]{more}}}"#)
}

#[test]
fn versions_compare_as_numbers() {
    let sorted = [
        "0.6.0", "0.6.1", "0.6.1.1", "0.6.1.12", "0.6.2", "0.6.9", "0.6.10", "0.10.0", "1.0.0",
    ];
    for pair in sorted.windows(2) {
        assert!(version(pair[0]) < version(pair[1]), "{pair:?}");
    }
    assert_eq!(version("0.6.2"), Version([0, 6, 2, 0]));
}

#[test]
fn only_a_plain_version_number_is_a_version() {
    for text in [
        "",
        "v",
        "1",
        "1.2",
        "1.2.3.4.5",
        "1.2.x",
        "1..2",
        "1.2.",
        "1.2.3-beta",
        "01.2.3",
        "1.2.3.0",
        "+1.2.3",
        " 1.2.3",
        "1.2.3/../..",
        "1.2.99999999999",
    ] {
        assert_eq!(Version::parse(text), None, "{text}");
    }
    assert_eq!(Version::of_tag("v0.6.1.1"), Some(version("0.6.1.1")));
    assert_eq!(Version::of_tag("0.6.1"), None, "a tag starts with v");
    assert_eq!(Version::of_tag("vv0.6.1"), None);
}

#[test]
fn the_program_has_a_version_and_the_page_comes_from_the_number() {
    assert!(env!("CARGO_PKG_VERSION").starts_with(&Version::current().to_string()));
    assert_eq!(
        version("0.6.1.1").page(),
        "https://github.com/love2kick/sounder/releases/tag/v0.6.1.1"
    );
}

#[test]
fn the_answer_gives_the_version_and_the_text() {
    let text = answer(
        "v0.6.10",
        r##", "body": "# New\r\n\r\n- One\u0007 [x](http://a)""##,
    );
    let release = Release::from_answer(&text).unwrap();
    assert_eq!(release.version, version("0.6.10"));
    assert_eq!(release.notes, "# New\n\n- One [x](http://a)");
    let empty = Release::from_answer(&answer("v0.7.0", r#", "body": null"#)).unwrap();
    assert_eq!(empty.notes, "");
}

#[test]
fn a_wrong_answer_is_an_error_in_plain_words() {
    for text in [
        String::new(),
        "<html>".into(),
        "[]".into(),
        r#"{"message": "Not Found"}"#.into(),
        answer("nightly", ""),
        answer("v1.2.3", r#", "draft": true"#),
        answer("v1.2.3", r#", "prerelease": true"#),
    ] {
        let error = Release::from_answer(&text).unwrap_err();
        assert!(error.contains("GitHub") && error.ends_with('.'), "{error}");
    }
}

#[test]
fn the_text_of_a_release_is_short_and_has_no_hidden_characters() {
    assert_eq!(
        plain_text(" a\u{202e}b\u{200b}\u{1b}[31m\tc\u{feff} \n"),
        "ab[31mc"
    );
    let long = plain_text(&"я".repeat(MAX_NOTES + 5));
    assert_eq!(long.chars().count(), MAX_NOTES + 1);
    assert!(long.ends_with('…'));
    assert_eq!(
        plain_text(&"я".repeat(MAX_NOTES)).chars().count(),
        MAX_NOTES
    );
}

#[test]
fn a_check_is_due_one_time_each_day_and_only_after_a_yes() {
    let mut choices = UpdateChoices::default();
    assert!(!choices.is_due(20_000), "no answer yet");
    choices.allowed = Some(false);
    assert!(!choices.is_due(20_000));
    choices.allowed = Some(true);
    assert!(choices.is_due(20_000));
    choices.last_day = 20_000;
    assert!(!choices.is_due(20_000));
    assert!(choices.is_due(20_001));
    // 2026-12-01.
    assert!(today() >= 20_788);
}
