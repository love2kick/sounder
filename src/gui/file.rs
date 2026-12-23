//! The File menu and the project windows: the export settings, the versions
//! of the project, the question about unsaved changes, the recovery after a
//! crash and the missing files.
//!
//! These views give requests. The window does the requests: it opens the file
//! dialogs and calls the controller.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Ui};
use sounder_io::export::{FileType, WavFormat};
use sounder_io::mp3::{MP3_RATES, Mp3Bitrate};

use crate::gui::info::Hint;
use crate::project_io::{
    ExportContent, ExportRange, LUFS_RANGE, LoudnessTarget, Mp3Options, TRUE_PEAK_RANGE,
};

/// The longest export tail in seconds.
const MAX_TAIL_SECONDS: f64 = 60.0;

/// A request from the File menu.
#[derive(Debug, Clone, PartialEq)]
pub enum FileRequest {
    /// Start a new empty project.
    New,
    /// Choose a project file and open it.
    Open,
    /// Open a recent project.
    OpenPath(PathBuf),
    /// Save the project to its file, or choose a file.
    Save,
    /// Choose a new file and save the project to it.
    SaveAs,
    /// Choose a new file, copy the audio files next to it and save.
    Collect,
    /// Show the export settings.
    ExportWindow,
    /// Start a new project from a template file.
    NewFromTemplate(PathBuf),
    /// Ask for a name and save the project as a template.
    SaveTemplate,
    /// Choose audio and MIDI files and load them into new tracks.
    LoadFiles,
    /// Open or close the MIDI window.
    MidiWindow,
    /// Show the versions of the project file.
    Versions,
}

/// An action that waits for the answer about unsaved changes.
#[derive(Debug, Clone, PartialEq)]
pub enum Pending {
    /// Close the window.
    Close,
    /// Start a new project.
    New,
    /// Open a project: this file, or a file from the dialog (`None`).
    Open(Option<PathBuf>),
    /// Start a new project from a template file.
    Template(PathBuf),
    /// Open a version of the project as a copy.
    Version(PathBuf),
}

/// The answer about unsaved changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// Save, then continue.
    Save,
    /// Continue without a save.
    Discard,
    /// Do not continue.
    Cancel,
}

/// An answer in the window of missing files.
#[derive(Debug, Clone, PartialEq)]
pub enum MissingAnswer {
    /// Choose another file for this file.
    Relink(PathBuf),
    /// Forget the missing files. Their clips stay silent.
    Skip,
}

/// The range choice of the export window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RangeChoice {
    /// The arrangement.
    #[default]
    Arrangement,
    /// The loop range.
    Loop,
    /// The bars of [`ExportForm::bars`].
    Bars,
}

/// The export settings.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportForm {
    /// Tells if the export window is open.
    pub open: bool,
    /// The file type.
    pub file_type: FileType,
    /// The sample format.
    pub format: WavFormat,
    /// Tells if integer formats get dither.
    pub dither: bool,
    /// The range choice.
    pub range: RangeChoice,
    /// The first and the last bar of the bar range (from 1).
    pub bars: (u64, u64),
    /// The tail after the range in seconds.
    pub tail_seconds: f64,
    /// What the export renders.
    pub content: ExportContent,
    /// The MP3 settings.
    pub mp3: Mp3Options,
    /// Tells if the export has a loudness target.
    pub to_target: bool,
    /// The loudness target. It keeps its values while it is off.
    pub target: LoudnessTarget,
}

impl Default for ExportForm {
    fn default() -> Self {
        Self {
            open: false,
            file_type: FileType::default(),
            format: WavFormat::default(),
            dither: false,
            range: RangeChoice::default(),
            bars: (1, 4),
            tail_seconds: crate::console::DEFAULT_EXPORT_TAIL,
            content: ExportContent::default(),
            mp3: Mp3Options::default(),
            to_target: false,
            target: LoudnessTarget::default(),
        }
    }
}

