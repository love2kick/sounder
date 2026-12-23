//! The window state: the size, the position, maximized and full screen.
//!
//! The main window and the browser window keep their state in the settings
//! ([`WindowState`]). A [`WindowWatch`] reads the state at each frame and
//! gives it for a save one second after the last change. The values are in
//! points at the interface size 100 %, so a change of the interface size does
//! not change the saved window.

use std::sync::{Arc, LazyLock};

use eframe::egui::{self, IconData, Pos2, Vec2, ViewportBuilder, ViewportCommand};

use crate::settings::WindowState;

/// The seconds without a change before the state is saved.
const SAVE_DELAY: f64 = 1.0;

/// The inner size of the main window when it is not maximized, in points.
pub const DEFAULT_SIZE: [f32; 2] = [1400.0, 860.0];

/// The smallest inner size of the main window, in points.
pub const MIN_SIZE: [f32; 2] = [640.0, 420.0];

/// The inner size of the browser window at its first open, in points.
pub const BROWSER_SIZE: [f32; 2] = [340.0, 720.0];

/// The ID of the program for the desktop: the Wayland app ID and the class of
/// the X11 windows. The desktop takes the name and the icon of a window from
/// the file `assets/linux/sounder.desktop`, which has the same name.
pub const APP_ID: &str = "sounder";

/// The icon of the windows. `scripts/make-icon.py` makes the file.
static ICON: LazyLock<Arc<IconData>> = LazyLock::new(|| {
    let png = include_bytes!("../../assets/icon/sounder-256.png");
    Arc::new(eframe::icon_data::from_png_bytes(png).unwrap_or_default())
});

/// The frame of a new window that asks for the saved maximized or full
/// screen state again. Some window managers do not use the state of a window
/// that is not on the screen yet.
const RESTORE_FRAME: u32 = 3;

/// The seconds after the first frame without a read of the state. The window
/// manager places the window in this time, and the first positions are wrong
/// (on X11 without the title bar), so a save would move the window at each start.
const SETTLE_SECONDS: f64 = 1.0;

/// The smallest saved side of a window in points: a smaller saved size is a
/// wrong value and the default size is used.
const MIN_SIDE: f32 = 100.0;

/// Give the builder of a window of the program with the icon and the app ID.
pub fn builder(title: &str) -> ViewportBuilder {
    ViewportBuilder::default()
        .with_title(title)
        .with_app_id(APP_ID)
        .with_icon(Arc::clone(&ICON))
}

/// Give the builder of the main window.
///
/// `env_size` (`SOUNDER_WINDOW_SIZE`) wins: the window has that size and is
/// not maximized. Without a saved state (the first start), the window opens
/// maximized.
pub fn main_builder(saved: Option<&WindowState>, env_size: Option<[f32; 2]>) -> ViewportBuilder {
    let builder = builder("Sounder")
        .with_min_inner_size(MIN_SIZE)
        .with_drag_and_drop(true);
    match (env_size, saved) {
        (Some(size), _) => builder.with_inner_size(size),
        (None, Some(state)) => restore(builder, state, DEFAULT_SIZE),
        (None, None) => builder.with_inner_size(DEFAULT_SIZE).with_maximized(true),
    }
}

/// Put a saved state into `builder`. A wrong saved size gives `default_size`.
pub fn restore(
    builder: ViewportBuilder,
    state: &WindowState,
    default_size: [f32; 2],
) -> ViewportBuilder {
    let size = if state.size.iter().all(|side| *side >= MIN_SIDE) {
        state.size
    } else {
        default_size
    };
    let builder = builder
        .with_inner_size(size)
        .with_maximized(state.maximized)
        .with_fullscreen(state.fullscreen);
    match state.position {
        Some(position) => builder.with_position(position),
        None => builder,
    }
}

