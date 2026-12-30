//! The pictures of the documentation: `scripts/docs-pictures.sh` makes the files
//! in `docs/images` again.
//!
//! Each [`Picture`] is a short definition: a name, a song, a size and the steps
//! that bring the window to the state of the picture. The steps give the part of
//! the window that the picture shows. The window is the real window of the window
//! tests, a software renderer paints it, and the real engine plays into the null
//! device of ALSA. Thus no window opens and no sound plays.
//!
//! To add a picture, add a [`Picture`] to a list ([`features::PICTURES`]) and use the
//! file in a document: `tests/docs_images.rs` finds a file that no document uses.

mod agent;
mod features;
mod guide;
mod png_file;
mod rest;

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use egui_system_font_provider::SystemFontProvider;
use sounder_engine::DeviceKind;
use sounder_model::{ChannelTarget, DeviceId};
use sounder_plugin::{Owner, Scanner};

use super::*;
use crate::controller::DeviceChoice;
use crate::settings::Settings;

/// The window of a picture.
type Window = Harness<'static, SounderApp>;

/// The environment variable with the pictures to make: `all`, or parts of
/// their names with commas. `scripts/docs-pictures.sh` sets it.
const WANTED: &str = "SOUNDER_PICTURES";

/// The environment variable with another output folder than `docs/images`.
const FOLDER: &str = "SOUNDER_PICTURES_DIR";

/// The project of a picture.
#[derive(Clone, Copy, PartialEq)]
enum Song {
    /// An empty project.
    Empty,
    /// The demo project of the first start.
    Demo,
    /// "Neon Sakura Overdrive", 180 BPM, 22 channels.
    Neon,
    /// "Dead Signal", 140 BPM.
    #[expect(dead_code, reason = "for the pictures of the user guide")]
    Signal,
}

impl Song {
    /// The project file in the demo folder and the name for people, or `None`.
    fn file(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Empty => None,
            Self::Demo => Some((crate::demo::PROJECT_FILE, crate::demo::NAME)),
            Self::Neon => Some((
                "jcore/neon_sakura_overdrive.sounder",
                "Neon Sakura Overdrive",
            )),
            Self::Signal => Some(("tbm/tbm_v4.sounder", "Dead Signal")),
        }
    }
}

/// The definition of one picture.
struct Picture {
    /// The file name in `docs/images` without `.png`: `<area>-<name>`.
    name: &'static str,
    song: Song,
    /// The size of the window in points.
    size: (f32, f32),
    /// The pixels of a point.
    scale: f32,
    view: View,
    /// Change the settings before the window opens.
    settings: fn(&mut Settings),
    /// Tell if the pointer stays where the steps put it, for a drag or a hint.
    pointer: bool,
    /// Bring the window to its state and give the part that the picture shows.
    steps: fn(&mut Window) -> Rect,
}

impl Picture {
    /// Define a picture with the default settings.
    const fn new(
        name: &'static str,
        song: Song,
        size: (f32, f32),
        scale: f32,
        view: View,
        steps: fn(&mut Window) -> Rect,
    ) -> Self {
        Self {
            name,
            song,
            size,
            scale,
            view,
            settings: |_| {},
            pointer: false,
            steps,
        }
    }

    /// Change the settings of the window.
    const fn with(mut self, settings: fn(&mut Settings)) -> Self {
        self.settings = settings;
        self
    }

    /// Keep the pointer in the window: the picture shows a drag or a hint.
    const fn with_pointer(mut self) -> Self {
        self.pointer = true;
        self
    }

    /// Open the window, do the steps and take the picture.
    fn take(&self) -> Pixels {
        let mut harness = open(self);
        let area = (self.steps)(&mut harness);
        if self.pointer {
            shoot(&mut harness, area)
        } else {
            take(&mut harness, area)
        }
    }
}

/// Make the pictures that `SOUNDER_PICTURES` names. Without the variable it does
/// nothing: the script gives the test an empty home folder.
#[test]
#[ignore = "writes docs/images: run scripts/docs-pictures.sh"]
fn docs_pictures() {
    let Ok(wanted) = std::env::var(WANTED) else {
        println!("Run scripts/docs-pictures.sh");
        return;
    };
    crate::controller::register_builtin_synths();
    let source = Path::new(env!("CARGO_MANIFEST_DIR"));
    let folder = std::env::var_os(FOLDER).map_or_else(|| source.join("docs/images"), PathBuf::from);
    std::fs::create_dir_all(&folder).unwrap();
    let is_wanted =
        |name: &str| wanted == "all" || wanted.split(',').any(|part| name.contains(part.trim()));
    let mut failed = Vec::new();
    for picture in all().iter().filter(|p| is_wanted(p.name)) {
        match std::panic::catch_unwind(|| picture.take()) {
            Ok(pixels) => pixels.write(&folder, picture.name),
            Err(_) => failed.push(picture.name),
        }
    }
    if is_wanted("features-themes") {
        features::themes().write(&folder, "features-themes");
    }
    if agent::NAMES.iter().any(|name| is_wanted(name)) {
        agent::session(&folder);
    }
    assert!(failed.is_empty(), "no picture of {failed:?}");
}