impl ExportForm {
    /// The loudness target of the export. Session clips have none.
    pub fn target(&self) -> Option<LoudnessTarget> {
        (self.to_target && self.content != ExportContent::SessionClips).then_some(self.target)
    }

    /// The export range of the form.
    pub fn range(&self) -> ExportRange {
        match self.range {
            RangeChoice::Arrangement => ExportRange::Arrangement,
            RangeChoice::Loop => ExportRange::Loop,
            RangeChoice::Bars => ExportRange::Bars(self.bars.0, self.bars.1.max(self.bars.0)),
        }
    }
}

/// The state of the file views.
#[derive(Debug, Default)]
pub struct FileUi {
    /// The export settings.
    pub export: ExportForm,
    /// The action that waits for the answer about unsaved changes.
    pub pending: Option<Pending>,
    /// Tells if the window can close without the question about unsaved changes.
    pub allow_close: bool,
    /// The last window title.
    pub title: String,
    /// The recent projects, read when the menu opens.
    pub recent: Vec<PathBuf>,
    /// The templates, read when the menu opens.
    pub templates: Vec<PathBuf>,
    /// The name in the "Save as template" window while it is open.
    pub template_name: Option<String>,
    /// The files of the "Versions" window while it is open.
    pub versions: Option<Versions>,
}

/// The files of the "Versions" window, the newest first.
#[derive(Debug)]
pub struct Versions {
    /// The versions of the project file: one for each save.
    pub saves: Vec<PathBuf>,
    /// The copies of all projects from before "Replace the arrangement".
    pub copies: Vec<PathBuf>,
}

/// Give the window title: the project name, with `*` for unsaved changes.
pub fn title(name: &str, dirty: bool) -> String {
    let mark = if dirty { " *" } else { "" };
    format!("{name}{mark} — Sounder")
}

/// Show the File menu, then the menus of `more` in the same menu bar. Gives
/// the request of a clicked File item.
pub fn menu(ui: &mut Ui, file: &mut FileUi, more: impl FnOnce(&mut Ui)) -> Option<FileRequest> {
    let mut request = None;
    egui::MenuBar::new().ui(ui, |ui| {
        let response = ui.menu_button("File", |ui| {
            ui.menu_button("New from template", |ui| {
                if file.templates.is_empty() {
                    ui.weak("No templates. Use \"Save as template…\".");
                }
                for path in &file.templates {
                    if ui
                        .button(template_label(path))
                        .hint(path.display().to_string())
                        .clicked()
                    {
                        request = Some(FileRequest::NewFromTemplate(path.clone()));
                    }
                }
            });
            let mut item = |ui: &mut Ui, label: &str, shortcut: &str, value: FileRequest| {
                let button = egui::Button::new(label).shortcut_text(shortcut);
                if ui.add(button).clicked() {
                    request = Some(value);
                }
            };
            item(ui, "New", "Ctrl+N", FileRequest::New);
            item(ui, "Open…", "Ctrl+O", FileRequest::Open);
            ui.menu_button("Open recent", |ui| {
                if file.recent.is_empty() {
                    ui.weak("No recent projects");
                }
                for path in &file.recent {
                    if ui
                        .button(path_label(path))
                        .hint(path.display().to_string())
                        .clicked()
                    {
                        request = Some(FileRequest::OpenPath(path.clone()));
                    }
                }
            });
            ui.separator();
            let mut item = |ui: &mut Ui, label: &str, shortcut: &str, value: FileRequest| {
                let button = egui::Button::new(label).shortcut_text(shortcut);
                if ui.add(button).clicked() {
                    request = Some(value);
                }
            };
            item(ui, "Save", "Ctrl+S", FileRequest::Save);
            item(ui, "Save as…", "Ctrl+Shift+S", FileRequest::SaveAs);
            item(ui, "Collect and save…", "", FileRequest::Collect);
            item(ui, "Save as template…", "", FileRequest::SaveTemplate);
            item(ui, "Versions…", "", FileRequest::Versions);
            ui.separator();
            item(ui, "Load files…", "Ctrl+I", FileRequest::LoadFiles);
            item(ui, "Export…", "Ctrl+Shift+R", FileRequest::ExportWindow);
            ui.separator();
            item(ui, "MIDI…", "", FileRequest::MidiWindow);
        });
        if response.response.clicked() {
            file.recent = crate::project_io::recent_projects();
            file.templates = crate::project_io::templates();
        }
        more(ui);
    });
    request
}

