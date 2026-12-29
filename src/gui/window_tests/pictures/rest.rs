//! Pictures of the panels at rest, to compare two versions of the program.
//!
//! Nothing plays and each window gets a fixed number of frames, so two runs of the same code
//! give the same bytes. The pictures do not belong to the repository:
//! `scripts/docs-pictures.sh --rest <folder>` makes them, then `diff -rq` compares two folders.
//!
//! To add a panel, open its window with [`window`], bring it to its state with [`settle`] and
//! give it to [`Album::add`]: [`rest_pictures`] calls one function for each kind of panel.

use super::*;
use crate::controller::NewTrack;

mod synths;

/// The size of the windows in points: the widest panel fits.
const SIZE: Vec2 = Vec2::new(1200.0, 760.0);

/// The frames after a change: the animations end, and a layout with two passes is still.
const FRAMES: usize = 40;

/// The folder of the pictures and the choice of the names.
struct Album {
    folder: PathBuf,
    /// `all`, or parts of names with commas.
    wanted: String,
}

impl Album {
    /// Give the album of `SOUNDER_PICTURES_DIR` and `SOUNDER_PICTURES`, or `None` without them.
    fn from_env() -> Option<Self> {
        let folder = PathBuf::from(std::env::var_os(FOLDER)?);
        let wanted = std::env::var(WANTED).ok()?;
        std::fs::create_dir_all(&folder).unwrap();
        Some(Self { folder, wanted })
    }

    /// Tell if the album takes the pictures of `subject`, for example `delay`.
    fn wants(&self, subject: &str) -> bool {
        let mut parts = self.wanted.split(',');
        self.wanted == "all" || parts.any(|part| subject.contains(part.trim()))
    }

    /// Take the picture `name` of `area`. The pointer is outside.
    fn add(&self, harness: &mut Window, name: &str, area: Rect) {
        harness.input_mut().events.push(Event::PointerGone);
        settle(harness);
        pixels(harness, area).write(&self.folder, name);
    }
}

/// Make the pictures of all panels at rest.
#[test]
#[ignore = "writes pictures: run scripts/docs-pictures.sh --rest <folder>"]
fn rest_pictures() {
    let Some(album) = Album::from_env() else {
        println!("Run scripts/docs-pictures.sh --rest <folder>");
        return;
    };
    let racks = [DeviceKind::AudioRack, DeviceKind::MidiRack];
    let kinds = DeviceKind::ALL.into_iter().chain(DeviceKind::MIDI_EFFECTS);
    for kind in kinds.chain(racks) {
        device_pictures(&album, kind);
    }
    synths::synth_pictures(&album);
}

/// Open an empty project without an engine. The devices of the shown channel fill the window.
fn window() -> Window {
    window_of(SIZE)
}

/// Open an empty project like [`window`] with the size `size`.
fn window_of(size: Vec2) -> Window {
    let mut controller = offline_controller();
    controller.stop_autosave();
    let mut saved = Settings::default();
    whats_new_title().clone_into(&mut saved.whats_new_seen);
    saved.show_browser = false;
    let builder = Harness::builder().with_size(size).with_step_dt(1.0 / 30.0);
    let harness = build_window(builder, controller, saved, View::Session);
    crate::gui::fonts::add_symbol_font(&harness.ctx);
    harness.ctx.add_font_provider(system_fonts());
    harness
}

/// Run the window until its layout and its animations are still.
fn settle(harness: &mut Window) {
    frames(harness, FRAMES);
}

/// Take the pictures of a device with the default values and with the last factory preset.
fn device_pictures(album: &Album, kind: DeviceKind) {
    let subject = kind.name().to_lowercase().replace([' ', '-'], "_");
    if album.wants(&subject) {
        device_looks(album, kind, &format!("{subject}-default"), false);
        device_looks(album, kind, &format!("{subject}-preset"), true);
    }
}

/// Take the pictures of a device in the panel (folded and open) and in its large window.
fn device_looks(album: &Album, kind: DeviceKind, name: &str, with_preset: bool) {
    let mut harness = window();
    let live = controller_mut(&mut harness);
    let track = live.add_track(NewTrack::Midi(None), None).unwrap();
    let channel = ChannelTarget::Track(track);
    let choice = DeviceChoice::Builtin(kind);
    let id = live.insert_device(channel, None, &choice).unwrap();
    if with_preset {
        // Not the presets of the user: each computer has the same pictures.
        let presets = live.presets(Owner::Device(id));
        let Some(preset) = presets.iter().rfind(|preset| preset.factory) else {
            return;
        };
        live.load_preset(Owner::Device(id), &preset.path).unwrap();
    }
    harness.state_mut().devices.select_device(channel, id);
    let tab = ViewTab::Devices(channel);
    harness.state_mut().tabs.set_active(tab, false);
    for (look, folded) in [("folded", true), ("small", false)] {
        let this = sounder_model::CollapsedBox::Device(id);
        controller_mut(&mut harness).set_collapsed(this, folded);
        settle(&mut harness);
        let area = view_area(&harness);
        album.add(&mut harness, &format!("{name}-{look}"), area);
    }
    panel_window::open_device(&harness.ctx, id);
    settle(&mut harness);
    let large = egui::Id::unique(("large device view", id.0));
    let area = harness.ctx.memory(|memory| memory.area_rect(large));
    let area = area.expect("the large view is open");
    album.add(&mut harness, &format!("{name}-large"), area);
}