/// All pictures with a definition.
fn all() -> Vec<&'static Picture> {
    features::PICTURES.iter().chain(guide::all()).collect()
}

/// Two pictures with one name overwrite each other.
#[test]
fn each_picture_has_its_own_name() {
    let pictures = all();
    let mut names: Vec<_> = pictures.iter().map(|p| p.name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), pictures.len());
}

/// Open the window of `picture` with its song. The engine runs on the null device.
fn open(picture: &Picture) -> Window {
    let mut controller = offline_controller();
    // The Sounder synths are plugins of the program: a scan without folders finds them.
    controller.set_plugin_scan_source(Vec::new(), Scanner::InProcess);
    controller.start_plugin_scan(false);
    while controller.plugin_scan_running() {
        controller.tick();
        std::thread::sleep(Duration::from_millis(5));
    }
    if let Some((file, name)) = picture.song.file() {
        let demo = crate::demo::find_dir().expect("the source tree has the demo");
        // A template has no file: nothing can save over the song.
        controller.open_template(&demo.join(file), name).unwrap();
    }
    controller.stop_autosave();
    controller.set_output_request(sounder_io::audio::OutputRequest {
        device_id: Some("alsa:null".into()),
        block_size: Some(1024),
        sample_rate: Some(48_000),
    });
    controller.start_audio().expect("the null device runs");
    let mut saved = Settings::default();
    whats_new_title().clone_into(&mut saved.whats_new_seen);
    (picture.settings)(&mut saved);
    let builder = Harness::builder()
        .with_size(Vec2::from(picture.size))
        .with_pixels_per_point(picture.scale)
        .with_step_dt(1.0 / 30.0);
    let mut harness = build_window(builder, controller, saved, picture.view);
    crate::gui::fonts::add_symbol_font(&harness.ctx);
    // `eframe` adds the fonts of the system.
    harness.ctx.add_font_provider(system_fonts());
    live(&mut harness, 0.5);
    harness
}

/// The fonts of the system. All windows share them: they take much memory.
fn system_fonts() -> Arc<SystemFontProvider> {
    static FONTS: OnceLock<Arc<SystemFontProvider>> = OnceLock::new();
    let fonts = FONTS.get_or_init(|| Arc::new(SystemFontProvider::new()));
    Arc::clone(fonts)
}