/// Give the file name of a path for a menu, or the full path.
fn path_label(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// Give the name of a template for a menu: the file name without the extension.
fn template_label(path: &Path) -> String {
    path.file_stem().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// Show the "Versions" window: the saved versions of the project file, and the copies from
/// before "Replace the arrangement", the newest first. Gives the file that the user
/// opens as a copy.
pub fn versions_window(ctx: &egui::Context, versions: &mut Option<Versions>) -> Option<PathBuf> {
    let mut result = None;
    let mut open = versions.is_some();
    if let Some(Versions { saves, copies }) = versions.as_ref() {
        egui::Window::new("Versions")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.strong("Saves of this project");
                if saves.is_empty() {
                    ui.label("No versions yet. Each save of the project keeps a version.");
                } else {
                    ui.label(format!(
                        "Each save keeps a version, at most {}. A version opens as a copy: \
                         the project file does not change.",
                        crate::project_io::MAX_BACKUPS
                    ));
                    file_rows(ui, saves, crate::project_io::backup_label, &mut result);
                }
                ui.add_space(8.0);
                ui.strong("Before \"Replace the arrangement\"");
                ui.label(format!(
                    "\"Make song\" keeps the full project here before it replaces an \
                     arrangement, at most {} for all projects.",
                    crate::project_io::MAX_REPLACE_COPIES
                ));
                let label = |path: &Path| {
                    crate::project_io::replace_copy_label(path).unwrap_or_else(|| path_label(path))
                };
                file_rows(ui, copies, label, &mut result);
            });
    }
    if !open || result.is_some() {
        *versions = None;
    }
    result
}

/// Show a row for each file: its label and a button that puts it into `result`.
fn file_rows(
    ui: &mut Ui,
    files: &[PathBuf],
    label: impl Fn(&Path) -> String,
    result: &mut Option<PathBuf>,
) {
    let id = files.first();
    egui::ScrollArea::vertical()
        .id_salt(id)
        .max_height(220.0)
        .show(ui, |ui| {
            for path in files {
                ui.horizontal(|ui| {
                    ui.label(label(path)).hint(path.display().to_string());
                    if ui.button("Open as copy").clicked() {
                        *result = Some(path.clone());
                    }
                });
            }
        });
}

