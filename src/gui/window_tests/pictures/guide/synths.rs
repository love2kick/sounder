//! The pictures of the synths with their handles, waveforms and live marks (phase 186).

use super::super::super::synth_times::drum_files;
use super::*;
use crate::controller::mods::ModOwner;
use crate::controller::{InstrumentChoice, NewTrack};

/// The size of the window: the panel shows without the browser.
const SIZE: (f32, f32) = (1160.0, 570.0);

pub(super) const PICTURES: &[Picture] = &[
    Picture::new(
        "guide-fm6-envelopes",
        Song::Empty,
        SIZE,
        1.5,
        View::Arrangement,
        |w| {
            let track = add_synth(w, sounder_fm6::ID);
            load_preset(w, Owner::Instrument(track), "Tine Piano");
            synth_ui::set_plugin_page(&w.ctx, track, 1);
            live(w, 0.3);
            view_area(w)
        },
    )
    .with(wide),
    Picture::new(
        "guide-synth-sketch",
        Song::Empty,
        SIZE,
        1.5,
        View::Arrangement,
        |w| {
            add_synth(w, sounder_sketch::ID);
            view_area(w)
        },
    )
    .with(wide),
    Picture::new(
        "guide-mono-steps",
        Song::Empty,
        SIZE,
        1.5,
        View::Arrangement,
        |w| {
            let track = add_synth(w, sounder_mono::ID);
            load_preset(w, Owner::Instrument(track), "Seq Acid Line");
            let hold = [(sounder_mono::index::SEQ_HOLD, 1.0)];
            let live_controller = controller_mut(w);
            live_controller.set_instrument_params(track, &hold).unwrap();
            live_controller.play();
            live(w, 0.8);
            view_area(w)
        },
    )
    .with(wide),
    Picture::new(
        "guide-workstation-zones",
        Song::Empty,
        SIZE,
        1.5,
        View::Arrangement,
        |w| {
            let track = add_synth(w, sounder_workstation::ID);
            add_zones(w, ModOwner::Track(track));
            live(w, 0.6);
            view_area(w)
        },
    )
    .with(wide),
];

/// Add a track with the synth `id` and open its devices as a tab.
fn add_synth(harness: &mut Window, id: &str) -> TrackId {
    let choice = InstrumentChoice::Plugin(id.to_owned());
    let track = controller_mut(harness).add_track(NewTrack::Midi(Some(choice)), None);
    let track = track.unwrap();
    let tab = ViewTab::Devices(ChannelTarget::Track(track));
    harness.state_mut().tabs.set_active(tab, false);
    live(harness, 0.3);
    track
}

/// Add four drum samples as zones side by side, two of them as velocity layers.
fn add_zones(harness: &mut Window, owner: ModOwner) {
    let live = controller_mut(harness);
    live.add_zone_files(owner, &drum_files()[..4], 36).unwrap();
    let mut map = live.zones(owner).unwrap();
    let places = [
        ((36, 47), (1, 127)),
        ((48, 59), (1, 127)),
        ((60, 90), (1, 80)),
        ((60, 90), (81, 127)),
    ];
    for (zone, (keys, velocities)) in map.zones.iter_mut().zip(places) {
        (zone.keys, zone.velocities, zone.root) = (keys, velocities, keys.0);
    }
    live.set_zones(owner, map).unwrap();
}
