use std::path::PathBuf;

use sounder_engine::{DeviceKind, ReturnId};
use sounder_plugin::Owner;

use super::*;
use crate::controller::DeviceChoice;

#[test]
fn double_click_goes_to_hot_swap_then_channel_then_track() {
    let eq = BrowserItem::Effect(DeviceChoice::Builtin(DeviceKind::Eq));
    let sample = BrowserItem::Sample(PathBuf::from("a.wav"));
    let track = TrackId(3);
    let fx = ChannelTarget::Return(ReturnId(1));
    let swap = Place::Replace(Owner::Instrument(track));
    assert_eq!(default_place(&eq, Some(swap), Some(track), Some(fx)), swap);
    assert_eq!(
        default_place(&eq, None, Some(track), Some(fx)),
        Place::Chain(fx, None)
    );
    assert_eq!(
        default_place(&sample, None, Some(track), Some(fx)),
        Place::Track(track)
    );
    assert_eq!(default_place(&sample, None, None, None), Place::NewTrack);
    assert_eq!(default_place(&eq, None, None, None), Place::NewTrack);
    let synth = BrowserItem::Instrument(crate::controller::InstrumentChoice::Builtin(
        sounder_model::InstrumentKind::Synth2,
    ));
    assert_eq!(
        default_place(&synth, None, Some(track), Some(fx)),
        Place::NewTrack
    );
    assert_eq!(default_place(&synth, Some(swap), Some(track), None), swap);
}