/// Show the "Save as template" window. Gives the name when the user pushes "Save".
pub fn template_window(ctx: &egui::Context, name: &mut Option<String>) -> Option<String> {
    let mut result = None;
    let mut close = false;
    if let Some(text) = name.as_mut() {
        egui::Modal::new(egui::Id::unique("save-template")).show(ctx, |ui| {
            ui.heading("Save as template");
            ui.label("The template keeps the tracks, devices, clips and settings of this project.");
            ui.horizontal(|ui| {
                ui.label("Name");
                ui.text_edit_singleline(text).request_focus();
            });
            let mut default = text == crate::project_io::DEFAULT_TEMPLATE;
            if ui
                .checkbox(
                    &mut default,
                    "Use it for each new project (the name \"Default\")",
                )
                .changed()
            {
                *text = if default {
                    crate::project_io::DEFAULT_TEMPLATE.to_owned()
                } else {
                    String::new()
                };
            }
            ui.horizontal(|ui| {
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.button("Save").clicked() || enter) && !text.trim().is_empty() {
                    result = Some(text.trim().to_owned());
                    close = true;
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
    }
    if close {
        *name = None;
    }
    result
}

/// A button of the export window that the user pushed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportClick {
    /// "Export": start with the default file, without a file dialog.
    Export,
    /// "Choose a file…": choose the file and start.
    Start,
    /// "Show in folder": open the folder of the last export in the file manager.
    ShowFolder,
    /// "Cancel": stop the running export.
    Cancel,
    /// "MIDI file…": choose the file of the arrangement MIDI export.
    Midi,
}

/// Show the export window. Gives the button that the user pushed, or `None`.
///
/// `running` is the progress of a running export (0 to 1), or `None`.
/// `last` is the loudness of the last mix export, or `None`. `last_target`
/// tells what the loudness target of the last export did.
/// `default_file` is the file of "Export", `last_file` the first file of the
/// last finished export. `threads` is the thread count of an export.
#[expect(
    clippy::too_many_arguments,
    reason = "the window shows the form, the running export and the last one"
)]
pub fn export_window(
    ctx: &egui::Context,
    form: &mut ExportForm,
    running: Option<f32>,
    last: Option<sounder_engine::Loudness>,
    last_target: Option<&str>,
    silent_pads: Option<&str>,
    default_file: &std::path::Path,
    last_file: Option<&std::path::Path>,
    threads: usize,
) -> Option<ExportClick> {
    let mut click = None;
    let mut open = form.open;
    egui::Window::new("Export")
        .open(&mut open)
        .resizable(false)
        .collapsible(false)
        .show(ctx, |ui| {
            egui::Grid::new("export").num_columns(2).show(ui, |ui| {
                ui.label("File type");
                ui.horizontal(|ui| {
                    for file_type in FileType::ALL {
                        ui.selectable_value(&mut form.file_type, file_type, file_type.to_string());
                    }
                });
                ui.end_row();
                if form.file_type == FileType::Mp3 {
                    let to_target = form.target().is_some();
                    mp3_rows(ui, &mut form.mp3, to_target);
                } else {
                    sample_rows(ui, form);
                }
                ui.label("Files");
                ui.vertical(|ui| {
                    ui.radio_value(&mut form.content, ExportContent::Mix, "The mix");
                    ui.radio_value(
                        &mut form.content,
                        ExportContent::Stems,
                        "One file for each track (stems)",
                    )
                    .hint(
                        "Stems have no master effects and no limiter: together they give the mix",
                    );
                    ui.radio_value(
                        &mut form.content,
                        ExportContent::SessionClips,
                        "One file for each session clip",
                    )
                    .hint(
                        "Each clip of the Session view plays one time with the effects of its track",
                    );
                });
                ui.end_row();
                loudness_row(ui, form);
                ui.label("Range");
                ui.add_enabled_ui(form.content != ExportContent::SessionClips, |ui| {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut form.range, RangeChoice::Arrangement, "Arrangement")
                            .hint("From the start to the end of the last clip");
                        ui.selectable_value(&mut form.range, RangeChoice::Loop, "Loop")
                            .hint("The loop range of the transport");
                        ui.selectable_value(&mut form.range, RangeChoice::Bars, "Bars");
                        if form.range == RangeChoice::Bars {
                            ui.add(egui::DragValue::new(&mut form.bars.0).range(1..=9_999));
                            ui.label("to");
                            let first = form.bars.0;
                            ui.add(egui::DragValue::new(&mut form.bars.1).range(first..=9_999));
                        }
                    });
                });
                ui.end_row();
                ui.label("Tail");
                ui.add(
                    egui::DragValue::new(&mut form.tail_seconds)
                        .range(0.0..=MAX_TAIL_SECONDS)
                        .speed(0.1)
                        .suffix(" s"),
                )
                .hint("The time after the range for the end of the reverb and the delay");
                ui.end_row();
            });
            ui.separator();
            ui.weak(format!(
                "The export uses {}.",
                crate::controller::threads_text(threads)
            ))
            .hint(
                "The mix renders its tracks on all threads. Stems and session clips render \
                 one file on each thread at a time. The files are the same with any \
                 thread count.",
            );
            if let Some(text) = silent_pads {
                // The text wraps: the window keeps its width.
                let text = egui::RichText::new(text).color(super::theme::Palette::of_ui(ui).warning);
                ui.add(egui::Label::new(text).wrap()).hint(
                    "The export leaves out these pads. Right-click a pad → \"Clear all mutes \
                     and solos\" brings them back.",
                );
            }
            match running {
                Some(progress) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.add(
                            egui::ProgressBar::new(progress)
                                .show_percentage()
                                .desired_width(200.0),
                        );
                        if ui
                            .button("Cancel")
                            .hint("Stop the export. The unfinished file is removed.")
                            .clicked()
                        {
                            click = Some(ExportClick::Cancel);
                        }
                    });
                }
                None => {
                    let name = default_file
                        .file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                    ui.label(format!("File: {name}"))
                        .hint(default_file.display().to_string());
                    ui.horizontal(|ui| {
                        if ui
                            .button("Export")
                            .hint(format!(
                                "Write {}. Stems and session clips go next to it.",
                                default_file.display()
                            ))
                            .clicked()
                        {
                            click = Some(ExportClick::Export);
                        }
                        if ui
                            .button("Choose a file…")
                            .hint("Choose the folder and the name, then export")
                            .clicked()
                        {
                            click = Some(ExportClick::Start);
                        }
                        if ui
                            .button("MIDI file…")
                            .hint(
                                "Export the MIDI clips of the arrangement as one MIDI file: \
                                 one track for each MIDI track, with the tempo map",
                            )
                            .clicked()
                        {
                            click = Some(ExportClick::Midi);
                        }
                    });
                }
            }
            if let Some(file) = last_file
                && running.is_none()
            {
                ui.horizontal(|ui| {
                    let name = file
                        .file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                    ui.label(format!("Last export: {name}"))
                        .hint(file.display().to_string());
                    if ui
                        .button("Show in folder")
                        .hint("Open the folder of the file in the file manager")
                        .clicked()
                    {
                        click = Some(ExportClick::ShowFolder);
                    }
                });
            }
            if let Some(text) = last_target {
                // The text wraps: the window keeps its width.
                ui.add(egui::Label::new(text).wrap());
            }
            if let Some(loudness) = last {
                let text = format!(
                    "Last mix: {} LUFS integrated, true peak {} dBTP",
                    crate::gui::curves::lufs_text(loudness.integrated),
                    crate::gui::curves::lufs_text(loudness.true_peak)
                );
                let label = if loudness.true_peak > -1.0 {
                    egui::RichText::new(text).color(ui.visuals().warn_fg_color)
                } else {
                    egui::RichText::new(text)
                };
                ui.label(label).hint(
                    "Streaming services play at about -14 LUFS. Keep the true peak under \
                     -1 dBTP: lossy encoders can clip above it.",
                );
            }
        });
    form.open = open;
    click
}

