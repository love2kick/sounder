//! The short messages in the view and in the status bar.

use std::time::Duration;

use eframe::egui::{self, LayerId, Order};

use super::SounderApp;
use crate::browser::uses::Uses;
use crate::controller::{ClipRef, Controller, Notice, NoticeKind};
use crate::gui::actions::{
    Action, BrowserAction, HistoryAction, NoteAction, ShowAction, WindowAction,
};
use crate::gui::messages::notice_text;
use crate::gui::theme;

/// The seconds that a toast with a link to a clip or an error stays.
pub(super) const TOAST_SECONDS: f64 = 8.0;

/// The seconds that the message after "Replace the arrangement" stays, with its "Undo".
const REPLACE_TOAST_SECONDS: f64 = 15.0;

/// The seconds after a click in which a message belongs to the clicked widget.
const ACTION_SECONDS: f64 = 0.5;

/// The seconds of the status bar text after an undo or a redo.
const UNDO_NOTE_SECONDS: f64 = 6.0;

/// The seconds of the red frame around the widget of an error.
const FLASH_SECONDS: f64 = 0.5;

/// The space between a toast and the edges of the view, in points.
const TOAST_MARGIN: f32 = 6.0;

/// The largest width of the text of a toast, in points.
const TOAST_WIDTH: f32 = 420.0;

/// The room for the buttons of a toast beside its text, in points.
const TOAST_BUTTONS: f32 = 90.0;

/// The seconds that a toast with information stays.
pub(super) const INFO_TOAST_SECONDS: f64 = 4.0;

/// The time that "Note saved" shows, in seconds: the person goes on with the work.
pub(super) const NOTE_TOAST_SECONDS: f64 = 2.0;

/// A text that shows at the end of the status bar for some seconds.
pub(in crate::gui) struct StatusNote {
    pub(in crate::gui) text: String,
    /// Tells if the text has the color of a warning.
    pub(super) warns: bool,
    /// The time when the text goes away.
    pub(super) until: f64,
}

/// What the "Undo" button of a message takes back.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::gui) enum ToastUndo {
    /// The edit with this number (see [`Controller::last_edit`]). The button goes away
    /// when another edit comes.
    Edit(u64),
    /// The removal of these candidates of the browser. It is not an edit of the project.
    Candidates(Vec<String>),
    /// The removal of these use counts of the browser items.
    BrowserUses(Uses),
    /// The removal of these notes. The undo history has no notes.
    Notes(Vec<sounder_model::ProjectNote>),
}

impl ToastUndo {
    /// Give the action of the button.
    fn action(self) -> Action {
        match self {
            Self::Edit(edit) => Action::History(HistoryAction::UndoEdit(edit)),
            Self::Candidates(keys) => Action::Window(WindowAction::Browser(
                BrowserAction::RestoreCandidates(keys),
            )),
            Self::BrowserUses(uses) => {
                Action::Window(WindowAction::Browser(BrowserAction::RestoreUses(uses)))
            }
            Self::Notes(notes) => Action::Window(WindowAction::Note(NoteAction::Restore(notes))),
        }
    }
}

/// A short message in the view for some seconds.
#[derive(Debug, Clone)]
pub(in crate::gui) struct Toast {
    pub(in crate::gui) text: String,
    pub(in crate::gui) kind: NoticeKind,
    /// The clip that the "Open" link opens, or `None`: then a click opens the messages.
    pub(in crate::gui) clip: Option<ClipRef>,
    /// What the "Undo" button takes back, or `None` for no button.
    pub(in crate::gui) undo: Option<ToastUndo>,
    /// Tells if other messages wait until this toast ends: the "Undo" of a "Replace".
    pub(in crate::gui) hold: bool,
    /// The time when the toast goes away, set in its first frame.
    pub(in crate::gui) until: Option<f64>,
    /// The widget that the action came from, set in the first frame: the toast
    /// shows next to it. `None`: the toast shows at the bottom right of the view.
    pub(in crate::gui) near: Option<egui::Rect>,
}

impl Toast {
    /// Give an information with no text, no button and no place yet.
    fn info() -> Self {
        Self {
            text: String::new(),
            kind: NoticeKind::Info,
            clip: None,
            undo: None,
            hold: false,
            until: None,
            near: None,
        }
    }

    /// The seconds that the toast stays.
    pub(super) fn seconds(&self) -> f64 {
        if self.hold {
            REPLACE_TOAST_SECONDS
        } else if self.clip.is_some() || self.undo.is_some() || self.kind == NoticeKind::Error {
            TOAST_SECONDS
        } else {
            INFO_TOAST_SECONDS
        }
    }
}

/// The toast that shows, the one that waits, and the place of the last click.
#[derive(Default)]
pub(in crate::gui) struct Toasts {
    /// The short message at the bottom right or next to the widget of the action.
    shown: Option<Toast>,
    /// The message that waits for the end of a toast with `hold`.
    next: Option<Toast>,
    /// The widget that got the last click and the time of the click.
    last_click: Option<(egui::Rect, f64)>,
    /// The red frame around the widget of an error and the time when it goes.
    flash: Option<(egui::Rect, f64)>,
}

