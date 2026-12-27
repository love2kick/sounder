//! The application of the window: its state ([`SounderApp`]) and the steps of a frame.
//!
//! The parts of the application are in `app/`: each one has the functions of [`SounderApp`]
//! for one subject.

mod changes;
mod choosers;
mod dialogs;
mod edit_keys;
mod edits;
mod file_drop;
mod file_flow;
mod main_menus;
mod meters;
mod playing;
mod saved;
mod selection;
mod shortcut_keys;
mod startup;
mod status_bar;
mod tabs_view;
#[cfg(test)]
mod tests;
mod toasts;
mod windows;

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use dialogs::DialogResult;
use edit_keys::{clipboard_events_to_keys, mapped_keys, tab_keys_id};
use eframe::egui::{self, Align, Key, Layout, Ui};
use file_drop::{drag_name, drop_overlay};
use main_menus::{edit_menu, view_menu};
use meters::{frame_time, next_frame_delay};
use playing::{capture_text, play_state, silent_play_hint};
use selection::track_ids;
use sounder_engine::{ChannelTarget, DeviceId, TrackId};
use sounder_ui::wheel;
use startup::{large_from_env, window_from_env};
use tabs_view::{recent_buttons, view_name};
use toasts::StatusNote;
use windows::{MakeSong, RenameTarget};

use crate::browser::BrowserItem;
use crate::candidates::Candidates;
use crate::controller::{
    ArrangePlace, ClipRef, Controller, GridPart, Notice, NoticeKind, Place, TrySound,
};
use crate::gui::actions::{Action, EditAction};
use crate::gui::arrangement::ArrangementUi;
use crate::gui::clip_editor::ClipEditorUi;
use crate::gui::file::{FileRequest, FileUi};
use crate::gui::keyboard::{ComputerKeyboard, KeyNote};
use crate::gui::midi::MidiPorts;
use crate::gui::mixer::{MeterDisplay, MixerUi};
use crate::gui::session::SessionUi;
use crate::gui::settings::SettingsUi;
use crate::gui::{
    actions, again, agents, arrangement, automation_chooser, browser, clip_editor, detail, devices,
    dnd, drums, engine_load, eq_panel, file, frame_stats, help, history_picture, info, instrument,
    large_view, line_light, messages, midi, mixer, monitor, notes, palette, patch_editor,
    patch_samples, patch_window, plugin_params, scope_choice, screenshot, session, settings,
    shortcuts, sound_chooser, source_rail, synth_header, synth_panel, synth_ui, tabs, tools,
    track_name, transport, ui_driver, wake_watch, wave_editor, window_state, zones_page,
};
use crate::project_views::ProjectViews;
use crate::settings::{DetailTab, LightMode, SpaceStart, ViewTab};
pub(super) use dialogs::DialogTarget;
pub(super) use edit_keys::{hold_tab_keys, key_events};
pub(super) use selection::first_clip;
pub(super) use startup::window_size_from_env;
pub(super) use status_bar::status_spinner;
pub(super) use tabs_view::View;
pub(super) use toasts::{Toast, ToastUndo};
pub(super) use windows::whats_new_title;
#[cfg(test)]
pub(super) use windows::{WHATS_NEW, WHATS_NEW_SHORT, window_id};

/// The default width of the browser in points.
const BROWSER_WIDTH: f32 = 260.0;

/// The smallest width of the browser in points.
const MIN_BROWSER_WIDTH: f32 = 180.0;

/// The largest height of the device panel as a part of the window height.
pub(super) const MAX_PANEL_PART: f32 = 0.8;

/// The state of the window.
pub(super) struct SounderApp {
    /// The controller. `None` after the window closed.
    pub(super) controller: Option<Controller>,
    /// The key presses of an Edit menu item for the next frame: the place
    /// that has the edit keys handles them as if the user pressed them.
    pub(super) menu_keys: Vec<egui::Event>,
    /// The floating window that Escape closes, or `None`.
    window_focus: Option<&'static str>,
    /// The floating windows that were open in the last frame.
    open_windows: Vec<&'static str>,
    /// Tells if Ctrl+C or Ctrl+X came in this frame: the frame then puts a
    /// text on the system clipboard, so the next Ctrl+V comes as a key.
    copy_key: bool,
    meters: MeterDisplay,
    /// The warning about the engine load and its popup.
    pub(super) engine_load: engine_load::EngineLoadUi,
    /// The limiter gain that the display shows.
    limiter_gain: f32,
    last_frame: Instant,
    /// The start of the window: the zero of the time of `light`.
    start: Instant,
    /// The lines that move with the music.
    light: line_light::LightShow,
    /// All messages for the user, grouped, the newest last.
    log: messages::Log,
    show_log: bool,
    /// The last console line of the palette with a printed answer, and the answer.
    console_answer: Option<(String, String)>,
    /// The result of an open file dialog.
    dialog: Option<Receiver<DialogResult>>,
    /// The last main view. It shows when no clip, device or agent tab is active.
    pub(super) view: View,
    /// The tabs of the view tab bar.
    pub(super) tabs: tabs::Tabs,
    /// The project loads of the controller when the clip and device tabs
    /// opened: a new project closes them.
    project_loads: u64,
    /// The saved views of the projects.
    pub(super) views: ProjectViews,
    /// The file of the open project whose view the window shows, or `None`.
    pub(super) view_path: Option<PathBuf>,
    /// Tells if the input of this frame comes from the window tools of an
    /// agent: a tab that opens gets the agent mark.
    agent_input: bool,
    pub(super) session: SessionUi,
    pub(super) arrangement: ArrangementUi,
    pub(super) editor: ClipEditorUi,
    pub(super) keyboard: ComputerKeyboard,
    pub(super) show_midi: bool,
    midi_ports: MidiPorts,
    /// The device panel: its channel and the selected device.
    pub(super) devices: devices::DevicePanelUi,
    /// The part of the detail area with the clip editor in the last frame, or
    /// `None` if the editor did not show.
    pub(super) editor_rect: Option<egui::Rect>,
    /// The area of the view (Session, Arrangement, Mixer) and of the detail
    /// area in the last frame, for the window tests.
    #[cfg(test)]
    pub(super) layout_rects: (egui::Rect, egui::Rect),
    /// What the window does at the start for the live checks (`SOUNDER_CLIP`, `SOUNDER_PLAY`).
    startup: Option<screenshot::Startup>,
    /// The track that a click on its header selected: the target of the Delete key.
    pub(super) selected_track: Option<TrackId>,
    /// The return track or the master that a click in the mixer selected. Then no
    /// track is selected: Delete removes nothing.
    pub(super) selected_bus: Option<ChannelTarget>,
    /// The tracks of the last frame. A track that comes new selects itself.
    pub(super) known_tracks: Vec<TrackId>,
    /// The mouse work on the detail area and its state in the last frame.
    pub(super) detail: detail::DetailUi,
    /// The state of the mixer.
    pub(super) mixer: MixerUi,
    /// The track or scene that the rename window changes, and the new name.
    rename: Option<(RenameTarget, String)>,
    /// The question of "Make song" with the chosen place, if it is open.
    pub(super) make_song: Option<MakeSong>,
    /// The tags of the preset that the save window saves, separated by commas.
    preset_tags: String,
    pub(super) file: FileUi,
    /// The project file that the system asked to open (see [`open_event`]).
    pub(super) system_file: Option<PathBuf>,
    pub(super) settings: SettingsUi,
    pub(super) help: help::HelpUi,
    pub(super) palette: palette::PaletteUi,
    /// The window "Add automation".
    pub(super) automation: automation_chooser::AutomationChooser,
    /// The window "Add instrument".
    pub(super) sounds: sound_chooser::SoundChooser,
    /// The new tracks of this window with the track that was selected before.
    /// An undo selects it again.
    added: Vec<(TrackId, Option<TrackId>)>,
    /// The choice of `SOUNDER_ADD_INSTRUMENT` until the views have a frame.
    sound_start: Option<String>,
    /// `SOUNDER_AUTOMATION` until the headers of the Arrangement show (see
    /// [`Self::start_automation`]).
    automation_start: Option<String>,
    /// The device whose large view `SOUNDER_WINDOWS=large:<device>` opens at the start.
    large_start: Option<DeviceId>,
    /// Tells if the "What's new" window is open.
    pub(super) show_whats_new: bool,
    /// Tells if the "What's new" window shows all lines, not only the first ones.
    whats_new_all: bool,
    /// Tells if the window of the MIDI connections and key mappings is open.
    show_mappings: bool,
    /// Tells if the undo history window is open.
    pub(super) show_history: bool,
    /// The notes: the button, the field and the window.
    pub(super) notes: notes::NotesUi,
    /// "Dim", "Mono", "Ref" and the window "Reference".
    pub(super) monitor: monitor::MonitorUi,
    /// The short message at the bottom right or next to the widget of the action.
    pub(super) toast: Option<Toast>,
    /// The message that waits for the end of a toast with `hold`.
    next_toast: Option<Toast>,
    /// The widget that got the last click and the time of the click.
    pub(super) last_click: Option<(egui::Rect, f64)>,
    /// The red frame around the widget of an error and the time when it goes.
    flash: Option<(egui::Rect, f64)>,
    /// The text at the end of the status bar for some seconds.
    pub(super) status_note: Option<StatusNote>,
    /// The last command, for F4.
    pub(super) again: again::Again,
    /// The text of the info view: from a control in the last frame, or `None`.
    pub(super) info_text: Option<String>,
    /// The part of the window under the pointer in the last frame.
    info_area: Option<info::Area>,
    /// The browser panel.
    pub(super) browser: browser::BrowserUi,
    /// The screenshot that `SOUNDER_SCREENSHOT` asks for, or `None`.
    screenshot: Option<screenshot::Screenshot>,
    /// The frame time log that `SOUNDER_FRAME_STATS` asks for, or `None`.
    frame_stats: Option<frame_stats::FrameStats>,
    /// The frame rate and the UI time for the info view.
    frame_meter: frame_stats::FrameMeter,
    /// The time of the Sounder code of the last frame: eframe gives the full
    /// CPU time of a frame one frame later.
    pub(super) last_ui: Duration,
    /// The MCP server for AI agents and its log.
    pub(super) agents: agents::AgentsUi,
    /// The window with all parameters of a plugin.
    pub(super) plugin_params: plugin_params::PluginParamsUi,
    /// The wavetable editor window of Synth v2.
    pub(super) wave_editor: wave_editor::WaveEditorUi,
    /// The thread that wakes the window for the news of the engine, or
    /// `None` before the first frame.
    wake_watch: Option<wake_watch::WakeWatch>,
    /// The state of the main window for the settings.
    window_watch: window_state::WindowWatch,
    /// The state of the browser window for the settings, or `None` while it is closed.
    browser_watch: Option<window_state::WindowWatch>,
}

