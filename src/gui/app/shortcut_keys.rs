//! What each global shortcut does.

use eframe::egui;
use sounder_engine::Source;

use super::SounderApp;
use super::tabs_view::View;
use crate::controller::{ClipRef, Controller, NewTrack, Notice, NoticeKind};
use crate::gui::actions::Action;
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
                actions.push(Action::Stop);
            }
            Shortcut::PlayStop => actions.push(Action::PlayStart),
            Shortcut::JumpBack if self.view_source(controller) == Source::Grid => {
                self.shortcut(ctx, Shortcut::PlayStop, controller, actions, file_request);
            }
            Shortcut::JumpBack => self.jump_back(controller, actions),
            Shortcut::ToStart => actions.push(Action::ToStart),
            Shortcut::Record => actions.push(Action::Record),
            Shortcut::AutomationWrite => {
                actions.push(Action::AutomationWrite(!controller.automation_write()));
            }
            Shortcut::AddAutomation => match self.selected_channel() {
                Some(channel) => actions.push(Action::ChooseAutomation(channel)),
                None => self.add_notice(Notice {
                    kind: NoticeKind::Info,
                    text: "Select a track first (click its header), then add the automation."
                        .into(),
                }),
            },
            Shortcut::Metronome => actions.push(Action::Metronome(!settings.metronome)),
            Shortcut::Loop => actions.push(Action::LoopEnabled(!settings.loop_enabled)),
            Shortcut::LoopThis => match self.loop_this(controller) {
                Ok((start, end)) => actions.push(Action::LoopTicks(start, end)),
                Err(text) => self.add_notice(Notice {
                    kind: NoticeKind::Info,
                    text,
                }),
            },
            Shortcut::NextView => self.activate_tab(controller, self.view.next().tab()),
            Shortcut::NextTab | Shortcut::PreviousTab => {
                let step = if shortcut == Shortcut::NextTab { 1 } else { -1 };
                let tab = self.tabs.next(self.active_tab(), step);
                self.activate_tab(controller, tab);
            }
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
            Shortcut::ClipSettings => {
                // The clip editor shows the selected clip: a click selects it.
                if let Some(id) = self.arrangement.selected_clip()
                    && self.shown_view() == Some(View::Arrangement)
                {
                    self.editor.open(ClipRef::Timeline(id));
                }
                self.show_detail(DetailTab::Clip);
            }
            Shortcut::NextDetailTab => {
                self.next_detail_tab();
            }
            Shortcut::DetailArea => {
                let hidden = self.detail_state().hidden;
                self.set_detail_hidden(!hidden);
            }
            Shortcut::KeyboardPiano => self.keyboard.enabled = !self.keyboard.enabled,
            Shortcut::KeysInScale => match controller.keys_scale() {
                Ok(_) => self.update_settings(|s| s.keys_in_scale = !s.keys_in_scale),
                Err(reason) => self.add_notice(Notice {
                    kind: NoticeKind::Info,
                    text: reason.into(),
                }),
            },
            Shortcut::Undo => actions.push(Action::Undo),
            Shortcut::Redo => actions.push(Action::Redo),
            Shortcut::New => *file_request = Some(FileRequest::New),
            Shortcut::Open => *file_request = Some(FileRequest::Open),
            Shortcut::Save => *file_request = Some(FileRequest::Save),
            Shortcut::SaveAs => *file_request = Some(FileRequest::SaveAs),
            Shortcut::Export => *file_request = Some(FileRequest::ExportWindow),
            Shortcut::LoadFiles => actions.push(Action::OpenFileDialog),
            Shortcut::AddAudioTrack => {
                actions.push(Action::AddTrack(NewTrack::Audio, self.selected_track));
            }
            Shortcut::AddSynthTrack => {
                actions.push(Action::AddDefaultMidiTrack(self.selected_track));
            }
            Shortcut::AddInstrument => {
                let goal = SoundGoal::Add(self.selected_track);
                actions.push(Action::ChooseSound(goal));
            }
            Shortcut::AddReturn => actions.push(Action::AddReturn),
            Shortcut::AddScene => actions.push(Action::AddScene),
            Shortcut::StopAllClips => actions.push(Action::StopClips(None)),
            Shortcut::BackToArrangement => actions.push(Action::BackToArrangement),
            // The zoom keys belong to the patch graph under the pointer.
            Shortcut::ZoomIn if patch_editor::ask_zoom(ctx, ZoomRequest::In) => {}
            Shortcut::ZoomOut if patch_editor::ask_zoom(ctx, ZoomRequest::Out) => {}
            Shortcut::ZoomToFit if patch_editor::ask_zoom(ctx, ZoomRequest::Fit) => {}
            Shortcut::ZoomToSelection if patch_editor::ask_zoom(ctx, ZoomRequest::Selection) => {}
            Shortcut::ZoomIn => self.arrangement.zoom_in(),
            Shortcut::ZoomOut => self.arrangement.zoom_out(),
            Shortcut::ZoomToFit => self.arrangement.zoom_to_fit(controller),
            Shortcut::ZoomToSelection => self.arrangement.zoom_to_selection(controller),
            Shortcut::CaptureMidi => actions.push(Action::CaptureMidi),
            Shortcut::AddLocator => {
                actions.push(Action::AddLocator(controller.settings().position))
            }
            Shortcut::NextLocator => actions.push(Action::JumpLocator(true)),
            Shortcut::PreviousLocator => actions.push(Action::JumpLocator(false)),
            Shortcut::NextClip => self.go_to_clip(ctx, controller, true),
            Shortcut::PreviousClip => self.go_to_clip(ctx, controller, false),
            Shortcut::Again => actions.push(Action::Again(false)),
            Shortcut::AgainNext => actions.push(Action::Again(true)),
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
            Shortcut::Palette => self.palette.toggle(),
            Shortcut::InfoView => {
                let show = !self.settings.saved().show_info;
                self.update_settings(move |s| s.show_info = show);
            }
            Shortcut::Mappings => self.show_mappings = !self.show_mappings,
            Shortcut::History => self.show_history = !self.show_history,
            Shortcut::ParkNote => self.notes.park(ctx, self.work_place(controller)),
            Shortcut::Notes => self.notes.open = !self.notes.open,
            Shortcut::Dim => actions.push(Action::Listen(MonitorAction::Dim(!controller.dim()))),
            Shortcut::Mono => {
                actions.push(Action::Listen(MonitorAction::Mono(!controller.mono())));
            }
            Shortcut::Reference => {
                let on = !controller.hears_reference();
                actions.push(Action::Listen(MonitorAction::Reference(on)));
            }
            Shortcut::AgentPanel => {
                if self.tabs.contains(ViewTab::Agent) {
                    self.activate_tab(controller, ViewTab::Agent);
                } else {
                    self.agents.show_panel = !self.agents.show_panel;
                }
            }
            Shortcut::FullScreen => window_state::toggle_fullscreen(ctx),
            Shortcut::LineLight => self.toggle_line_light(ctx),
            Shortcut::InterfaceLarger => self.set_zoom(ctx, |zoom| zoom + ZOOM_STEP),
            Shortcut::InterfaceSmaller => self.set_zoom(ctx, |zoom| zoom - ZOOM_STEP),
            Shortcut::InterfaceReset => self.set_zoom(ctx, |_| 1.0),
        }
    }
}
