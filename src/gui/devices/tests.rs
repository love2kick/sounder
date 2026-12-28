use sounder_model::Project;

use super::channels::{channel_name, channels};
use super::*;

#[test]
fn channel_list_has_tracks_returns_and_master() {
    let mut project = Project::new();
    let track = project.add_track("Drums");
    let ret = project.add_return("FX");
    assert_eq!(
        channels(&project),
        [
            ChannelTarget::Track(track),
            ChannelTarget::Return(ret),
            ChannelTarget::Master
        ]
    );
    assert_eq!(
        channel_name(&project, ChannelTarget::Track(track)),
        "1 Drums"
    );
    assert_eq!(
        channel_name(&project, ChannelTarget::Return(ret)),
        "FX (return)"
    );
    assert_eq!(channel_name(&project, ChannelTarget::Master), "Master");
}