/// Show the row of the loudness target.
fn loudness_row(ui: &mut Ui, form: &mut ExportForm) {
    ui.label("Loudness");
    let clips = form.content == ExportContent::SessionClips;
    ui.add_enabled_ui(!clips, |ui| {
        ui.horizontal(|ui| {
            ui.checkbox(&mut form.to_target, "Target").hint(
                "Bring the mix to a loudness with one gain for the full file. No limiter \
                 works here: the balance stays. Stems get the gain of the mix.",
            );
            ui.add_enabled_ui(form.to_target, |ui| {
                let (low, high) = LUFS_RANGE;
                let lufs = egui::DragValue::new(&mut form.target.lufs)
                    .range(low..=high)
                    .speed(0.1)
                    .fixed_decimals(1)
                    .suffix(" LUFS");
                sounder_ui::cell::drag_box(ui, lufs, 11).hint(
                    "The loudness of the full mix (integrated). Hardcore and breakcore masters \
                     are at about -9 to -6 LUFS, streaming services play at about -14 LUFS.",
                );
                ui.label("true peak");
                let (low, high) = TRUE_PEAK_RANGE;
                let peak = egui::DragValue::new(&mut form.target.true_peak)
                    .range(low..=high)
                    .speed(0.05)
                    .fixed_decimals(1)
                    .suffix(" dBTP");
                sounder_ui::cell::drag_box(ui, peak, 10).hint(
                    "The limit of the true peak. It wins: if both are not possible, the export \
                     stays quieter and tells how much is missing. For an MP3 it is the peak \
                     of the decoded file.",
                );
            });
        });
    });
    ui.end_row();
}

