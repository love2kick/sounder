//! The pictures of MDRC while it plays: its pages, its large window and its tab.

use super::*;
use crate::controller::{InstrumentChoice, NewTrack};

/// The size of the window: the panel is under the Session view, as in the first start.
const SIZE: (f32, f32) = (1400.0, 860.0);

/// The chord that sounds in the pictures of the page "Sound".
const CHORD: [u8; 3] = [45, 52, 60];

pub(super) const PICTURES: &[Picture] = &[
    Picture::new(
        "guide-mdrc-sound",
        Song::Empty,
        SIZE,
        1.5,
        View::Session,
        |w| sounding(w, 0, "Clay Bass", &CHORD[..1]),
    ),
    Picture::new(
        "guide-mdrc-tables",
        Song::Empty,
        SIZE,
        1.5,
        View::Session,
        page_with_tables,
    ),
    Picture::new(
        "guide-mdrc-light",
        Song::Empty,
        SIZE,
        1.5,
        View::Session,
        |w| sounding(w, 0, "Slow Kiln", &CHORD),
    )
    .with(|s| s.theme = Theme::Light),
    Picture::new(
        "guide-mdrc-large",
        Song::Empty,
        (1500.0, 960.0),
        1.5,
        View::Session,
        large,
    ),
    Picture::new(
        "guide-mdrc-tab",
        Song::Empty,
        (1900.0, 1000.0),
        1.0,
        View::Session,
        tab,
    ),
];

/// Show the large window of an MDRC that plays.
fn large(harness: &mut Window) -> Rect {
    sounding(harness, 0, "Spinning Dime", &[]);
    let track = play_tables(harness);
    click_exact(harness, "Large");
    live(harness, 0.3);
    let window = harness
        .ctx
        .memory(|m| m.area_rect(synth_window::window_id(track)));
    window.unwrap().expand(6.0)
}

/// Show an MDRC that plays in the tab of the devices.
fn tab(harness: &mut Window) -> Rect {
    sounding(harness, 0, "Clay Bass", &CHORD[..1]);
    click_exact(harness, "Open as a tab");
    live(harness, 0.3);
    harness.ctx.content_rect()
}

/// Frame tables for the pictures: all four do something.
const TABLES: &str = "frametables 1 wave:o7,s1,l2,r-:N,TP,P pitch:o7,s2,l1,r-:+12,+0,+4,+7 \
                      pulse:o7,s1,l0,r-:+60*24,-60*24 cutoff:s1,l-,r-:=1500,-30*25";

/// Show the page "Tables" of an MDRC that plays.
fn page_with_tables(harness: &mut Window) -> Rect {
    let area = sounding(harness, 1, "Spinning Dime", &[]);
    play_tables(harness);
    area
}

/// Give the MDRC of the device panel all four tables, and play a note.
fn play_tables(harness: &mut Window) -> TrackId {
    let Some(ChannelTarget::Track(track)) = harness.state().devices.channel() else {
        panic!("no track");
    };
    let controller = controller_mut(harness);
    let tables = sounder_mdrc::decode_frame_tables(TABLES);
    let owner = crate::controller::mods::ModOwner::Track(track);
    controller.set_frame_tables(owner, &tables).unwrap();
    controller.preview_note(track, CHORD[0], 110);
    live(harness, 0.3);
    track
}

/// Show page `page` of an MDRC with the factory preset `preset` that plays `keys`.
fn sounding(harness: &mut Window, page: usize, preset: &str, keys: &[u8]) -> Rect {
    let choice = InstrumentChoice::Plugin(sounder_mdrc::ID.to_owned());
    let track = controller_mut(harness).add_track(NewTrack::Midi(Some(choice)), None);
    let track = track.unwrap();
    load_preset(harness, Owner::Instrument(track), preset);
    let app = harness.state_mut();
    app.devices.show_channel(ChannelTarget::Track(track));
    app.show_detail(DetailTab::Devices);
    synth_ui::set_plugin_page(&harness.ctx, track, page);
    live(harness, 0.4);
    for key in keys {
        controller_mut(harness).preview_note(track, *key, 110);
    }
    live(harness, 0.3);
    harness.state().layout_rects.1
}