/// What a click on a toast asks for.
#[derive(Default)]
struct ToastClick {
    /// Close the toast.
    close: bool,
    /// Open the messages.
    open_log: bool,
}

impl Toasts {
    /// Show a toast now, or after the toast that holds its place.
    pub(in crate::gui) fn put(&mut self, toast: Toast) {
        if self.shown.as_ref().is_some_and(|now| now.hold) {
            self.next = Some(toast);
        } else {
            self.shown = Some(toast);
        }
    }

    /// End the toast that shows. The one that waits comes next.
    pub(in crate::gui) fn end(&mut self) {
        self.shown = None;
    }

    /// Let the toast that shows hold its place: other messages wait until it ends.
    pub(super) fn hold(&mut self) {
        if let Some(toast) = &mut self.shown {
            toast.hold = true;
        }
    }

    /// Drop the messages that put removed notes back: another project opened.
    pub(super) fn drop_note_undo(&mut self) {
        for toast in [&mut self.shown, &mut self.next] {
            toast.take_if(|t| matches!(t.undo, Some(ToastUndo::Notes(_))));
        }
    }

    /// Keep the widget that got a click in this frame, for the place of a toast.
    pub(super) fn note_click(&mut self, ctx: &egui::Context) {
        let clicked = ctx.interaction_snapshot(|snapshot| snapshot.clicked);
        if let Some(response) = clicked.and_then(|id| ctx.read_response(id)) {
            self.last_click = Some((response.rect, ctx.input(|input| input.time)));
        }
    }

    /// Show the toast in the `view`, next to the widget of its action or at the bottom
    /// right. Tell if a click opens the messages.
    ///
    /// The toast never leaves the view, so it covers no device panel, transport or status
    /// bar. The "Open" link opens its clip, the "Undo" button takes back its edit. A click
    /// on a toast without them opens the messages. An error gets a red frame around its
    /// widget for a short time.
    pub(super) fn show(
        &mut self,
        ctx: &egui::Context,
        view: egui::Rect,
        controller: &Controller,
        actions: &mut Vec<Action>,
    ) -> bool {
        let now = ctx.input(|input| input.time);
        self.flash_frame(ctx, now);
        self.end_old_undo(controller);
        self.shown = self.shown.take().or_else(|| self.next.take());
        let Some((toast, until)) = self.toast_at(now) else {
            return false;
        };
        let click = show_toast(ctx, view, toast, actions);
        if click.close {
            self.shown = None;
        } else {
            ctx.request_repaint_after(Duration::from_secs_f64(until - now));
        }
        click.open_log
    }

    /// Take the "Undo" of a toast away after the next edit: it takes back only its own edit.
    fn end_old_undo(&mut self, controller: &Controller) {
        if let Some(toast) = &mut self.shown
            && let Some(ToastUndo::Edit(edit)) = toast.undo
            && Some(edit) != controller.last_edit()
        {
            toast.undo = None;
            if toast.hold {
                self.shown = None;
            }
        }
    }

    /// Give the toast that shows at the time `now` with its end. The first frame of a toast
    /// sets its place and its end.
    fn toast_at(&mut self, now: f64) -> Option<(Toast, f64)> {
        let toast = self.shown.as_mut()?;
        if toast.until.is_none() {
            toast.near = self
                .last_click
                .filter(|(_, time)| now - time <= ACTION_SECONDS)
                .map(|(rect, _)| rect);
            if let (Some(rect), NoticeKind::Error) = (toast.near, toast.kind) {
                self.flash = Some((rect, now + FLASH_SECONDS));
            }
        }
        let until = *toast.until.get_or_insert(now + toast.seconds());
        if until <= now {
            self.shown = None;
            return None;
        }
        Some((toast.clone(), until))
    }

    /// Paint the red frame around the widget of the last error while it lasts.
    fn flash_frame(&mut self, ctx: &egui::Context, now: f64) {
        let Some((rect, until)) = self.flash else {
            return;
        };
        if until <= now {
            self.flash = None;
            return;
        }
        let painter = ctx.layer_painter(LayerId::new(
            Order::Foreground,
            egui::Id::unique("error frame"),
        ));
        painter.rect_stroke(
            rect.expand(2.0),
            3.0,
            egui::Stroke::new(2.0, theme::Palette::of_ctx(ctx).error),
            egui::StrokeKind::Outside,
        );
        ctx.request_repaint_after(Duration::from_secs_f64(until - now));
    }
}

/// The access of the window tests.
#[cfg(test)]
impl Toasts {
    /// The toast that shows.
    pub(in crate::gui) fn shown(&self) -> Option<&Toast> {
        self.shown.as_ref()
    }

    /// Give the toast that shows, and end it. Only the tests of the plugin windows use it:
    /// it has the conditions of their modules.
    #[cfg(any(target_os = "linux", windows))]
    pub(in crate::gui) fn take(&mut self) -> Option<Toast> {
        self.shown.take()
    }