/// Give `state` moved into a monitor of the size `monitor` (points): the
/// size is at most the monitor size, and the window is inside the monitor.
pub fn clamp_to_monitor(state: &WindowState, monitor: Vec2) -> WindowState {
    let size = Vec2::from(state.size).min(monitor);
    let position = state.position.map(|[x, y]| {
        let max = (monitor - size).max(Vec2::ZERO);
        [x.clamp(0.0, max.x), y.clamp(0.0, max.y)]
    });
    WindowState {
        size: size.into(),
        position,
        monitor: Some(monitor.into()),
        ..*state
    }
}

/// Tell if two monitor sizes differ by more than one point.
fn other_monitor(a: [f32; 2], b: [f32; 2]) -> bool {
    (a[0] - b[0]).abs() > 1.0 || (a[1] - b[1]).abs() > 1.0
}

/// Watch the state of one window and give it for a save.
#[derive(Debug, Default)]
pub struct WindowWatch {
    /// The saved state at the open of the window.
    opened: Option<WindowState>,
    /// The saved state at the open of the window, until it is checked
    /// against the monitor.
    start: Option<WindowState>,
    /// The state in the last frame.
    state: Option<WindowState>,
    /// The state that is in the settings.
    saved: Option<WindowState>,
    /// The time of the last change that is not saved.
    changed: Option<f64>,
    /// Tells if the watch reads and saves the state. `SOUNDER_WINDOW_SIZE` turns it off.
    enabled: bool,
    /// The frames of the window so far, up to [`RESTORE_FRAME`].
    frames: u32,
    /// The wanted start state: maximized, full screen.
    wanted: (bool, bool),
    /// The time of the first frame, or `None` before it.
    first_frame: Option<f64>,
}

impl WindowWatch {
    /// Make the watch of a window that opened with the saved state `saved`.
    /// Without a saved state, `maximized` tells if the window opens maximized.
    pub fn new(enabled: bool, saved: Option<WindowState>, maximized: bool) -> Self {
        let wanted = saved.map_or((maximized, false), |s| (s.maximized, s.fullscreen));
        Self {
            opened: saved,
            start: saved,
            state: saved,
            saved,
            changed: None,
            enabled,
            frames: 0,
            wanted,
            first_frame: None,
        }
    }

    /// The saved state at the open of the window, or `None`.
    pub fn opened(&self) -> Option<WindowState> {
        self.opened
    }

    /// Read the state of the viewport of `ctx` in this frame.
    ///
    /// The first [`SETTLE_SECONDS`] give no read. Then, at the first frame with a known monitor, a window that was saved on a
    /// monitor of another size moves into this monitor. Gives the state to
    /// save one second after the last change.
    pub fn update(&mut self, ctx: &egui::Context) -> Option<WindowState> {
        if !self.enabled {
            return None;
        }
        self.ask_start_state(ctx);
        let zoom = ctx.zoom_factor();
        let now = ctx.input(|input| input.time);
        let first = *self.first_frame.get_or_insert(now);
        if now - first < SETTLE_SECONDS {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(SETTLE_SECONDS));
            return None;
        }
        let state = ctx.input(|input| read(input, self.state, zoom))?;
        if let Some(monitor) = state.monitor {
            self.fit_start(ctx, monitor, zoom);
        }
        if self.state != Some(state) {
            self.state = Some(state);
            self.changed = Some(now);
        }
        let changed = self.changed?;
        if now - changed < SAVE_DELAY {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(SAVE_DELAY));
            return None;
        }
        self.changed = None;
        self.take_unsaved()
    }

    /// Give the state when it differs from the saved state, and keep it as saved.
    pub fn take_unsaved(&mut self) -> Option<WindowState> {
        let state = self.state.filter(|state| self.saved != Some(*state))?;
        self.saved = Some(state);
        Some(state)
    }

    /// Ask again for the maximized or full screen start state at
    /// [`RESTORE_FRAME`], if the window does not have it.
    fn ask_start_state(&mut self, ctx: &egui::Context) {
        if self.frames >= RESTORE_FRAME {
            return;
        }
        self.frames += 1;
        if self.frames < RESTORE_FRAME {
            ctx.request_repaint();
            return;
        }
        let (maximized, fullscreen) =
            ctx.input(|input| (input.viewport().maximized, input.viewport().fullscreen));
        if self.wanted.1 && fullscreen != Some(true) {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(true));
        } else if self.wanted.0 && maximized != Some(true) {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
        }
    }

    /// Move a start window that was saved on another monitor into `monitor`.
    fn fit_start(&mut self, ctx: &egui::Context, monitor: [f32; 2], zoom: f32) {
        let Some(start) = self.start.take() else {
            return;
        };
        if start.maximized
            || start.fullscreen
            || start
                .monitor
                .is_none_or(|saved| !other_monitor(saved, monitor))
        {
            return;
        }
        let fitted = clamp_to_monitor(&start, monitor.into());
        if fitted.size != start.size {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::from(fitted.size) / zoom));
        }
        if let Some(position) = fitted
            .position
            .filter(|_| fitted.position != start.position)
        {
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(Pos2::from(position) / zoom));
        }
    }
}

