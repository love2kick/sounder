use super::*;
use crate::gui::session::grid::{MIN_ROWS, row_count};

#[test]
fn hints_name_what_is_missing_and_tracks_get_free_rows() {
    let mut project = Project::default();
    assert!(
        empty_hint(&project)
            .unwrap()
            .starts_with("No tracks or scenes")
    );
    assert_eq!(no_scenes_hint(&project), None);
    assert_eq!(row_count(&project), 0);
    project.add_track("Drums");
    assert_eq!(empty_hint(&project), None);
    assert!(no_scenes_hint(&project).unwrap().starts_with("No scenes"));
    assert_eq!(row_count(&project), MIN_ROWS);
    project.add_scene("1");
    assert_eq!(no_scenes_hint(&project), None);
    assert_eq!(project.scenes().len(), 1, "free rows are no scenes");
}