    /// Set the widget and the time of the last click.
    pub(in crate::gui) fn put_click(&mut self, widget: egui::Rect, time: f64) {
        self.last_click = Some((widget, time));
    }
}

impl SounderApp {
    /// Show `text` at the end of the status bar for some seconds.
    pub(super) fn tell(&mut self, ctx: &egui::Context, text: String, warns: bool) {
        let until = ctx.input(|input| input.time) + UNDO_NOTE_SECONDS;
        self.status_note = Some(StatusNote { text, warns, until });
    }

    /// Keep a message in the log and show it as a toast. A result that no
    /// person waits for goes into the log only.
    pub(in crate::gui) fn add_notice(&mut self, notice: Notice) {
        if notice.kind == NoticeKind::Log {
            self.log.push(notice);
            return;
        }
        if notice.kind == NoticeKind::Error {
            // The status bar shows the new error, not the text of an undo.
            self.status_note = None;
        }
        self.toasts.put(Toast {
            text: notice.text.clone(),
            kind: notice.kind,
            ..Toast::info()
        });
        self.log.push(notice);
    }

    /// Keep the message of an error in the log and show it.
    pub(super) fn add_error(&mut self, text: String) {
        self.add_notice(Notice {
            kind: NoticeKind::Error,
            text,
        });
    }

    /// Show a short message with an "Open" link to a clip for some seconds.
    pub(super) fn show_toast(&mut self, text: String, clip: ClipRef) {
        self.toasts.put(Toast {
            text,
            clip: Some(clip),
            ..Toast::info()
        });
    }

    /// Show the result of an edit with an "Undo" button for exactly this edit.
    pub(super) fn show_done(&mut self, controller: &Controller, text: String) {
        self.toasts.put(Toast {
            text,
            undo: controller.last_edit().map(ToastUndo::Edit),
            ..Toast::info()
        });
    }
}

/// Give the pivot and the position of a toast next to the widget `rect` in the free
/// `room` of the view: under the widget, or over it when the widget is near the bottom.
/// For a widget outside the view, it is the nearest place in the room.
pub(super) fn toast_place(rect: egui::Rect, room: egui::Rect) -> (egui::Align2, egui::Pos2) {
    // The room that a toast of two lines needs under the widget.
    const HEIGHT: f32 = 80.0;
    let gap = egui::vec2(0.0, 4.0);
    if rect.bottom() + HEIGHT > room.bottom() {
        let position = rect.left_top() - gap;
        (egui::Align2::LEFT_BOTTOM, room.clamp(position))
    } else {
        let position = rect.left_bottom() + gap;
        (egui::Align2::LEFT_TOP, room.clamp(position))
    }
}

/// Show a toast in the free room of the `view`.
fn show_toast(
    ctx: &egui::Context,
    view: egui::Rect,
    toast: Toast,
    actions: &mut Vec<Action>,
) -> ToastClick {
    let room = view.shrink(TOAST_MARGIN);
    let (pivot, position) = match toast.near {
        Some(rect) => toast_place(rect, room),
        None => (egui::Align2::RIGHT_BOTTOM, room.right_bottom()),
    };
    let area = egui::Area::new(egui::Id::unique("toast"))
        .order(Order::Foreground)
        .pivot(pivot)
        .fixed_pos(position)
        .constrain_to(room);
    let mut click = ToastClick::default();
    area.show(ctx, |ui| {
        let frame = egui::Frame::popup(ui.style());
        let inner = room.size() - frame.total_margin().sum();
        frame.show(ui, |ui| {
            // A long text scrolls in a low view: the buttons stay in the view. No
            // `horizontal`: its height of one row is the most for a scroll area.
            ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
                click = toast_row(ui, inner, toast, actions);
            });
        });
    });
    click
}

/// Show the text and the buttons of a toast in a room of the size `inner`.
fn toast_row(
    ui: &mut egui::Ui,
    inner: egui::Vec2,
    toast: Toast,
    actions: &mut Vec<Action>,
) -> ToastClick {
    let mut click = ToastClick::default();
    let notice = Notice {
        kind: toast.kind,
        text: toast.text,
    };
    let palette = theme::Palette::of_ui(ui);
    let text = egui::Label::new(notice_text(&notice, &palette)).wrap();
    let label = egui::ScrollArea::vertical()
        .max_width(TOAST_WIDTH.min(inner.x - TOAST_BUTTONS))
        .max_height(inner.y)
        .min_scrolled_height(0.0)
        .show(ui, |ui| ui.add(text.sense(egui::Sense::click())))
        .inner;
    match (toast.clip, toast.undo) {
        (Some(clip), _) => {
            if ui.link("Open").clicked() {
                actions.push(ShowAction::Editor(clip).into());
                click.close = true;
            }
        }
        (None, Some(undo)) => {
            if ui.button("Undo").clicked() {
                actions.push(undo.action());
                click.close = true;
            }
        }
        (None, None) => {
            if label.on_hover_text("Click to see all messages").clicked() {
                click.open_log = true;
                click.close = true;
            }
        }
    }
    click.close |= ui.small_button("×").clicked();
    click
}
