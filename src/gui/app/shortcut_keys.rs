//! What each global shortcut does.

use eframe::egui;
use sounder_engine::Source;

use super::SounderApp;
use super::tabs_view::View;
use crate::controller::{ClipRef, Controller, NewTrack, Notice, NoticeKind};
use crate::gui::actions::{
    Action, AutomationAction, DialogAction, HistoryAction, MidiClipAction, MixerAction,
    SceneAction, ShowAction, SlotAction, SongAction, TrackAction, TransportAction, WindowAction,
};
use crate::gui::file::FileRequest;
use crate::gui::monitor::MonitorAction;
use crate::gui::patch_editor::ZoomRequest;
use crate::gui::shortcuts::Shortcut;
use crate::gui::sound_chooser::SoundGoal;
use crate::gui::{patch_editor, window_state};
use crate::settings::{DetailTab, ViewTab, ZOOM_STEP};

impl SounderApp {
    /// Do the action of a global shortcut.
    pub(super) fn shortcut(
        &mut self,
        ctx: &egui::Context,
        shortcut: Shortcut,
        controller: &Controller,
        actions: &mut Vec<Action>,
        file_request: &mut Option<FileRequest>,
    ) {
        let settings = controller.settings();
        match shortcut {
            // During a count-in the engine does not play yet: a stop ends it.
            Shortcut::PlayStop if controller.wants_play() || controller.count_in_beats() > 0 => {
                actions.push(TransportAction::Stop.into());
            }
            Shortcut::PlayStop => actions.push(TransportAction::PlayStart.into()),
            Shortcut::JumpBack if self.view_source(controller) == Source::Grid => {
                self.shortcut(ctx, Shortcut::PlayStop, controller, actions, file_request);
            }
            Shortcut::JumpBack => self.jump_back(controller, actions),
            Shortcut::ToStart => actions.push(TransportAction::ToStart.into()),
            Shortcut::Record => actions.push(Action::Window(WindowAction::Record)),
            Shortcut::AutomationWrite => {
                actions.push(AutomationAction::Write(!controller.automation_write()).into());
            }
            Shortcut::AddAutomation => self.add_automation(actions),
            Shortcut::Metronome => {
                actions.push(TransportAction::Metronome(!settings.metronome).into())
            }
            Shortcut::Loop => {
                actions.push(TransportAction::LoopEnabled(!settings.loop_enabled).into())
            }
            Shortcut::LoopThis => self.loop_selection(controller, actions),
            Shortcut::NextView => self.activate_tab(controller, self.view.next().tab()),
            Shortcut::NextTab => self.step_tab(controller, 1),
            Shortcut::PreviousTab => self.step_tab(controller, -1),
            Shortcut::Tab(number) => {
                if let Some(tab) = self.tabs.nth(usize::from(number)) {
                    self.activate_tab(controller, tab);
                }
            }
            Shortcut::CloseTab => {
                if let Some(next) = self.tabs.extra().and_then(|tab| self.tabs.close(tab)) {
                    self.activate_tab(controller, next);
                }
            }
            Shortcut::ClipEditor => {
                self.show_detail(DetailTab::Clip);
                self.editor.set_focus(true);
            }
            Shortcut::DevicesTab => self.show_detail(DetailTab::Devices),
            Shortcut::ClipSettings => self.show_clip_settings(),
            Shortcut::NextDetailTab => self.next_detail_tab(),
            Shortcut::DetailArea => {
                let hidden = self.detail_state().hidden;
                self.set_detail_hidden(!hidden);
            }
            Shortcut::KeyboardPiano => self.keyboard.enabled = !self.keyboard.enabled,
            Shortcut::KeysInScale => self.toggle_keys_in_scale(controller),
            Shortcut::Undo => actions.push(HistoryAction::Undo.into()),
            Shortcut::Redo => actions.push(HistoryAction::Redo.into()),
            Shortcut::New => *file_request = Some(FileRequest::New),
            Shortcut::Open => *file_request = Some(FileRequest::Open),
            Shortcut::Save => *file_request = Some(FileRequest::Save),
            Shortcut::SaveAs => *file_request = Some(FileRequest::SaveAs),
            Shortcut::Export => *file_request = Some(FileRequest::ExportWindow),
            Shortcut::LoadFiles => actions.push(DialogAction::Tracks.into()),
            Shortcut::AddAudioTrack => {
                actions.push(TrackAction::Add(NewTrack::Audio, self.selection.track()).into());
            }
            Shortcut::AddSynthTrack => {
                actions.push(TrackAction::AddDefaultMidi(self.selection.track()).into());
            }
            Shortcut::AddInstrument => {
                let goal = SoundGoal::Add(self.selection.track());
                actions.push(ShowAction::ChooseSound(goal).into());
            }
            Shortcut::AddReturn => actions.push(MixerAction::AddReturn.into()),
            Shortcut::AddScene => actions.push(SceneAction::Add.into()),
            Shortcut::StopAllClips => actions.push(SlotAction::StopClips(None).into()),
            Shortcut::BackToArrangement => actions.push(TransportAction::BackToArrangement.into()),
            // The zoom keys belong to the patch graph under the pointer.
            Shortcut::ZoomIn if patch_editor::ask_zoom(ctx, ZoomRequest::In) => {}
            Shortcut::ZoomOut if patch_editor::ask_zoom(ctx, ZoomRequest::Out) => {}
            Shortcut::ZoomToFit if patch_editor::ask_zoom(ctx, ZoomRequest::Fit) => {}
            Shortcut::ZoomToSelection if patch_editor::ask_zoom(ctx, ZoomRequest::Selection) => {}
            Shortcut::ZoomIn => self.arrangement.zoom_in(),
            Shortcut::ZoomOut => self.arrangement.zoom_out(),
            Shortcut::ZoomToFit => self.arrangement.zoom_to_fit(controller),
            Shortcut::ZoomToSelection => self.arrangement.zoom_to_selection(controller),
            Shortcut::CaptureMidi => actions.push(MidiClipAction::Capture.into()),
            Shortcut::AddLocator => {
                actions.push(SongAction::AddLocator(controller.settings().position).into())
            }
            Shortcut::NextLocator => actions.push(SongAction::JumpLocator(true).into()),
            Shortcut::PreviousLocator => actions.push(SongAction::JumpLocator(false).into()),
            Shortcut::NextClip => self.go_to_clip(ctx, controller, true),
            Shortcut::PreviousClip => self.go_to_clip(ctx, controller, false),
            Shortcut::Again => actions.push(Action::Window(WindowAction::Again(false))),
            Shortcut::AgainNext => actions.push(Action::Window(WindowAction::Again(true))),
            Shortcut::Browser => {
                let show = !self.settings.saved().show_browser;
                self.update_settings(move |s| s.show_browser = show);
            }
            Shortcut::Search => {
                self.update_settings(|s| s.show_browser = true);
                self.browser.focus_search();
            }
            Shortcut::Settings => self.settings.toggle(controller),
            Shortcut::Help => self.help.open = !self.help.open,
            Shortcut::Sheet => self.sheet.open = !self.sheet.open,
            Shortcut::Palette => self.palette.toggle(),
            Shortcut::InfoView => {
                let show = !self.settings.saved().show_info;
                self.update_settings(move |s| s.show_info = show);
            }
            Shortcut::Mappings => self.windows.mappings = !self.windows.mappings,
            Shortcut::History => self.windows.history = !self.windows.history,
            Shortcut::ParkNote => self.notes.park(ctx, self.work_place(controller)),
            Shortcut::Notes => self.notes.open = !self.notes.open,
            Shortcut::Dim => actions.push(Action::Window(WindowAction::Listen(
                MonitorAction::Dim(!controller.dim()),
            ))),
            Shortcut::Mono => {
                actions.push(Action::Window(WindowAction::Listen(MonitorAction::Mono(
                    !controller.mono(),
                ))));
            }
            Shortcut::Reference => {
                let on = !controller.hears_reference();
                actions.push(Action::Window(WindowAction::Listen(
                    MonitorAction::Reference(on),
                )));
            }
            Shortcut::AgentPanel => self.show_agent_panel(controller),
            Shortcut::FullScreen => window_state::toggle_fullscreen(ctx),
            Shortcut::LineLight => self.toggle_line_light(ctx),
            Shortcut::InterfaceLarger => self.set_zoom(ctx, |zoom| zoom + ZOOM_STEP),
            Shortcut::InterfaceSmaller => self.set_zoom(ctx, |zoom| zoom - ZOOM_STEP),
            Shortcut::InterfaceReset => self.set_zoom(ctx, |_| 1.0),
        }
    }