/// Read the window state from the input of a frame. `last` gives the normal
/// size and position while the window is maximized or full screen. Gives
/// `last` while the window is minimized.
fn read(input: &egui::InputState, last: Option<WindowState>, zoom: f32) -> Option<WindowState> {
    let info = input.viewport();
    if info.minimized == Some(true) {
        return last;
    }
    let mut state = last.unwrap_or_default();
    state.maximized = info.maximized.unwrap_or(false);
    state.fullscreen = info.fullscreen.unwrap_or(false);
    if let Some(monitor) = info.monitor_size {
        state.monitor = Some((monitor * zoom).into());
    }
    if !state.maximized && !state.fullscreen {
        state.size = (input.viewport_rect().size() * zoom).into();
        state.position = info
            .outer_rect
            .map(|rect| (rect.min.to_vec2() * zoom).into());
    }
    Some(state)
}

/// Turn the full screen of the window of `ctx` on or off.
pub fn toggle_fullscreen(ctx: &egui::Context) {
    let on = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
    ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!on));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(position: [f32; 2], size: [f32; 2]) -> WindowState {
        WindowState {
            position: Some(position),
            size,
            monitor: Some([2560.0, 1440.0]),
            ..WindowState::default()
        }
    }

    #[test]
    fn the_icon_is_a_dark_rounded_square_in_each_window() {
        let main = main_builder(None, None);
        let browser = builder("Sounder browser");
        let icon = main.icon.expect("the main window has an icon");
        assert!(Arc::ptr_eq(&icon, &browser.icon.unwrap()));
        assert_eq!((icon.width, icon.height), (256, 256));
        assert_eq!(icon.rgba.len(), 256 * 256 * 4);
        let pixel = |x: usize, y: usize| &icon.rgba[(y * 256 + x) * 4..][..4];
        assert_eq!(pixel(0, 0)[3], 0);
        assert_eq!(pixel(255, 255)[3], 0);
        assert_eq!(pixel(12, 128), [0x1B, 0x22, 0x30, 0xFF]);
        // The green clip in the middle.
        assert_eq!(pixel(128, 128), [0x5D, 0xBB, 0x63, 0xFF]);
        assert_eq!(main.app_id.as_deref(), Some(APP_ID));
        assert_eq!(browser.app_id.as_deref(), Some(APP_ID));
    }

    #[test]
    fn the_desktop_file_has_the_app_id() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/linux");
        let entry = std::fs::read_to_string(folder.join(format!("{APP_ID}.desktop"))).unwrap();
        let value = |key: &str| {
            let line = entry.lines().find_map(|line| line.strip_prefix(key));
            line.unwrap_or_else(|| panic!("no {key}"))
        };
        assert_eq!(value("StartupWMClass="), APP_ID);
        assert_eq!(value("Icon="), APP_ID);
        assert_eq!(value("Exec="), "sounder %f");
        let mime = std::fs::read_to_string(folder.join(format!("{APP_ID}.xml"))).unwrap();
        let mime_type = value("MimeType=").trim_end_matches(';');
        assert!(mime.contains(&format!("type=\"{mime_type}\"")));
        let glob = format!("pattern=\"*.{}\"", sounder_model::PROJECT_EXTENSION);
        assert!(mime.contains(&glob));
    }

    /// Each picture has the colors of the SVG file, and the icon files of
    /// Windows and macOS hold the same PNG files.
    #[test]
    fn the_icon_files_show_the_same_picture() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/icon");
        let read = |name: &str| std::fs::read(folder.join(name)).unwrap();
        let svg = String::from_utf8(read("sounder.svg")).unwrap();
        let fills = svg.split("fill=\"#").skip(1);
        let colors: Vec<_> = fills
            .map(|text| u32::from_str_radix(&text[..6], 16).unwrap())
            .collect();
        assert_eq!(colors.len(), 6);
        for size in [16, 24, 32, 48, 64, 128, 256, 512] {
            let png = read(&format!("sounder-{size}.png"));
            let icon = eframe::icon_data::from_png_bytes(&png).unwrap();
            assert_eq!((icon.width, icon.height), (size, size));
            for color in &colors {
                let pixel = (color << 8 | 0xFF).to_be_bytes();
                let mut pixels = icon.rgba.as_chunks::<4>().0.iter();
                assert!(pixels.any(|p| *p == pixel), "{color:06X} at {size}");
            }
            let holds = |name: &str| read(name).windows(png.len()).any(|part| part == png);
            assert_eq!(holds("sounder.ico"), [64, 256].contains(&size));
            assert_eq!(holds("sounder.icns"), size >= 32 && size != 48);
        }
    }

    #[test]
    fn clamp_moves_and_sizes_the_window_into_the_monitor() {
        let monitor = Vec2::new(1920.0, 1080.0);
        let inside = clamp_to_monitor(&state([100.0, 50.0], [1400.0, 860.0]), monitor);
        assert_eq!(inside.position, Some([100.0, 50.0]));
        assert_eq!(inside.size, [1400.0, 860.0]);
        let right = clamp_to_monitor(&state([2000.0, 900.0], [1400.0, 860.0]), monitor);
        assert_eq!(right.position, Some([520.0, 220.0]));
        let large = clamp_to_monitor(&state([-50.0, 10.0], [2500.0, 1400.0]), monitor);
        assert_eq!(large.size, [1920.0, 1080.0]);
        assert_eq!(large.position, Some([0.0, 0.0]));
        assert_eq!(large.monitor, Some([1920.0, 1080.0]));
        let wayland = WindowState {
            position: None,
            ..state([0.0, 0.0], [3000.0, 500.0])
        };
        assert_eq!(clamp_to_monitor(&wayland, monitor).position, None);
    }

    #[test]
    fn the_first_start_is_maximized_and_the_env_size_wins() {
        let first = main_builder(None, None);
        assert_eq!(first.maximized, Some(true));
        assert_eq!(first.inner_size, Some(Vec2::from(DEFAULT_SIZE)));
        let saved = state([10.0, 20.0], [1000.0, 700.0]);
        let restored = main_builder(Some(&saved), None);
        assert_eq!(restored.maximized, Some(false));
        assert_eq!(restored.fullscreen, Some(false));
        assert_eq!(restored.inner_size, Some(Vec2::new(1000.0, 700.0)));
        assert_eq!(restored.position, Some(Pos2::new(10.0, 20.0)));
        for saved in [None, Some(&saved)] {
            let env = main_builder(saved, Some([1920.0, 1080.0]));
            assert_eq!(env.maximized, None);
            assert_eq!(env.position, None);
            assert_eq!(env.inner_size, Some(Vec2::new(1920.0, 1080.0)));
        }
        let broken = WindowState::default();
        let builder = main_builder(Some(&broken), None);
        assert_eq!(builder.inner_size, Some(Vec2::from(DEFAULT_SIZE)));
    }
}
