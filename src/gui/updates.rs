//! The check for a new version in the window: the question of the first start, the line about
//! a new version, its text and "Check now" in the Help window.
//!
//! The question and the line are small and lie over the bottom left corner of the view. They
//! move no control and take no keys. The request runs on its own thread, and the end of the
//! program does not wait for it.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use eframe::egui::{self, Align2, Label, OpenUrl, RichText, Ui};

use super::info::Hint;
use super::theme::Palette;
use super::ui_driver::person_only;
use crate::updates::{Release, UpdateChoices, Version, today};

/// The title of the window with the text of the new version.
pub const TITLE: &str = "New version";

/// Why a run cannot ask for a new version.
pub const NO_REQUESTS: &str =
    "Check now: this run of Sounder sends no requests (--no-audio or a screenshot)";

/// The space between the line and the edges of the view, in points.
const MARGIN: f32 = 6.0;

/// Gives the latest release. The window uses the request to GitHub, a test its own answer.
pub type Ask = Arc<dyn Fn() -> Result<Release, String> + Send + Sync>;

/// The state of the check for a new version.
pub struct UpdatesUi {
    /// The request, or `None` in a run that sends no requests.
    ask: Option<Ask>,
    /// Tells if the check of the start has not run in this run.
    start_check: bool,
    /// The answer of the check that runs now.
    answer: Option<Receiver<Result<Release, String>>>,
    /// Tells if a person waits for the answer.
    by_person: bool,
    /// The newer version that the check found.
    found: Option<Release>,
    /// Tells if the line about the new version shows.
    line: bool,
    /// Tells if the window with the text of the new version is open.
    pub notes_open: bool,
    /// The result of "Check now" for the Help window. `true` marks an error.
    result: Option<(bool, String)>,
}

impl UpdatesUi {
    /// Make the state for a run of the window. It sends requests if `online` is `true` and the
    /// run is not for a screenshot.
    pub fn for_run(online: bool) -> Self {
        let screenshot = std::env::var_os("SOUNDER_SCREENSHOT").is_some();
        Self::new((online && !screenshot).then(|| Arc::new(Release::latest) as Ask))
    }

    /// Make the state with the request `ask`. Without a request, nothing shows.
    pub fn new(ask: Option<Ask>) -> Self {
        Self {
            start_check: ask.is_some(),
            ask,
            answer: None,
            by_person: false,
            found: None,
            line: false,
            notes_open: false,
            result: None,
        }
    }

    /// Show the question or the line in the `view`, and the window with the text. Start the
    /// check of the start when it is due. The answers of the user go into `choices`.
    pub fn show(&mut self, ctx: &egui::Context, view: egui::Rect, choices: &mut UpdateChoices) {
        self.take_answer(choices);
        if self.start_check && choices.allowed == Some(true) {
            self.start_check = false;
            if choices.is_due(today()) {
                self.check(ctx, choices);
            }
        }
        if self.start_check && choices.allowed.is_none() {
            corner(ctx, view, |ui| question(ui, choices));
        } else if let Some(release) = self.found.as_ref().filter(|_| self.line) {
            let version = release.version;
            corner(ctx, view, |ui| self.version_line(ui, version, choices));
        }
        self.notes_window(ctx);
    }

    /// Show "Check now" and the result of the check in one row.
    pub fn check_row(&mut self, ui: &mut Ui, choices: &mut UpdateChoices) {
        let button = ui
            .add_enabled(self.ask.is_some(), egui::Button::new("Check now"))
            .why(NO_REQUESTS)
            .hint(
                "Ask GitHub now if there is a new version of Sounder. The request has no data \
                 about you or this computer.",
            );
        if button.clicked() {
            self.check_now(ui.ctx(), choices);
        }
        let (error, text) = match &self.result {
            _ if self.by_person => (false, "Checking…"),
            Some((error, text)) => (*error, text.as_str()),
            None => return,
        };
        let mut shown = RichText::new(text);
        if error {
            shown = shown.color(Palette::of_ui(ui).error);
        }
        ui.add(Label::new(shown).truncate()).hint(text);
    }

    /// Tell if this run can ask for a new version.
    pub fn online(&self) -> bool {
        self.ask.is_some()
    }

    /// Ask now, because the person wants it. [`Self::check_row`] shows the answer.
    pub fn check_now(&mut self, ctx: &egui::Context, choices: &mut UpdateChoices) {
        self.by_person = true;
        self.result = None;
        if self.answer.is_none() {
            self.check(ctx, choices);
        }
    }

