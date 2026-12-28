//! The export window: its form, its rows and its buttons.

use eframe::egui::{self, Ui};
use sounder_io::export::{FileType, WavFormat};
use sounder_io::mp3::{MP3_RATES, Mp3Bitrate};

use crate::gui::info::Hint;
use crate::project_io::{
    ExportContent, ExportRange, LUFS_RANGE, LoudnessTarget, Mp3Options, TRUE_PEAK_RANGE,
};

/// The longest export tail in seconds.
const MAX_TAIL_SECONDS: f64 = 60.0;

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
                let text = egui::RichText::new(text).color(crate::gui::theme::Palette::of_ui(ui).warning);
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

#[cfg(test)]
mod tests {
    use super::*;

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