impl SounderApp {
    pub(super) fn new(mut controller: Controller, mut settings: SettingsUi) -> Self {
        *controller.candidates_mut() = Candidates::new(settings.saved().candidates.clone());
        controller.set_monitor_choices(settings.saved().monitor_choices());
        // The very first start (no title seen yet) shows no list of changes:
        // the demo and the info line are the welcome.
        let seen = &settings.saved().whats_new_seen;
        let show_whats_new = window_from_env("whats_new")
            || (!seen.is_empty()
                && *seen != whats_new_title()
                && std::env::var_os("SOUNDER_SCREENSHOT").is_none());
        let mut agents = agents::AgentsUi::new(settings.saved());
        agents.show_panel = window_from_env("agent");
        settings.open |= window_from_env("settings");
        for tab in settings::Tab::ALL {
            if window_from_env(&format!("settings:{}", tab.label().to_lowercase())) {
                settings.open = true;
                settings.tab = tab;
            }
        }
        let saved = settings.saved();
        let same_project = saved.view_tabs_project.as_deref() == controller.project_path();
        let tabs = tabs::Tabs::new(&saved.view_tabs, same_project);
        let window_watch =
            window_state::WindowWatch::new(window_size_from_env().is_none(), saved.window, true);
        let mixer = MixerUi::new(saved);
        let browser = browser::BrowserUi::new(saved);
        let mut session = SessionUi::default();
        session.recent_projects = recent_buttons();
        session.mixer_row = saved.session_mixer_row;
        let mut app = Self {
            project_loads: controller.project_loads(),
            views: ProjectViews::new(),
            view_path: controller.project_path().map(Path::to_path_buf),
            controller: Some(controller),
            meters: MeterDisplay::new(),
            engine_load: engine_load::EngineLoadUi::default(),
            limiter_gain: 1.0,
            last_frame: Instant::now(),
            start: Instant::now(),
            light: line_light::LightShow::default(),
            log: messages::Log::default(),
            show_log: window_from_env("messages"),
            console_answer: None,
            dialog: None,
            view: View::from_env(),
            tabs,
            agent_input: false,
            session,
            arrangement: ArrangementUi::default(),
            editor: ClipEditorUi::default(),
            keyboard: ComputerKeyboard::default(),
            show_midi: false,
            midi_ports: MidiPorts::default(),
            devices: devices::DevicePanelUi::default(),
            editor_rect: None,
            #[cfg(test)]
            layout_rects: (egui::Rect::NOTHING, egui::Rect::NOTHING),
            menu_keys: Vec::new(),
            window_focus: None,
            open_windows: Vec::new(),
            copy_key: false,
            startup: screenshot::Startup::from_env(),
            selected_track: None,
            selected_bus: None,
            known_tracks: Vec::new(),
            detail: detail::DetailUi::default(),
            mixer,
            rename: None,
            make_song: None,
            preset_tags: String::new(),
            file: FileUi::default(),
            system_file: None,
            settings,
            help: help::HelpUi::with_open(window_from_env("help")),
            palette: palette::PaletteUi::from_env(window_from_env("palette")),
            automation: automation_chooser::AutomationChooser::default(),
            sounds: sound_chooser::SoundChooser::default(),
            added: Vec::new(),
            sound_start: std::env::var("SOUNDER_ADD_INSTRUMENT").ok(),
            automation_start: std::env::var("SOUNDER_AUTOMATION").ok(),
            large_start: large_from_env(),
            show_whats_new,
            whats_new_all: false,
            show_mappings: window_from_env("mappings"),
            show_history: window_from_env("history"),
            notes: notes::NotesUi::with_open(window_from_env("notes")),
            monitor: monitor::MonitorUi::with_open(window_from_env("reference")),
            toast: None,
            next_toast: None,
            last_click: None,
            flash: None,
            status_note: None,
            again: again::Again::default(),
            info_text: None,
            info_area: None,
            browser,
            screenshot: screenshot::Screenshot::from_env(),
            frame_stats: frame_stats::FrameStats::from_env(),
            frame_meter: frame_stats::FrameMeter::default(),
            last_ui: Duration::ZERO,
            agents,
            plugin_params: plugin_params::PluginParamsUi::default(),
            wave_editor: wave_editor::WaveEditorUi::default(),
            wake_watch: None,
            window_watch,
            browser_watch: None,
        };
        if let Some(mut controller) = app.controller.take() {
            app.restore_project_view(&mut controller);
            app.controller = Some(controller);
        }
        app
    }
}