    /// Start a check on its own thread.
    fn check(&mut self, ctx: &egui::Context, choices: &mut UpdateChoices) {
        let Some(ask) = self.ask.clone() else {
            return;
        };
        // The day counts from the request on: without a network there is no new try today.
        choices.last_day = today();
        let (sender, answer) = mpsc::channel();
        let ctx = ctx.clone();
        let thread = std::thread::Builder::new()
            .name("sounder-updates".into())
            .spawn(move || {
                // Nobody waits for the answer after the window closed.
                let _ = sender.send(ask());
                ctx.request_repaint();
            });
        if let Err(error) = thread {
            tracing::warn!(%error, "Cannot start the thread for the new version");
        }
        // Without a thread the channel is closed: the next frame tells it.
        self.answer = Some(answer);
    }

    /// Take the answer of the check if it is there.
    fn take_answer(&mut self, choices: &UpdateChoices) {
        let answer = match self.answer.as_ref().map(Receiver::try_recv) {
            None | Some(Err(TryRecvError::Empty)) => return,
            Some(Ok(answer)) => answer,
            Some(Err(TryRecvError::Disconnected)) => Err("The check stopped.".to_owned()),
        };
        self.answer = None;
        let by_person = std::mem::take(&mut self.by_person);
        let result = match answer {
            Ok(release) if release.version > Version::current() => {
                let version = release.version.to_string();
                self.line = by_person || choices.skipped != version;
                self.found = Some(release);
                (false, format!("Version {version} is available."))
            }
            Ok(_) => (
                false,
                format!("Sounder {} is the newest version.", Version::current()),
            ),
            Err(text) => (true, text),
        };
        if by_person {
            self.result = Some(result);
        } else {
            tracing::debug!(result = result.1, "The check for a new version ended");
        }
    }

    /// Show the line about the new version.
    fn version_line(&mut self, ui: &mut Ui, version: Version, choices: &mut UpdateChoices) {
        ui.label(format!("Version {version} is available"));
        if ui
            .button("What's new")
            .hint("Show the text of the new version")
            .clicked()
        {
            self.notes_open = true;
        }
        page_button(ui, version);
        if ui
            .button("Skip this version")
            .hint("Show no line for this version again. The next version shows a line.")
            .clicked()
        {
            choices.skipped = version.to_string();
            self.line = false;
        }
        if ui
            .small_button("×")
            .hint("Close the line. The check of another day shows it again.")
            .clicked()
        {
            self.line = false;
        }
    }

    /// Show the window with the text of the new version while it is open.
    fn notes_window(&mut self, ctx: &egui::Context) {
        let Some(release) = self.found.as_ref().filter(|_| self.notes_open) else {
            self.notes_open = false;
            return;
        };
        let height = (ctx.content_rect().height() - 160.0).max(120.0);
        egui::Window::new(TITLE)
            .open(&mut self.notes_open)
            .collapsible(false)
            .default_width(520.0)
            .pivot(Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .show(ctx, |ui| {
                ui.heading(format!("Sounder {}", release.version));
                egui::ScrollArea::vertical()
                    .max_height(height.min(420.0))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        // A label makes no links and no pictures from the text of the release.
                        ui.add(Label::new(&release.notes).wrap());
                    });
                ui.separator();
                person_only(ui, |ui| page_button(ui, release.version));
            });
    }
}

/// Show the question of the first start.
fn question(ui: &mut Ui, choices: &mut UpdateChoices) {
    ui.label("Check for a new version of Sounder one time each day?")
        .hint(
            "At the start, Sounder asks GitHub for the number of the latest version. The \
             request has no data about you or this computer. Sounder downloads and installs \
             nothing.",
        );
    for (label, allowed, hint) in [
        ("Yes", true, "Check now, then at the start on each new day"),
        ("No", false, "Send no request. Sounder does not ask again."),
    ] {
        if ui
            .button(label)
            .hint(format!("{hint} Settings → General changes this."))
            .clicked()
        {
            choices.allowed = Some(allowed);
        }
    }
}

/// Show the button that opens the release page in the browser of the system.
fn page_button(ui: &mut Ui, version: Version) {
    let page = version.page();
    if ui
        .button("Open the download page")
        .hint(format!("Open {page} in the browser of the system"))
        .clicked()
    {
        ui.ctx().open_url(OpenUrl::new_tab(page));
    }
}

/// Show a row of controls over the bottom left corner of the `view`. Agents cannot use it.
fn corner(ctx: &egui::Context, view: egui::Rect, show: impl FnOnce(&mut Ui)) {
    let room = view.shrink(MARGIN);
    // The toasts are at the right and over it.
    egui::Area::new(egui::Id::unique("updates"))
        .order(egui::Order::Middle)
        .pivot(Align2::LEFT_BOTTOM)
        .fixed_pos(room.left_bottom())
        .constrain_to(room)
        .show(ctx, |ui| {
            let frame = egui::Frame::popup(ui.style());
            ui.set_max_width(room.width() - frame.total_margin().sum().x);
            frame.show(ui, |ui| {
                person_only(ui, |ui| ui.horizontal_wrapped(show));
            });
        });
}
