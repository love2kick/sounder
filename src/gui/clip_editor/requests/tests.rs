use super::*;
use sounder_engine::TrackId;

#[test]
fn palette_commands_set_the_editor_state() {
    let mut state = ClipEditorUi::default();
    assert_eq!(state.tool(), None);
    state.run(EditorCommand::Draw);
    // Without a clip, no tool shows.
    assert_eq!(state.tool(), None);
    state.open(ClipRef::Slot(TrackId(1), 0));
    assert_eq!(state.tool(), Some("Draw"));
    state.run(EditorCommand::StepInput);
    assert_eq!(state.tool(), Some("Step input"));
    state.run(EditorCommand::Generate);
    assert!(state.generate.open);
    state.run(EditorCommand::QuantizeSettings);
    assert!(state.quantize.window);
    state.run(EditorCommand::Quantize);
    assert!(state.quantize.request);
    assert_eq!(state.clip(), Some(ClipRef::Slot(TrackId(1), 0)));
}