/// Show the rows of the sample format and the dither of WAV and FLAC files.
fn sample_rows(ui: &mut Ui, form: &mut ExportForm) {
    ui.label("Format");
    ui.horizontal(|ui| {
        for format in WavFormat::ALL {
            let allowed = form.file_type == FileType::Wav || format != WavFormat::Float32;
            ui.add_enabled_ui(allowed, |ui| {
                ui.selectable_value(&mut form.format, format, format.to_string())
            })
            .response
            .on_disabled_hover_text("FLAC has no float samples");
        }
    });
    if form.file_type == FileType::Flac && form.format == WavFormat::Float32 {
        form.format = WavFormat::Int24;
    }
    ui.end_row();
    ui.label("Dither");
    ui.add_enabled(
        form.format != WavFormat::Float32,
        egui::Checkbox::new(&mut form.dither, "TPDF dither"),
    )
    .why("Dither: 32-bit float files need no dither")
    .hint(
        "Add low noise before the rounding to 16 or 24 bits. \
         Use it for the last export of a mix to 16 bits.",
    );
    ui.end_row();
}

/// Show the rows of the bit rate, the sample rate and the tags of MP3 files.
/// With a loudness target the margin is off.
fn mp3_rows(ui: &mut Ui, mp3: &mut Mp3Options, to_target: bool) {
    ui.label("Bit rate");
    ui.horizontal(|ui| {
        for bitrate in Mp3Bitrate::ALL {
            let hint = match bitrate {
                Mp3Bitrate::V0 | Mp3Bitrate::V2 => {
                    "Variable bit rate: more bits for complex parts, a smaller file"
                }
                _ => "Constant bit rate: 320 kbps gives the best quality",
            };
            ui.selectable_value(&mut mp3.bitrate, bitrate, bitrate.label().to_uppercase())
                .hint(hint);
        }
    });
    ui.end_row();
    ui.label("Sample rate");
    ui.horizontal(|ui| {
        for rate in MP3_RATES {
            ui.selectable_value(
                &mut mp3.sample_rate,
                rate,
                format!("{:.1} kHz", f64::from(rate) / 1000.0),
            )
            .hint("The export renders at this rate. 44.1 kHz is the rate of most MP3 files.");
        }
    });
    ui.end_row();
    ui.label("Margin");
    ui.add_enabled(
        !to_target,
        egui::DragValue::new(&mut mp3.margin_db)
            .range(0.0..=crate::project_io::MAX_MP3_MARGIN_DB)
            .speed(0.05)
            .fixed_decimals(1)
            .suffix(" dB"),
    )
    .why("Margin: the loudness target limits the true peak of the decoded MP3")
    .hint(
        "The mix goes this much lower into the encoder. The encoder adds peaks: \
         a margin keeps the true peak of the MP3 under the limiter ceiling.",
    );
    ui.end_row();
    for (label, text, hint) in [
        (
            "Title",
            &mut mp3.title,
            "Empty gives the project name. Stems get their file name.",
        ),
        ("Artist", &mut mp3.artist, "The artist tag of the file"),
        ("Album", &mut mp3.album, "The album tag of the file"),
    ] {
        ui.label(label);
        ui.add(egui::TextEdit::singleline(text).desired_width(220.0))
            .hint(hint);
        ui.end_row();
    }
}