impl eframe::App for SounderApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if !ctx.egui_wants_keyboard_input() {
            clipboard_events_to_keys(&mut raw_input.events);
        }
        raw_input.events.append(&mut self.menu_keys);
        hold_tab_keys(ctx, &mut raw_input.events);
        self.copy_key |= raw_input.events.iter().any(|event| {
            matches!(event, egui::Event::Key { key: Key::C | Key::X, pressed: true, modifiers, .. }
                if modifiers.command)
        });
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // The Tab keys come back after egui moved the focus (see `hold_tab_keys`).
        if let Some(mut keys) =
            ctx.data_mut(|data| data.remove_temp::<Vec<egui::Event>>(tab_keys_id()))
        {
            ctx.input_mut(|input| input.events.append(&mut keys));
        }
        wheel::watch(&ctx, self.settings.saved().wheel_knobs);
        self.notes.take_field_keys(&ctx);
        self.automation.take_keys(&ctx);
        self.sounds.take_keys(&ctx);
        track_name::take_escape(&ctx);
        let Some(mut controller) = self.controller.take() else {
            return;
        };

        let now = Instant::now();
        let seconds = now.duration_since(self.last_frame).as_secs_f32().min(0.5);
        self.last_frame = now;

        if !controller.has_surface_waker() {
            let waker = ctx.clone();
            controller.set_surface_waker(std::sync::Arc::new(move || waker.request_repaint()));
        }
        if self.wake_watch.is_none() {
            self.wake_watch = wake_watch::WakeWatch::start(ctx.clone(), controller.wake());
        }
        controller.note_selected_track(self.selected_track);
        controller.tick();
        for notice in controller.take_notices() {
            self.add_notice(notice);
        }
        self.agents.sync(&ctx, self.settings.saved());
        let polled = self.agents.poll(&ctx, &mut controller);
        for notice in polled.notices {
            self.add_notice(notice);
        }
        // The input of the window tools comes in the input hook of this frame.
        self.agent_input = ui_driver::busy(&ctx);
        if let Some(view) = polled.view {
            self.agent_input = true;
            self.activate_tab(&controller, view.tab());
        }
        let loaded = controller.project_loads() != self.project_loads;
        if loaded {
            self.save_project_view();
        }
        self.sync_tabs(&controller);
        self.follow_project_view(&mut controller, loaded);
        // A jump of the song moves the start marker: Space starts there.
        if let Some(position) = controller.take_located() {
            self.arrangement.set_start_marker(position);
        }
        let pauses = self.settings.saved().space_starts_at == SpaceStart::PlayPosition;
        self.arrangement.follow_song(&controller, pauses);
        let (playing, marker) = (
            controller.settings().playing,
            self.arrangement.start_marker(),
        );
        self.notes.follow_marker(playing, marker);
        if loaded {
            self.added.clear();
            track_name::close(&ctx);
            self.notes.new_project();
            self.again.new_project();
            // An "Undo" must not put the notes of the old project into this one.
            for toast in [&mut self.toast, &mut self.next_toast] {
                toast.take_if(|t| matches!(t.undo, Some(ToastUndo::Notes(_))));
            }
        }
        self.follow_new_tracks(&mut controller);
        // The window tools act like the mouse: an agent must not change the
        // settings, for example the folders that agents can use.
        if self.settings.open && ui_driver::busy(&ctx) {
            self.settings.open = false;
            self.add_notice(Notice {
                kind: NoticeKind::Error,
                text: "Agents cannot use the Settings window. Change the settings yourself.".into(),
            });
        }
        if let Some(&(track, scene)) = controller.take_recorded_slots().last()
            && self.settings.saved().open_recorded_clip
        {
            self.editor.open(ClipRef::Slot(track, scene));
            self.show_detail(DetailTab::Clip);
        }
        self.update_meters(&mut controller, seconds);
        let counts_in = self.move_lines(&ctx, &controller);
        self.escape_closes_window(&ctx);
        if let Some(state) = self.window_watch.update(&ctx) {
            self.update_settings(move |s| s.window = Some(state));
        }
        if self.browser.save_due(&ctx, self.settings.saved()) {
            self.save_browser();
        }
        self.keep_candidates(&controller);
        self.keep_monitor_choices(&controller);

        self.watch_close_and_title(&ctx, &mut controller);
        // A removed track (also by undo) is not selected.
        self.selected_track = self
            .selected_track
            .filter(|id| controller.project().track(*id).is_some());
        self.selected_bus = self
            .selected_bus
            .filter(|target| controller.project().channel(*target).is_some());
        let mut actions = Vec::new();
        if let Some(track) = controller.take_surface_select() {
            actions.push(Action::SelectTrack(track));
        }
        if let Some(result) = self.poll_file_dialog() {
            self.dialog_done(&ctx, &mut controller, result, &mut actions);
        }
        let mut file_request = self.system_file.take().map(FileRequest::OpenPath);
        let (mut dropped, drop_position) = ctx.input(|input| {
            let files: Vec<PathBuf> = input
                .raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_owned())
                .collect();
            (files, input.pointer.latest_pos())
        });
        // An idea comes at any time, also while another text field has the keys.
        if ctx.egui_wants_keyboard_input()
            && ctx.input_mut(|i| i.consume_shortcut(&shortcuts::PARK_NOTE))
        {
            self.notes.park(&ctx, self.work_place(&controller));
        }
        if !ctx.egui_wants_keyboard_input() {
            if self.window_focus == Some(notes::TITLE) {
                // Before the shortcuts: Space sets a note to done and starts no song.
                self.notes.take_window_keys(&ctx, &controller, &mut actions);
            }
            if self.window_focus == Some(monitor::TITLE) {
                self.monitor
                    .take_window_keys(&ctx, &controller, &mut actions);
            }
            patch_editor::hold_keys(&ctx);
            // Mapped keys and a waiting key mapping get the keys before the
            // shortcuts and the piano.
            for key in mapped_keys(&ctx, &controller) {
                actions.push(Action::PressKey(key));
            }
            // The clip editor with the keys takes Tab and Shift+Tab before the
            // views, and the browser list takes Space for its preview.
            let own: &[_] = if self.editor.takes_keys() {
                &clip_editor::OWN_KEYS
            } else if self.browser.takes_keys() && !self.settings.saved().browser_window {
                &browser::OWN_KEYS
            } else {
                &[]
            };
            for shortcut in ctx.input_mut(|input| shortcuts::pressed(input, own)) {
                self.shortcut(&ctx, shortcut, &controller, &mut actions, &mut file_request);
            }
            if ctx.input(|input| input.key_pressed(Key::Escape))
                && (controller.learn_waiting().is_some()
                    || controller.key_learn_waiting().is_some())
            {
                actions.push(Action::CancelLearn);
            }
        }
        if controller.modulation_mapping().is_some()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            actions.push(Action::ModulationMap(None));
        }
        // The computer keyboard: notes for the keys track and the armed tracks. A text field gets
        // the keys first. Without the keys, the held notes end.
        let in_scale = self.settings.saved().keys_in_scale && !controller.keys_play_pads();
        self.keyboard.scale = controller.keys_scale().ok().filter(|_| in_scale);
        let focused = ctx.input(|input| input.focused);
        let notes = if let Some(keys) = self.sounds.note_keys().filter(|_| focused) {
            // The person plays the sound that the window "Add instrument" tries.
            self.keyboard.handle(keys)
        } else if !focused || !self.keyboard.enabled || ctx.egui_wants_keyboard_input() {
            self.keyboard.release_all()
        } else {
            let events = ctx.input(|input| input.events.clone());
            self.keyboard.handle(&events)
        };
        actions.extend(notes.into_iter().map(|note| match note {
            KeyNote::On(pitch, velocity) => Action::NoteOn(pitch, velocity),
            KeyNote::Off(pitch) => Action::NoteOff(pitch),
        }));
        // The piano strip of the instrument box shows the octave and the held keys.
        let keys_state = instrument::KeysState {
            octave: self.keyboard.octave(),
            octaves: self.keyboard.octaves(),
            scale: self.keyboard.scale.filter(|_| self.keyboard.enabled),
            velocity: self.keyboard.velocity(),
            held: self.keyboard.held_notes(),
        };
        ctx.data_mut(|d| d.insert_temp(instrument::keys_state_id(), keys_state));
        drums::set_open_clip(&ctx, self.editor.clip());

        let transport_rect = line_light::show_panel(egui::Panel::top("transport"), ui, |ui| {
            let mut menu_keys = Vec::new();
            let mut view_choice = None;
            let zoom = self.settings.saved().zoom;
            let detail_shown = !self.detail_state().hidden;
            let light = self.settings.saved().line_light.mode != LightMode::Off;
            let fullscreen = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
            if let Some(request) = file::menu(ui, &mut self.file, |ui| {
                menu_keys = edit_menu(ui, self.again.last(), &mut actions);
                view_choice = view_menu(ui, zoom, (fullscreen, detail_shown, light));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    self.notes.button(ui, &controller);
                    self.monitor
                        .buttons(ui, &controller, self.settings.saved(), &mut actions);
                    engine_load::show(ui, &controller, &mut self.engine_load, &mut actions);
                });
            }) {
                file_request = Some(request);
            }
            self.menu_keys.extend(menu_keys);
            if let Some(shortcut) = view_choice {
                self.shortcut(&ctx, shortcut, &controller, &mut actions, &mut file_request);
            }
            let automation = transport::RecordButtons {
                arrangement: controller.is_arrangement_recording(),
                write: controller.automation_write(),
                latch: controller.automation_latch(),
                overrides: controller.has_automation_overrides(),
                overdub: controller.overdub(),
                count_in: controller.count_in(),
                count_in_beats: controller.count_in_beats(),
                punch: controller.punch(),
                can_capture: controller.can_capture(),
                quantization: controller.record_quantization(),
                all_passes: controller.loop_record_all_passes(),
                open_recorded_clip: self.settings.saved().open_recorded_clip,
            };
            transport::show(
                ui,
                controller.settings(),
                controller.project().song().scale,
                automation,
                &self.record_press(&controller),
                play_state(&controller),
                &mut actions,
            );
            ui.add_space(4.0);
        })
        .response
        .rect;
        self.notes.show_park(&ctx, &controller, &mut actions);
        let status = line_light::show_panel(egui::Panel::bottom("status"), ui, |ui| {
            self.status_bar(ui, &mut controller);
        });
        if self.settings.saved().show_info {
            let times = self.settings.saved().show_frame_times || self.frame_stats.is_some();
            let meter = times.then(|| self.frame_meter.text());
            info::panel(
                ui,
                self.info_text.as_deref(),
                self.info_area,
                meter.as_deref(),
            );
        }
        if let Some(startup) = self.startup.take() {
            if let Some((track, pad)) = startup.swap_pad {
                let place = Place::Pad(track, pad);
                let name = controller.chain_name(sounder_model::ChainRef::Pad(track, pad));
                self.devices
                    .show_channel(sounder_engine::ChannelTarget::Track(track));
                self.show_detail(DetailTab::Devices);
                self.hot_swap(&mut controller, place, name);
            }
            if startup.again
                && let Some(clip) = startup.find_clip(&controller)
            {
                self.show_clip(&controller, clip);
                self.again
                    .keep(again::Repeat::notes(clip_editor::NoteCommand::OCTAVE_UP));
                self.run_again(&ctx, &mut controller, false);
            }
            if let Some((minutes, file)) = &startup.monitor {
                controller.listen_for(*minutes);
                controller.set_dim(true);
                if let Some(file) = file {
                    controller.choose_reference(file.clone());
                }
            }
            if let Some(text) = &startup.browse {
                let search = text.strip_suffix(":try");
                if search.is_some() {
                    self.browser.try_first();
                }
                if let Some(search) = text.strip_suffix(":compare") {
                    self.browser.set_search(search);
                    self.browser.toggle_compare();
                } else {
                    self.browser.set_search(search.unwrap_or(text));
                    self.browser.select_first();
                }
            }
            let clip = startup.find_clip(&controller);
            if let Some(clip) = clip {
                self.editor.open(clip);
                self.show_detail(DetailTab::Clip);
                if let ClipRef::Timeline(id) = clip {
                    self.arrangement.select_clip(id);
                }
                if let (Some(page), ClipRef::Slot(track, _)) = (startup.synth_page, clip) {
                    synth_panel::set_page(&ctx, track, page);
                    synth_ui::set_plugin_page(&ctx, track, page);
                    self.devices
                        .show_channel(sounder_engine::ChannelTarget::Track(track));
                    self.show_detail(DetailTab::Devices);
                }
                if let (Some(rail), ClipRef::Slot(track, _)) = (&startup.kit_rail, clip) {
                    let owner = crate::controller::mods::ModOwner::Track(track);
                    match sounder_modkit::Source::parse(rail) {
                        Some(source) => source_rail::arm(&ctx, owner, source),
                        None => source_rail::set_folded(&ctx, owner, rail == "folded"),
                    }
                }
                if let (Some(search), ClipRef::Slot(track, _)) = (&startup.presets, clip) {
                    let owner = sounder_plugin::Owner::Instrument(track);
                    synth_header::open_browser(&ctx, owner, search);
                    self.devices
                        .show_channel(sounder_engine::ChannelTarget::Track(track));
                    self.show_detail(DetailTab::Devices);
                }
                if let (Some(osc), ClipRef::Slot(track, _)) = (startup.wave_editor, clip) {
                    self.wave_editor.open(track, osc);
                }
                if startup.clip_tab {
                    self.activate_tab(&controller, tabs::clip_tab(clip));
                }
            }
            if let Some((track, view, tab)) = startup.patch {
                let channel = sounder_engine::ChannelTarget::Track(track);
                patch_editor::set_view(&ctx, crate::controller::PatchOwner::Track(track), view);
                for device in controller.project().devices(channel).unwrap_or_default() {
                    let owner = crate::controller::PatchOwner::Device(device.id);
                    patch_editor::set_view(&ctx, owner, view);
                }
                if let Some(rack) = controller
                    .project()
                    .rack(sounder_model::RackOwner::Instrument(track))
                {
                    for id in (0..rack.chains.len()).filter_map(|i| rack.chain_patch_id(i)) {
                        let owner = crate::controller::PatchOwner::Device(id);
                        patch_editor::set_view(&ctx, owner, view);
                    }
                }
                let tab = if tab {
                    ViewTab::Patch(crate::settings::PatchTab::Track(track))
                } else {
                    ViewTab::Devices(channel)
                };
                self.activate_tab(&controller, tab);
            }
            if startup.play {
                actions.push(match clip {
                    Some(ClipRef::Slot(_, scene)) => Action::LaunchScene(scene),
                    _ => Action::Play,
                });
            }
        }
        let editor_rect = self.editor_rect;
        let press = ctx.input(|i| {
            i.pointer
                .primary_pressed()
                .then(|| i.pointer.interact_pos())
                .flatten()
                .filter(|position| !self.notes.park_covers(*position))
        });
        // A click gives the keys to the clip editor or to the other views.
        // The editor uses the keys before the views in this frame.
        if let Some(position) = press {
            self.editor
                .set_focus(editor_rect.is_some_and(|rect| rect.contains(position)));
            // The browser list keeps the keys only while the clicks are in it.
            // In its own window the browser has its own keys.
            let in_browser = self
                .browser
                .rect()
                .is_some_and(|rect| rect.contains(position));
            if !in_browser && !self.settings.saved().browser_window {
                self.browser.set_keys(false);
            }
        }
        if let Some(text) = controller.take_try_problem() {
            self.browser.tell(text);
        }
        // The browser takes the full height at the left: the list
        // shows more rows, and the detail area starts at its right side.
        let mut browser_rect = None;
        if let Some(item) = controller.take_kept_item() {
            self.item_added(&item);
        }
        let saved = self.settings.saved();
        if !saved.show_browser {
            // The next open of the browser sorts with the use counts of then.
            self.browser.renew_order();
        }
        if !(saved.show_browser && saved.browser_window) {
            // The next open of the browser window uses the saved state.
            self.browser_watch = None;
        }
        let saved = self.settings.saved();
        if saved.show_browser && saved.browser_window {
            self.browser_window(&ctx, &controller, &mut actions);
        } else if saved.show_browser {
            let panel = egui::Panel::left("browser")
                .resizable(true)
                .default_size(BROWSER_WIDTH)
                .size_range(MIN_BROWSER_WIDTH..=ctx.content_rect().width() * MAX_PANEL_PART);
            let browser = line_light::show_sized_panel(panel, ui, |ui| {
                browser::show(
                    ui,
                    &controller,
                    &mut self.browser,
                    self.settings.saved(),
                    self.selected_track,
                    self.devices.channel(),
                    false,
                    &mut actions,
                );
            });
            browser_rect = Some(browser.response.rect);
        }
        let panel_rect = self.detail_panel(ui, &controller, press, &mut actions);
        self.agents.proposal_bar(ui, &mut actions);
        let agent_tab = self.tabs.contains(ViewTab::Agent);
        self.agents.panel(ui, &controller, agent_tab, &mut actions);
        self.tab_bar(ui, &controller, &mut actions);
        // The part of the window that the bars leave free. In a small window, the view paints
        // more than this and the bars cover the rest.
        let free = ui.available_rect_before_wrap();
        let _view = egui::CentralPanel::default().show(ui, |ui| match self.shown_view() {
            Some(View::Session) => {
                self.session.keyboard_piano = self.keyboard.enabled;
                self.session.r_plays = self.keyboard.plays(Key::R);
                session::show(
                    ui,
                    &controller,
                    &mut self.session,
                    self.selected_track,
                    &mut actions,
                );
                let row = self.session.mixer_row;
                if row != self.settings.saved().session_mixer_row {
                    self.update_settings(move |s| s.session_mixer_row = row);
                }
            }
            Some(View::Arrangement) => {
                let dragged = egui::DragAndDrop::payload::<(TrackId, usize)>(ui.ctx());
                self.arrangement.dragged_cells = dragged.map_or(0, |cell| {
                    self.session.dragged_cells(&controller, *cell).len()
                });
                arrangement::show(
                    ui,
                    &controller,
                    &mut self.arrangement,
                    &self.meters,
                    self.keyboard.enabled,
                    &mut actions,
                );
            }
            Some(View::Mixer) => {
                self.mixer.routing = self.settings.saved().mixer_routing;
                let keys = self.edit_key_owner(ui.ctx()) == view_name(View::Mixer);
                // After a project opens, nothing is selected, but the device
                // panel shows a channel: its strip has the frame.
                let shown = || self.devices.shown_channel(&controller);
                let selected = Some(self.selected_channel().unwrap_or_else(shown));
                mixer::show(
                    ui,
                    &controller,
                    &mut self.mixer,
                    &self.meters,
                    self.limiter_gain,
                    selected,
                    keys,
                    &mut actions,
                );
                // The mark of a changed routing opens the rows.
                let routing = self.mixer.routing;
                if routing != self.settings.saved().mixer_routing {
                    self.update_settings(move |s| s.mixer_routing = routing);
                }
                self.save_strip_size(ui.ctx());
            }
            None => {
                let tab = self.active_tab();
                self.tab_content(ui, &controller, tab, &mut actions);
            }
        });
        #[cfg(test)]
        {
            self.layout_rects = (_view.response.rect, panel_rect);
        }

        // The label next to a dragged browser item or device.
        dnd::show_label(&ctx, || drag_name(&ctx, &controller));

        // A browser item or a device that no target took: say where it can go.
        // A drop back on the browser cancels the drag without a message.
        let over_browser = ctx
            .pointer_interact_pos()
            .is_some_and(|position| browser_rect.is_some_and(|rect| rect.contains(position)));
        if !over_browser && dnd::dropped_nowhere::<browser::BrowserDrag, devices::DeviceDrag>(&ctx)
        {
            self.add_notice(Notice {
                kind: NoticeKind::Info,
                text: "Nothing takes the drop here. Drop the item on a track, a device chain, \
                       a slot or a pad."
                    .into(),
            });
        }

        // A file dropped on a clip slot goes into the slot. An audio file dropped
        // on an audio track of the timeline, or a MIDI file dropped on a MIDI
        // track, makes a clip there. Other files make new tracks.
        let signature = controller.settings().time_signature;
        let timeline_drop = drop_position
            .filter(|_| self.shown_view() == Some(View::Arrangement))
            .and_then(|position| self.arrangement.drop_target(position, signature))
            .and_then(|(track, at)| {
                let midi = controller.project().track(track)?.is_midi();
                Some((track, at, midi))
            });
        if let Some((track, at, midi)) = timeline_drop {
            let (fits, rest): (Vec<PathBuf>, Vec<PathBuf>) = dropped
                .drain(..)
                .partition(|path| crate::midi_file::is_midi_file(path) == midi);
            for path in fits {
                actions.push(Action::AddClipFromFile(track, path, at));
            }
            dropped = rest;
        }
        // A file dropped on a drum pad goes into the pad, on the sampler into the sampler.
        if let Some((track, pad)) = drop_position.and_then(|position| drums::pad_at(&ctx, position))
            && !dropped.is_empty()
        {
            actions.push(Action::LoadSample(dropped.remove(0), track, pad));
        }
        // A file dropped on a sample row of a Sounder Patch goes into this sample.
        if let Some((owner, slot)) =
            drop_position.and_then(|position| patch_samples::slot_at(&ctx, position))
            && !dropped.is_empty()
        {
            actions.push(Action::PatchSample(owner, slot, dropped.remove(0)));
        }
        // WAV files dropped on the zone map of a Workstation become zones.
        if let Some((track, key)) =
            drop_position.and_then(|position| zones_page::zones_at(&ctx, position))
            && !dropped.is_empty()
        {
            actions.push(Action::AddZoneFiles(
                track,
                std::mem::take(&mut dropped),
                key,
            ));
        }
        if let Some(track) =
            drop_position.and_then(|position| instrument::sampler_at(&ctx, position))
            && !dropped.is_empty()
        {
            // A folder gives the zones of the sampler, a file its one sample.
            let first = dropped.remove(0);
            actions.push(if first.is_dir() {
                Action::LoadSampleFolder(track, first)
            } else {
                Action::LoadSample(first, track, 0)
            });
        }
        if !dropped.is_empty() {
            let slot = drop_position
                .filter(|_| self.shown_view() == Some(View::Session))
                .and_then(|position| self.session.slot_at(position));
            match slot {
                Some((track, scene)) => {
                    let mut files = dropped.into_iter();
                    if let Some(file) = files.next() {
                        actions.push(Action::LoadSlot(file, track, scene));
                    }
                    let rest: Vec<PathBuf> = files.collect();
                    if !rest.is_empty() {
                        actions.push(Action::Load(rest));
                    }
                }
                None => actions.push(Action::Load(dropped)),
            }
        }
        // The view takes the selected points of a lane in this frame.
        let points = |action: &Action| matches!(action, Action::RemoveAutomationPoints(..));
        if self.delete_key_removes_track(&ctx)
            && !actions.iter().any(points)
            && let Some(track) = self.selected_track.take()
        {
            actions.push(Action::RemoveTrack(track));
        }
        track_name::keep_lost(&ctx, controller.project(), &mut actions);
        self.rename_window(&ctx, &mut actions);
        self.make_song_window(&ctx, &controller, &mut actions);
        if actions.is_empty() {
            self.note_idle_keys(&ctx, &controller);
        }
        self.note_click(&ctx);
        self.toast_area(&ctx, free, &controller, &mut actions);
        self.log_window(&ctx);
        self.console_window(&ctx);
        if let Some(id) = self.large_start.take() {
            large_view::open_device(&ctx, id);
        }
        large_view::show(&ctx, &controller, &mut actions);
        patch_window::show(&ctx, &controller, &mut actions);
        eq_panel::end_listening(&ctx, &controller, &mut actions);
        history_picture::send_asked(&ctx, &controller, &mut actions);
        scope_choice::send(&ctx, &controller, &mut actions);
        self.help_window(&ctx, &controller, &mut actions, &mut file_request);
        self.palette(&ctx, &mut controller, &mut actions, &mut file_request);
        if let Some(choice) = self.automation_start.take() {
            self.start_automation(&controller, &choice, &mut actions);
        }
        self.automation.show(&ctx, &controller, &mut actions);
        if let Some(choice) = self
            .sound_start
            .take_if(|_| !self.arrangement.rows_are_empty())
        {
            self.start_sounds(&ctx, &controller, &choice);
        }
        if self.sounds.is_open() {
            // The browser can be hidden: the window needs its catalog too.
            let saved = self.settings.saved();
            self.browser.update_catalog(&ctx, &controller, saved);
            let (catalog, recent) = (self.browser.catalog(), &saved.recent);
            self.sounds
                .show(&ctx, &controller, catalog, recent, &mut actions);
        }
        self.end_lost_try(&controller, &mut actions);
        self.whats_new_window(&ctx);
        if let Some(text) = self.editor.take_message() {
            match self.editor.clip() {
                Some(clip) => self.show_toast(text, clip),
                None => self.add_notice(Notice {
                    kind: NoticeKind::Info,
                    text,
                }),
            }
        }
        tools::mappings_window(&ctx, &mut self.show_mappings, &controller, &mut actions);
        tools::history_window(&ctx, &mut self.show_history, &controller, &mut actions);
        let here = self.work_place(&controller);
        let keys = self.window_focus == Some(notes::TITLE);
        let last = self.settings.saved().show_last_work;
        self.notes
            .window(&ctx, &controller, here, (last, keys), &mut actions);
        self.monitor.window(&ctx, &controller, &mut actions);
        // The info view of the next frame: the text of the control under the
        // pointer, or the part of the window under the pointer.
        self.info_text = info::take(&ctx);
        self.info_area = ctx.pointer_hover_pos().and_then(|position| {
            Some(if transport_rect.contains(position) {
                info::Area::Transport
            } else if status.response.rect.contains(position) {
                info::Area::Status
            } else if self.editor_rect.is_some_and(|rect| rect.contains(position)) {
                info::Area::Clip
            } else if panel_rect.contains(position) {
                info::Area::Devices
            } else if browser_rect.is_some_and(|rect| rect.contains(position)) {
                info::Area::Browser
            } else {
                match self.active_tab() {
                    ViewTab::Session => info::Area::Session,
                    ViewTab::Arrangement => info::Area::Arrangement,
                    ViewTab::Mixer => info::Area::Mixer,
                    ViewTab::Devices(_) | ViewTab::Patch(_) => info::Area::Devices,
                    ViewTab::TimelineClip(_) | ViewTab::SlotClip(..) => info::Area::Clip,
                    // The agent panel explains itself.
                    ViewTab::Agent => return None,
                }
            })
        });
        self.settings
            .show(&ctx, &mut controller, &self.agents.state_text());
        self.plugin_params.show(&ctx, &controller, &mut actions);
        self.wave_editor.show(&ctx, &controller, &mut actions);
        if let Some(request) = file_request {
            self.file_request(&ctx, &mut controller, request);
        }
        self.file_windows(&ctx, &mut controller);
        let mut show_midi = self.show_midi;
        let saved_in_scale = self.settings.saved().keys_in_scale;
        let mut in_scale = saved_in_scale;
        midi::window(
            &ctx,
            &mut show_midi,
            &controller,
            &mut self.midi_ports,
            (&mut self.keyboard, &mut in_scale),
            &mut actions,
        );
        self.show_midi = show_midi;
        if in_scale != saved_in_scale {
            self.update_settings(|s| s.keys_in_scale = in_scale);
        }
        drop_overlay(&ctx);
        if let Some(shot) = &mut self.screenshot
            && shot.update(&ctx)
        {
            self.file.allow_close = true;
        }

        if std::mem::take(&mut self.copy_key) {
            // The window gets Ctrl+V only while the system clipboard has a text.
            let text = controller.clipboard_text().unwrap_or_else(|| "copy".into());
            ctx.copy_text(format!("Sounder: {text}"));
        }
        // The plugins before the first action that can add one, if the window of
        // a new plugin opens: not for an agent that works in the window.
        let opens = self.settings.saved().open_plugin_windows && !self.agent_input;
        let mut plugins = None;
        if let Some(command) = self.editor.take_done()
            && !self.agent_input
        {
            self.again.keep(again::Repeat::notes(command));
            if let Some(clip) = self.editor.clip() {
                self.again.keep_place(&controller, clip);
            }
        }
        if wheel::take_split(&ctx) {
            controller.end_edit();
        }
        for mut action in actions {
            if opens && plugins.is_none() && action.adds_plugin() {
                plugins = Some(controller.plugin_list());
            }
            if matches!(action, Action::PlayStart | Action::Continue) {
                let go_on = matches!(action, Action::Continue);
                action = self.play_action(&mut controller, go_on);
            }
            if matches!(action, Action::Record) {
                let press = self.record_press(&controller);
                let Some(target) = press.action else {
                    self.add_notice(Notice {
                        kind: NoticeKind::Info,
                        text: press.hint,
                    });
                    continue;
                };
                action = target;
            }
            if matches!(action, Action::ArrangementRecord(true)) {
                self.go_to_start_marker(&mut controller);
            }
            if let Action::EqStartPoints(points) = action {
                self.update_settings(|s| s.eq_start_points = points);
            }
            if let Action::CueVolume(db) = action {
                self.update_settings(|s| s.cue_volume = db);
            }
            match action {
                Action::OpenFileDialog => {
                    self.open_file_dialog(&ctx, DialogTarget::Tracks);
                    continue;
                }
                Action::OpenSlotDialog(track, scene) => {
                    self.open_file_dialog(&ctx, DialogTarget::Slot(track, scene));
                    continue;
                }
                Action::OpenSampleDialog(track, index) => {
                    self.open_file_dialog(&ctx, DialogTarget::Sample(track, index));
                    continue;
                }
                Action::OpenChainSampleDialog(track, chain) => {
                    self.open_file_dialog(&ctx, DialogTarget::ChainSample(track, chain));
                    continue;
                }
                Action::OpenPatchSampleDialog(owner, slot) => {
                    self.open_file_dialog(&ctx, DialogTarget::PatchSample(owner, slot));
                    continue;
                }
                Action::OpenSampleFolderDialog(track) => {
                    self.open_file_dialog(&ctx, DialogTarget::SampleFolder(track));
                    continue;
                }
                Action::OpenImpulseDialog(device) => {
                    self.open_file_dialog(&ctx, DialogTarget::Impulse(device));
                    continue;
                }
                Action::OpenKitDialog(track, save) => {
                    self.open_file_dialog(&ctx, DialogTarget::Kit(track, save));
                    continue;
                }
                Action::OpenVstPresetDialog(owner, save) => {
                    self.open_file_dialog(&ctx, DialogTarget::VstPreset(owner, save));
                }
                Action::OpenPluginParams(owner) => self.plugin_params.open(owner),
                Action::OpenWaveEditor(track, osc) => self.wave_editor.open(track, osc),
                Action::OpenSysexDialog(owner, export) => {
                    self.open_file_dialog(&ctx, DialogTarget::Sysex(owner, export));
                    continue;
                }
                Action::OpenWavetableDialog(track, osc) => {
                    self.open_file_dialog(&ctx, DialogTarget::Wavetable(track, osc));
                    continue;
                }
                Action::OpenZoneDialog(track, key) => {
                    self.open_file_dialog(&ctx, DialogTarget::Zones(track, key));
                    continue;
                }
                Action::OpenTab(tab) => {
                    self.activate_tab(&controller, tab);
                    continue;
                }
                Action::ChooseAutomation(channel) => {
                    self.choose_automation(&controller, channel);
                    continue;
                }
                Action::ChooseClipEnvelope(owner, anchor) => {
                    self.automation.open_envelope(&controller, owner, anchor);
                    continue;
                }
                Action::ShowClipEnvelope(owner, target) => {
                    self.editor.show_envelope_of(owner, target);
                    continue;
                }
                Action::ChooseSound(goal) => {
                    self.choose_sound(&ctx, goal);
                    continue;
                }
                Action::ShowAutomation(channel, target) => {
                    self.show_automation(&mut controller, channel, target);
                    continue;
                }
                Action::OpenEditor(clip) => {
                    self.editor.open(clip);
                    self.follow_clip_track(&controller, clip);
                    self.show_detail(DetailTab::Clip);
                    continue;
                }
                Action::SelectClip(clip) => {
                    self.editor.open(clip);
                    self.follow_clip_track(&controller, clip);
                    continue;
                }
                action @ (Action::CopyClips(_)
                | Action::CutClips(_)
                | Action::Range(..)
                | Action::CutDevice(_)) => {
                    self.run_clipboard(&mut controller, action);
                    continue;
                }
                Action::MoveSlots(ref tracks, ref rows, by, copy) => {
                    let added = actions::add_slot_row(&mut controller, &action);
                    match controller.move_slots(tracks, rows.clone(), by, copy) {
                        Ok((tracks, rows)) => self.session.select_block(&tracks, rows),
                        Err(text) => {
                            actions::remove_slot_row(&mut controller, added);
                            self.add_notice(Notice {
                                kind: NoticeKind::Error,
                                text,
                            });
                        }
                    }
                    continue;
                }
                Action::Section(edit) => {
                    match edit.apply(&mut controller) {
                        Ok((text, section)) => {
                            self.arrangement.clear_selection();
                            if let Some(section) = section {
                                self.arrangement.select_section(&section);
                            }
                            self.show_done(&controller, text);
                        }
                        Err(text) => self.add_notice(Notice {
                            kind: NoticeKind::Error,
                            text,
                        }),
                    }
                    continue;
                }
                Action::DropTrack(track, place) => {
                    match controller.drop_track(track, place) {
                        Ok(Some(text)) => self.show_done(&controller, text),
                        Ok(None) => {}
                        Err(text) => self.add_notice(Notice {
                            kind: NoticeKind::Error,
                            text,
                        }),
                    }
                    continue;
                }
                Action::CopyClipsBy(..) | Action::PasteClip(..) => {
                    let repeat = again::repeat_of(&controller, &action);
                    match self.put_copies(&mut controller, &action) {
                        Ok(()) if self.agent_input => {}
                        Ok(()) => self.again.last_is(repeat),
                        Err(text) => self.add_notice(Notice {
                            kind: NoticeKind::Error,
                            text,
                        }),
                    }
                    continue;
                }
                Action::ShowDetail(tab) => {
                    self.show_detail(tab);
                    continue;
                }
                Action::EditNotes(track) => {
                    self.edit_notes(&controller, track);
                    continue;
                }
                Action::CaptureMidi => {
                    match controller.capture_midi() {
                        Ok(ids) => {
                            if let Some(&id) = ids.first() {
                                let text =
                                    capture_text(&controller, ClipRef::Timeline(id), ids.len());
                                self.show_toast(text, ClipRef::Timeline(id));
                            }
                        }
                        Err(text) => self.add_notice(Notice {
                            kind: NoticeKind::Error,
                            text,
                        }),
                    }
                    continue;
                }
                Action::CaptureMidiToSlot(track, scene) => {
                    let clip = ClipRef::Slot(track, scene);
                    match controller.capture_midi_to_slot(track, scene) {
                        Ok(()) => {
                            let text = capture_text(&controller, clip, 1);
                            self.show_toast(text, clip);
                        }
                        Err(text) => self.add_notice(Notice {
                            kind: NoticeKind::Error,
                            text,
                        }),
                    }
                    continue;
                }
                Action::EngineFix(fix) => {
                    self.fix_engine(&mut controller, fix);
                    continue;
                }
                Action::OpenRecordedClip(open) => {
                    self.update_settings(|s| s.open_recorded_clip = open);
                    continue;
                }
                Action::InsertTimelineMidiClip(track, at, length) => {
                    match controller.insert_timeline_midi_clip(track, at, length) {
                        Ok(id) => {
                            self.editor.open(ClipRef::Timeline(id));
                            self.show_detail(DetailTab::Clip);
                        }
                        Err(text) => self.add_notice(Notice {
                            kind: NoticeKind::Error,
                            text,
                        }),
                    }
                    continue;
                }
                // The new drum track of a slice opens in the "Clip" tab.
                Action::Edit(EditAction::Slice(id, mode)) => {
                    match controller.slice_clip(id, mode) {
                        Ok(track) => self.open_track_clip(&controller, track),
                        Err(text) => self.add_notice(Notice {
                            kind: NoticeKind::Error,
                            text,
                        }),
                    }
                    continue;
                }
                Action::OpenMidiExportDialog(clip) => {
                    self.open_file_dialog(&ctx, DialogTarget::MidiExport(clip));
                    continue;
                }
                Action::SelectTrack(track) => {
                    self.select_with_keys(&mut controller, track);
                    continue;
                }
                Action::SelectChannel(target) => {
                    self.select_channel(&mut controller, target);
                    continue;
                }
                Action::OpenInstrument(track) => {
                    self.select_with_keys(&mut controller, track);
                    self.devices.select_instrument(track);
                    self.show_detail(DetailTab::Devices);
                    continue;
                }
                Action::ChooseSampleFolder => {
                    // The folders of the browser are settings: agents cannot change them.
                    if !ui_driver::busy(&ctx) {
                        self.settings.open = true;
                        self.settings.choose_folder(&ctx);
                    }
                    continue;
                }
                Action::ToArrangement(ref part, place) => {
                    self.copy_grid_part(&mut controller, part, place);
                    continue;
                }
                Action::SlotToTrack(from, track, at) => {
                    let cells = self.session.dragged_cells(&controller, from);
                    let part = if cells.len() > 1 {
                        GridPart::Cells(cells)
                    } else {
                        GridPart::CellOnTrack(from, track)
                    };
                    self.copy_grid_part(&mut controller, &part, ArrangePlace::At(at));
                    continue;
                }
                Action::OpenMakeSong => {
                    if controller.arrangement_content().is_some() {
                        self.make_song = Some(MakeSong {
                            place: ArrangePlace::End,
                            no_copy: None,
                        });
                    } else {
                        let part = GridPart::AllLines;
                        self.copy_grid_part(&mut controller, &part, ArrangePlace::Replace);
                    }
                    continue;
                }
                Action::SectionToLine(section) => {
                    match controller.section_to_line(section) {
                        Ok(line) => {
                            self.activate_tab(&controller, View::Session.tab());
                            self.session.show_scene(&controller, line.scene);
                            self.show_done(&controller, line.text);
                        }
                        Err(text) => self.add_notice(Notice {
                            kind: NoticeKind::Error,
                            text,
                        }),
                    }
                    continue;
                }
                Action::SelectDevice(target, device) => {
                    self.select_channel(&mut controller, target);
                    self.devices.select_device(target, device);
                    self.show_detail(DetailTab::Devices);
                    continue;
                }
                // The device panel shows the armed track.
                Action::Arm(track, true) | Action::ArmOnly(track) => {
                    self.select_with_keys(&mut controller, track);
                }
                Action::Agent(step) => {
                    if let Some(notice) = self.agents.act(step, &mut controller) {
                        self.add_notice(notice);
                    }
                    continue;
                }
                Action::Again(next) => {
                    self.run_again(&ctx, &mut controller, next);
                    // The note command of this run is the kept one.
                    self.editor.take_done();
                    continue;
                }
                Action::Undo | Action::UndoEdit(_) | Action::Redo | Action::StepHistory(_) => {
                    self.step_history(&ctx, &mut controller, &action);
                    continue;
                }
                Action::OpenRename(track) => {
                    if let Some(model) = controller.project().track(track) {
                        self.rename = Some((RenameTarget::Track(track), model.name.clone()));
                    }
                    continue;
                }
                Action::OpenSaveTrackPreset(track) => {
                    if let Some(model) = controller.project().track(track) {
                        self.rename = Some((RenameTarget::TrackPreset(track), model.name.clone()));
                    }
                    continue;
                }
                Action::DefaultMidiTrack(path) => {
                    let checked = path
                        .as_deref()
                        .map_or(Ok(()), Controller::check_midi_track_preset);
                    match checked {
                        Ok(()) => {
                            let text = match &path {
                                Some(path) => format!(
                                    "Each new MIDI track is now a copy of '{}' (Ctrl+Shift+T).",
                                    path.file_stem().unwrap_or_default().to_string_lossy()
                                ),
                                None => "New MIDI tracks have the instrument Synth again.".into(),
                            };
                            self.add_notice(Notice {
                                kind: NoticeKind::Info,
                                text,
                            });
                            controller.set_default_midi_track(path.clone());
                            self.update_settings(move |s| s.default_midi_track.clone_from(&path));
                        }
                        Err(text) => self.add_notice(Notice {
                            kind: NoticeKind::Error,
                            text,
                        }),
                    }
                    continue;
                }
                Action::OpenSavePreset(owner) => {
                    let name = controller
                        .preset_name(owner)
                        .unwrap_or("New preset")
                        .to_owned();
                    self.preset_tags = controller.preset_tags(owner).join(", ");
                    self.rename = Some((RenameTarget::Preset(owner), name));
                    continue;
                }
                Action::OpenSceneRename(scene) => {
                    if let Some(model) = controller.project().scenes().get(scene) {
                        self.rename = Some((RenameTarget::Scene(scene), model.name.clone()));
                    }
                    continue;
                }
                Action::OpenClipRename(clip) => {
                    if let ClipRef::Slot(track, scene) = clip
                        && let Some(slot) = controller.project().slot(track, scene)
                    {
                        self.rename = Some((RenameTarget::Clip(clip), slot.name.clone()));
                    }
                    continue;
                }
                // A recording needs keys: the computer keyboard plays the notes. If the
                // keys have no track yet, they stay on this one after the end.
                Action::RecordSlot(track, _) | Action::RecordSlotOpen(track, _) => {
                    self.keyboard.enabled = true;
                    if controller.keys_track().is_none() {
                        self.select_with_keys(&mut controller, track);
                    }
                }
                // The notes of an overdub need the keys too.
                Action::OverdubClip(track, scene) => {
                    self.keyboard.enabled |= controller.clip_overdub() != Some((track, scene));
                }
                Action::ShowBrowser(show) => {
                    self.update_settings(move |s| s.show_browser = show);
                    continue;
                }
                Action::OpenRecentProject(path) => {
                    self.file_request(&ctx, &mut controller, FileRequest::OpenPath(path));
                    continue;
                }
                Action::BrowserWindow(window) => {
                    self.update_settings(move |s| {
                        s.browser_window = window;
                        s.show_browser = true;
                    });
                    continue;
                }
                Action::HotSwap(place, name) => {
                    self.hot_swap(&mut controller, place, name);
                    continue;
                }
                Action::ClearHeardMarks => {
                    self.browser.clear_heard();
                    continue;
                }
                Action::SortBrowser(_)
                | Action::ResetBrowserUses
                | Action::RestoreBrowserUses(_) => {
                    self.change_browser_order(action);
                    continue;
                }
                Action::AddCandidate(_)
                | Action::RemoveCandidate(_)
                | Action::ClearCandidates
                | Action::RestoreCandidates(_) => {
                    self.change_candidates(&mut controller, action);
                    continue;
                }
                Action::AddNote(..)
                | Action::NoteDone(..)
                | Action::NoteText(..)
                | Action::RemoveNote(_)
                | Action::RemoveDoneNotes
                | Action::RestoreNotes(_)
                | Action::GoToNote(_) => {
                    self.change_notes(&ctx, &mut controller, action);
                    continue;
                }
                Action::Listen(step) => {
                    self.change_monitor(&ctx, &mut controller, step);
                    continue;
                }
                Action::FavoriteItem(key) => {
                    self.update_settings(move |s| s.toggle_favorite(key.clone()));
                    continue;
                }
                Action::TrySound(ref request) => {
                    if let TrySound::Item(BrowserItem::Preset { device, .. }) = &request.sound
                        && !controller.is_instrument_preset(device)
                    {
                        controller.explain_preset(&request.name, device);
                    } else if let Err(text) = controller.try_sound(request.clone()) {
                        if matches!(request.sound, TrySound::Item(BrowserItem::Sample(_))) {
                            self.browser.tell(text);
                        } else if !self.sounds.refuse(&text) {
                            self.add_notice(Notice {
                                kind: NoticeKind::Error,
                                text,
                            });
                        }
                    }
                    continue;
                }
                Action::KeepTry => {
                    self.keep_try(&mut controller);
                    continue;
                }
                Action::UseItem(ref item, place) => {
                    controller.end_try_before(item, place);
                    let plan = controller.plan_item_drop(item, place);
                    let before = track_ids(&controller);
                    let added = actions::add_slot_row(&mut controller, &action);
                    match controller.use_item_owner(item, place) {
                        Ok(owner) => {
                            self.item_added(item);
                            if let Ok(plan) = plan {
                                self.show_done(&controller, plan.done);
                            }
                            let start = match place {
                                Place::After(track)
                                | Place::Track(track)
                                | Place::Timeline(track, _)
                                | Place::Slot(track, _) => Some(track),
                                _ => None,
                            };
                            self.note_added(&controller, &before, start);
                            if let Some(sounder_plugin::Owner::Device(id)) = owner {
                                self.select_new_device(&controller, id);
                            }
                        }
                        Err(text) => {
                            actions::remove_slot_row(&mut controller, added);
                            if !self.sounds.refuse(&text) {
                                self.add_notice(Notice {
                                    kind: NoticeKind::Error,
                                    text,
                                });
                            }
                        }
                    }
                    continue;
                }
                Action::MoveDeviceToChain {
                    device,
                    chain,
                    position,
                    copy,
                } => {
                    let plan = controller.plan_device_drop(device, chain, position, copy);
                    match controller.move_device_to_chain(device, chain, position, copy) {
                        Ok(id) => {
                            if let Ok(plan) = plan {
                                self.show_done(&controller, plan.done);
                            }
                            self.select_new_device(&controller, id);
                        }
                        Err(text) => self.add_notice(Notice {
                            kind: NoticeKind::Error,
                            text,
                        }),
                    }
                    continue;
                }
                // A new user preset or SysEx voices show in the browser.
                Action::SavePreset(..) | Action::SaveTrackPreset(..) => self.browser.rescan(),
                Action::Play => {
                    if let Some(text) = silent_play_hint(&controller) {
                        self.add_notice(Notice {
                            kind: NoticeKind::Info,
                            text,
                        });
                    }
                }
                _ => {}
            }
            let done = actions::undo_text(controller.project(), &action);
            let added = browser::added_item(&action);
            // The track beside a new track, and the words for its place.
            let new = match action {
                Action::AddTrack(_, after) | Action::AddDefaultMidiTrack(after) => {
                    let place = controller.place_next_to(after).ok();
                    place.map(|place| (after, controller.place_text(&place)))
                }
                _ => None,
            };
            let before = track_ids(&controller);
            let repeat = (!self.agent_input)
                .then_some(&action)
                .and_then(|action| again::repeat_of(&controller, action));
            if repeat.is_some()
                && let Some(clip) = self.work_clip(&controller)
            {
                self.again.keep_place(&controller, clip);
            }
            match actions::apply(&mut controller, action) {
                Ok(()) => {
                    if let Some(repeat) = repeat {
                        self.again.keep(repeat);
                    }
                    if let Some(item) = added {
                        self.item_added(&item);
                    }
                    if let Some(text) = done {
                        self.show_done(&controller, text);
                    }
                    if let Some((after, place)) = new {
                        self.note_added(&controller, &before, after);
                        let mut tracks = controller.project().tracks().iter();
                        if let Some(track) = tracks.find(|t| !before.contains(&t.id)) {
                            let text = format!("{} added {place}", track.name);
                            self.show_done(&controller, text);
                        }
                    }
                }
                Err(text) => self.add_notice(Notice {
                    kind: NoticeKind::Error,
                    text,
                }),
            }
        }
        if let Some(before) = plugins {
            controller.open_new_plugin_window(&before);
        }

        // The spinners of the status bar turn at the play frame rate.
        let spinning = controller.pending_imports() > 0
            || controller.export_progress().is_some()
            || controller.warp_renders_pending() > 0;
        // Falling meters draw at the play frame rate: they are motion, not input.
        let falling = self.meters_move();
        // The light of the lines fades after a stop, and a count-in moves it.
        let glowing = self.light.is_fading() || counts_in;
        // The position of the reference moves in its open window.
        let reference = self.monitor.open && controller.hears_reference();
        let busy = controller.has_queued_actions() || self.dialog.is_some() || reference;
        // The paint of eframe comes after this code: the paint of the last
        // frame is the best guess for the paint of this frame.
        let ui_time = now.elapsed();
        let paint = frame.info().cpu_usage.map_or(Duration::ZERO, |cpu| {
            Duration::from_secs_f32(cpu.max(0.0)).saturating_sub(self.last_ui)
        });
        let mut delay = next_frame_delay(
            frame_time(
                controller.settings().playing || spinning || falling || glowing,
                busy,
                self.settings.saved().play_frame_rate,
            ),
            ui_time + paint,
        );
        // A restart of the output waits for its time, not for the next idle frame.
        // A time in the past is a job that waits for something else (a failed
        // restart tries again later): it asks for no frame.
        if let Some(wait) = controller
            .next_due()
            .and_then(|due| due.checked_duration_since(Instant::now()))
        {
            delay = delay.min(wait);
        }
        ctx.request_repaint_after(delay);
        self.controller = Some(controller);
        self.last_ui = ui_time;
        self.frame_meter.record(now, ui_time);
        if let Some(stats) = &mut self.frame_stats {
            stats.record(ui_time, frame.info().cpu_usage);
        }
    }

    fn on_exit(&mut self) {
        self.save_project_view();
        if self.browser.is_unsaved(self.settings.saved()) {
            self.save_browser();
        }
        if let Some(state) = self.window_watch.take_unsaved() {
            self.update_settings(move |s| s.window = Some(state));
        }
        if let Some(state) = self.browser_watch.as_mut().and_then(|w| w.take_unsaved()) {
            self.update_settings(move |s| s.browser_window_state = Some(state));
        }
        if let Some(mut controller) = self.controller.take() {
            // The loop ended without the question about unsaved changes, for example at the end
            // of the session on macOS: the next start offers them.
            if !self.file.allow_close {
                controller.autosave_now();
            }
            controller.shutdown();
        }
        crate::mcp::ears::clear_cache();
        crate::stop_watch::reach(crate::stop_watch::Stage::Stopped);
    }
}