    /// Choose an automation for the selected channel, or tell that there is none.
    fn add_automation(&mut self, actions: &mut Vec<Action>) {
        match self.selected_channel() {
            Some(channel) => actions.push(ShowAction::ChooseAutomation(channel).into()),
            None => self.add_notice(Notice {
                kind: NoticeKind::Info,
                text: "Select a track first (click its header), then add the automation.".into(),
            }),
        }
    }

    /// Loop the selection, or tell why it cannot loop.
    fn loop_selection(&mut self, controller: &Controller, actions: &mut Vec<Action>) {
        match self.loop_this(controller) {
            Ok((start, end)) => actions.push(TransportAction::LoopTicks(start, end).into()),
            Err(text) => self.add_notice(Notice {
                kind: NoticeKind::Info,
                text,
            }),
        }
    }

    /// Show the tab `step` places after the active one.
    fn step_tab(&mut self, controller: &Controller, step: isize) {
        let tab = self.tabs.next(self.active_tab(), step);
        self.activate_tab(controller, tab);
    }

    /// Show the settings of the selected clip.
    fn show_clip_settings(&mut self) {
        // The clip editor shows the selected clip: a click selects it.
        if let Some(id) = self.arrangement.selected_clip()
            && self.shown_view() == Some(View::Arrangement)
        {
            self.editor.open(ClipRef::Timeline(id));
        }
        self.show_detail(DetailTab::Clip);
    }

    /// Turn "Keys in scale" on or off, or tell why the project has no scale for it.
    fn toggle_keys_in_scale(&mut self, controller: &Controller) {
        match controller.keys_scale() {
            Ok(_) => self.update_settings(|s| s.keys_in_scale = !s.keys_in_scale),
            Err(reason) => self.add_notice(Notice {
                kind: NoticeKind::Info,
                text: reason.into(),
            }),
        }
    }

    /// Show the agent tab if it is open, else show or hide the agent panel.
    fn show_agent_panel(&mut self, controller: &Controller) {
        if self.tabs.contains(ViewTab::Agent) {
            self.activate_tab(controller, ViewTab::Agent);
        } else {
            self.agents.show_panel = !self.agents.show_panel;
        }
    }
}