/// Show the question about unsaved changes. Gives the answer, or `None` while there is no answer.
pub fn unsaved_modal(ctx: &egui::Context, name: &str) -> Option<Answer> {
    let mut answer = None;
    let response = egui::Modal::new(egui::Id::unique("unsaved")).show(ctx, |ui| {
        ui.heading("Unsaved changes");
        ui.label(format!("Save the changes to \"{name}\"?"));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("Save").clicked() {
                answer = Some(Answer::Save);
            }
            if ui.button("Do not save").clicked() {
                answer = Some(Answer::Discard);
            }
            if ui.button("Cancel").clicked() {
                answer = Some(Answer::Cancel);
            }
        });
    });
    if response.should_close() && answer.is_none() {
        answer = Some(Answer::Cancel);
    }
    answer
}

/// Show the recovery question after a crash. Gives `Some(true)` to recover,
/// `Some(false)` to delete the autosave, or `None` while there is no answer.
pub fn recovery_modal(ctx: &egui::Context, autosave: &Path) -> Option<bool> {
    let mut answer = None;
    egui::Modal::new(egui::Id::unique("recovery")).show(ctx, |ui| {
        ui.heading("Recover the project?");
        ui.label("Sounder did not stop correctly. An autosave exists:");
        ui.monospace(autosave.display().to_string());
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("Recover").clicked() {
                answer = Some(true);
            }
            if ui.button("Delete the autosave").clicked() {
                answer = Some(false);
            }
        });
    });
    answer
}

/// Ask what to do with a project that another Sounder (process `pid`) has
/// open. Gives `Some(true)` for "Open a copy", `Some(false)` for "Open it
/// here too", or `None` before an answer.
pub fn elsewhere_modal(ctx: &egui::Context, project: &Path, pid: u32) -> Option<bool> {
    let mut answer = None;
    egui::Modal::new(egui::Id::unique("open elsewhere")).show(ctx, |ui| {
        ui.heading("The project is open in another Sounder");
        ui.label(format!(
            "Sounder (process {pid}) has this project open and writes its autosave:"
        ));
        ui.monospace(project.display().to_string());
        ui.label("Open a copy to work on it here. A save of the copy asks for a new file.");
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("Open a copy").clicked() {
                answer = Some(true);
            }
            if ui
                .button("Open it here too")
                .hint("Both Sounder windows then save to the same file. The last save wins.")
                .clicked()
            {
                answer = Some(false);
            }
        });
    });
    answer
}

/// Show the files that the last load did not find. Gives the answer of a clicked button.
pub fn missing_window(ctx: &egui::Context, files: &[PathBuf]) -> Option<MissingAnswer> {
    let mut answer = None;
    egui::Window::new("Missing files")
        .collapsible(false)
        .default_width(520.0)
        .show(ctx, |ui| {
            ui.label("Sounder did not find these audio files. Their clips are silent.");
            ui.add_space(4.0);
            for file in files {
                ui.horizontal(|ui| {
                    if ui.button("Relink…").clicked() {
                        answer = Some(MissingAnswer::Relink(file.clone()));
                    }
                    ui.colored_label(
                        super::theme::Palette::of_ui(ui).error,
                        file.display().to_string(),
                    );
                });
            }
            ui.add_space(4.0);
            if ui
                .button("Skip")
                .hint("Keep the clips silent. A save keeps their paths.")
                .clicked()
            {
                answer = Some(MissingAnswer::Skip);
            }
        });
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_marks_unsaved_changes() {
        assert_eq!(title("song", false), "song — Sounder");
        assert_eq!(title("song", true), "song * — Sounder");
    }

    #[test]
    fn path_label_is_the_file_name() {
        assert_eq!(path_label(Path::new("/music/song.sounder")), "song.sounder");
        assert_eq!(template_label(Path::new("/t/Default.sounder")), "Default");
    }

    #[test]
    fn export_form_defaults() {
        let mut form = ExportForm::default();
        assert_eq!(form.format, WavFormat::Int24);
        assert_eq!(form.range(), ExportRange::Arrangement);
        assert_eq!(form.content, ExportContent::Mix);
        assert!(!form.open && !form.dither);
        form.range = RangeChoice::Bars;
        form.bars = (5, 3);
        assert_eq!(form.range(), ExportRange::Bars(5, 5));
    }
}
