use super::*;

#[test]
fn a_cell_shows_its_length_and_its_repeats() {
    let text = |bars, repeat, line| length_text(bars, 4, repeat, line, None);
    assert_eq!(text(4.0, ClipRepeat::Loop, 4.0), "4 bars");
    assert_eq!(text(1.0, ClipRepeat::Loop, 1.0), "1 bar");
    assert_eq!(text(2.0, ClipRepeat::Loop, 4.0), "2 bars ×2");
    assert_eq!(text(2.003, ClipRepeat::Loop, 4.0), "2 bars ×2");
    assert_eq!(text(3.0, ClipRepeat::Loop, 4.0), "3 bars ×1.3");
    assert_eq!(
        text(8.0, ClipRepeat::Loop, 4.0),
        "8 bars",
        "longer than its line"
    );
    assert_eq!(text(0.5, ClipRepeat::Loop, 1.0), "2 beats ×2");
    assert_eq!(text(0.25, ClipRepeat::Once, 4.0), "1 beat, once");
    assert_eq!(text(1.52, ClipRepeat::Once, 4.0), "1.5 bars, once");
    assert_eq!(text(0.01, ClipRepeat::Once, 4.0), "short, once");
    let step = |step| length_text(1.3, 4, ClipRepeat::Fill, 4.0, Some(step));
    assert_eq!(step(2.0), "1.3 bars ×2", "with silence between");
    let times = length_text(1.0, 4, ClipRepeat::Times(3), 4.0, Some(1.0));
    assert_eq!(times, "1 bar", "the button has the number");
}

#[test]
fn the_launch_hint_tells_what_a_click_does() {
    let hint = launch_hover;
    assert!(hint(LaunchMode::Toggle, SlotState::Playing).starts_with("Stop the clip"));
    assert!(hint(LaunchMode::Toggle, SlotState::Queued).starts_with("Cancel the launch"));
    assert!(hint(LaunchMode::Toggle, SlotState::Stopping).starts_with("Cancel the stop"));
    assert!(hint(LaunchMode::Trigger, SlotState::Playing).contains("again"));
    assert!(hint(LaunchMode::Toggle, SlotState::Stopped).starts_with("Launch the clip"));
}