/// Run the window for `seconds` in real time: the engine plays with the clock.
fn live(harness: &mut Window, seconds: f32) {
    let start = Instant::now();
    while start.elapsed().as_secs_f32() < seconds {
        frames(harness, 1);
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Play the arrangement from `bar` for `seconds`. It plays on after that.
fn play_from(harness: &mut Window, bar: u64, seconds: f32) {
    let controller = controller_mut(harness);
    controller.locate_bar(bar);
    controller.play();
    live(harness, seconds);
}

/// Give the track with the name `name`.
fn track(harness: &Window, name: &str) -> TrackId {
    let tracks = controller(harness).project().tracks();
    let found = tracks.iter().find(|t| t.name == name);
    found.unwrap_or_else(|| panic!("no track {name}")).id
}

/// Select the track `name` as a click on its header does: it gets the computer keys.
fn select(harness: &mut Window, name: &str) -> TrackId {
    let id = track(harness, name);
    let app = harness.state_mut();
    let mut controller = app.controller.take().unwrap();
    app.select_with_keys(&mut controller, id);
    app.controller = Some(controller);
    app.devices.show_channel(ChannelTarget::Track(id));
    live(harness, 0.3);
    id
}

/// Open the devices of the track `name` as a tab and select the track.
fn open_devices(harness: &mut Window, name: &str) -> TrackId {
    let id = select(harness, name);
    let tab = ViewTab::Devices(ChannelTarget::Track(id));
    harness.state_mut().tabs.set_active(tab, false);
    live(harness, 0.3);
    id
}

/// Add an effect with the factory preset `preset` at the end of the chain of
/// `channel`, and give its ID.
fn add_effect(
    harness: &mut Window,
    channel: ChannelTarget,
    kind: DeviceKind,
    preset: &str,
) -> DeviceId {
    let choice = DeviceChoice::Builtin(kind);
    let id = controller_mut(harness).insert_device(channel, None, &choice);
    let id = id.unwrap();
    load_preset(harness, Owner::Device(id), preset);
    id
}

/// Load the factory preset `name` into a device or an instrument.
fn load_preset(harness: &mut Window, owner: Owner, name: &str) {
    let controller = controller_mut(harness);
    let presets = controller.presets(owner);
    let preset = presets.iter().find(|p| p.name == name);
    let preset = preset.unwrap_or_else(|| panic!("no preset {name}"));
    controller.load_preset(owner, &preset.path).unwrap();
}

/// Open the timeline clip `name` of the track `track_name` as a tab.
fn open_clip(harness: &mut Window, track_name: &str, name: &str) -> ClipRef {
    let id = select(harness, track_name);
    let model = controller(harness).project().track(id).unwrap();
    let clip = model.clips.iter().find(|c| c.name == name);
    let clip = clip.unwrap_or_else(|| panic!("no clip {name}")).id;
    let clip = ClipRef::Timeline(clip);
    let app = harness.state_mut();
    app.editor.open(clip);
    app.tabs.set_active(tabs::clip_tab(clip), false);
    live(harness, 0.3);
    clip
}

/// The full window.
fn full(harness: &Window) -> Rect {
    harness.ctx.content_rect()
}

/// The central view (Session, Arrangement, Mixer) or the active tab, without the
/// detail area under it.
fn view_area(harness: &Window) -> Rect {
    let (view, detail) = harness.state().layout_rects;
    view.with_max_y(view.bottom().min(detail.top()))
}

/// The part of `area` with texts, with a small border: it cuts empty room off.
fn content(harness: &Window, area: Rect) -> Rect {
    let texts = texts_in(harness, area).into_iter();
    let texts = texts.map(|(_, rect)| rect.intersect(area));
    let found = texts.reduce(Rect::union).unwrap_or(area);
    Rect::from_min_max(area.min, found.max + egui::vec2(16.0, 16.0)).intersect(area)
}

/// The open floating window with the title `title`.
fn window_area(harness: &Window, title: &str) -> Rect {
    let rect = harness.ctx.memory(|m| m.area_rect(window_id(title)));
    rect.unwrap_or_else(|| panic!("no window {title}"))
}

/// The pixels of a picture.
struct Pixels {
    width: usize,
    colors: Vec<[u8; 3]>,
}

impl Pixels {
    /// Put pictures of one height side by side, with `gap` black pixels between them.
    fn side_by_side(parts: &[Self], gap: usize) -> Self {
        let height = parts[0].colors.len() / parts[0].width;
        let mut colors = Vec::new();
        for y in 0..height {
            for (index, part) in parts.iter().enumerate() {
                colors.extend(std::iter::repeat_n([0; 3], if index > 0 { gap } else { 0 }));
                colors.extend(&part.colors[y * part.width..][..part.width]);
            }
        }
        Self {
            width: colors.len() / height,
            colors,
        }
    }

    /// Write the PNG file `name` into `folder` and print its size.
    fn write(&self, folder: &Path, name: &str) {
        let bytes = png_file::encode(self.width as u32, &self.colors);
        let height = self.colors.len() / self.width;
        std::fs::write(folder.join(format!("{name}.png")), &bytes).unwrap();
        let size = bytes.len().div_ceil(1024);
        println!("{name}.png: {} x {height}, {size} KB", self.width);
    }
}

/// Take the picture of `area`. The pointer is outside, so that no tooltip shows.
fn take(harness: &mut Window, area: Rect) -> Pixels {
    harness.input_mut().events.push(Event::PointerGone);
    shoot(harness, area)
}

/// Take the picture of `area` with the pointer where it is.
///
/// # Panics
///
/// Panics if the picture shows a private text (see [`private_text`]).
fn shoot(harness: &mut Window, area: Rect) -> Pixels {
    live(harness, 0.4);
    let area = area.intersect(full(harness));
    for (text, _) in texts_in(harness, area) {
        assert!(!private_text(&text), "a private text: {text:?}");
    }
    pixels(harness, area)
}

/// Paint the last frame and give the pixels of `area`.
fn pixels(harness: &mut Window, area: Rect) -> Pixels {
    let area = area.intersect(full(harness));
    let image = harness.render().expect("the renderer works");
    let scale = harness.ctx.pixels_per_point();
    let (width, height) = image.dimensions();
    let pixel = |point: f32, end: u32| ((point * scale).round() as u32).min(end);
    let columns = pixel(area.left(), width)..pixel(area.right(), width);
    let rows = pixel(area.top(), height)..pixel(area.bottom(), height);
    let places = rows.flat_map(|y| columns.clone().map(move |x| (x, y)));
    let colors = places.map(|(x, y)| {
        let [r, g, b, _] = image.get_pixel(x, y).0;
        [r, g, b]
    });
    Pixels {
        width: columns.len(),
        colors: colors.collect(),
    }
}

/// Tell if `text` shows a home folder, the source folder or the name of the
/// user: the pictures are public.
fn private_text(text: &str) -> bool {
    let user = std::env::var("USER").unwrap_or_default();
    let source = env!("CARGO_MANIFEST_DIR");
    ["/home/", "/Users/", "/tmp/", source]
        .iter()
        .any(|part| text.contains(part))
        || (!user.is_empty()
            && text
                .split(|c: char| !c.is_alphanumeric())
                .any(|w| w == user))
}

#[test]
fn a_path_in_the_home_folder_is_private() {
    assert!(private_text("Folder: /home/someone/Music"));
    assert!(private_text(concat!(env!("CARGO_MANIFEST_DIR"), "/demo")));
    assert!(!private_text("Neon Sakura Overdrive · Audio 48 kHz"));
}
