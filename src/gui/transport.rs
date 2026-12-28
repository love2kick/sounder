//! The transport bar: play, stop, position, tempo, time signature, metronome,
//! loop and the recording buttons with the "Record" menu.

use eframe::egui::{
    Align2, Button, Color32, ComboBox, DragValue, Id, Response, RichText, Role, Sense, TextStyle,
    Ui, WidgetInfo, vec2,
};
use sounder_core::midi::{NOTE_NAMES, Scale};
use sounder_core::time::{MAX_TEMPO, MIN_TEMPO, MusicalPosition, TimeSignature};
use sounder_engine::Quantization;
use sounder_model::{ProgramButton, ProjectScale};
use sounder_ui::cell;

use super::actions::{
    Action, AutomationAction, EditAction, MidiClipAction, SongAction, TransportAction,
    WindowAction, loop_bars,
};
use super::line_light;
use super::program_buttons;
use super::session::RecordPress;
use super::theme::Palette;
use crate::controller::Controller;
use crate::gui::info::Hint;

/// The denominators that the time signature menu offers.
const DENOMINATORS: [u8; 6] = [1, 2, 4, 8, 16, 32];

/// The longest loop that the loop length field accepts, in bars.
const MAX_LOOP_BARS: u64 = 1_000;

/// The highest bar that the loop start field accepts.
const MAX_BAR: u64 = 9_999;

/// The recording state for the transport bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordButtons {
    /// Tells if the arrangement recording runs.
    pub arrangement: bool,
    /// Tells if manual changes write automation while the transport plays.
    pub write: bool,
    /// Tells if a touch of the automation recording keeps its value until the stop.
    pub latch: bool,
    /// Tells if a manual change turned off a lane.
    pub overrides: bool,
    /// Tells if the overdub into the session clips is on.
    pub overdub: bool,
    /// The count-in in bars before a recording from stop.
    pub count_in: u32,
    /// The beats of the count-in that runs now (3, 2, 1 at the end), or 0.
    pub count_in_beats: u32,
    /// The punch in and punch out settings.
    pub punch: (bool, bool),
    /// Tells if the keys or the armed tracks played notes that "Capture MIDI" can keep.
    pub can_capture: bool,
    /// The grid for the note starts of a MIDI recording.
    pub quantization: Quantization,
    /// Tells if an arrangement loop recording keeps the notes of all passes.
    pub all_passes: bool,
    /// Tells if the clip editor opens the clip of a slot recording.
    pub open_recorded_clip: bool,
}

/// The times and the state of the engine for the transport bar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayState {
    /// The play position in seconds.
    pub position: f64,
    /// The play position in ticks, of the song or of the grid.
    pub ticks: f64,
    /// The tempo in BPM that plays.
    pub tempo: f64,
    /// The time signature that plays.
    pub signature: TimeSignature,
    /// The end of the last clip of the arrangement in seconds.
    pub length: f64,
    /// Tells if a Play waits for the engine.
    pub waits: bool,
}

/// Give a time as minutes and seconds, for example `3:07`.
fn time_text(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// Show the Play button. Its width is the same with "Play" and "Wait".
fn play_button(ui: &mut Ui, playing: bool, waits: bool) -> Response {
    const PLAY: &str = "▶ Play";
    const WAIT: &str = "▶ Wait";
    let font = TextStyle::Button.resolve(ui.style());
    let width = [PLAY, WAIT].map(|text| {
        let painter = ui.painter();
        let galley = painter.layout_no_wrap(text.to_owned(), font.clone(), Color32::PLACEHOLDER);
        galley.size().x
    });
    let width = width[0].max(width[1]) + ui.spacing().button_padding.x * 2.0;
    let palette = Palette::of_ui(ui);
    let (text, hint) = if waits {
        (
            RichText::new(WAIT).color(palette.warning),
            "The engine did not start to play yet: it is overloaded, or the audio output \
             starts. The song plays when the engine is ready. Stop cancels it",
        )
    } else {
        (
            RichText::new(PLAY),
            "Play (Space). Arrangement view: the song from the mark ▶ in the ruler, the place of \
             the last stop or click. Shift+click: always from the last stop. Session view: only \
             the clips of the grid, the ones that played last or the selected line. Other views: \
             what played last. ▶ in a view tab shows what plays",
        )
    };
    let button = Button::new(text)
        .selected(playing)
        .min_size(vec2(width.ceil(), 0.0));
    let response = ui.add(button);
    if waits {
        super::engine_load::button_frame(ui, &response, palette.warning);
    }
    response.hint(hint)
}

/// Show the play position and the song length as `min:sec`, one above the
/// other, in a cell for `999:59`.
fn time_cell(ui: &mut Ui, play: PlayState) {
    let font = super::small_mono(ui.style());
    let digit =
        ui.painter()
            .layout_no_wrap("000:00".to_owned(), font.clone(), Color32::PLACEHOLDER);
    let size = vec2(digit.size().x.ceil(), ui.spacing().interact_size.y);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let (position, length) = (time_text(play.position), time_text(play.length));
    let text = format!("Time {position} of {length}");
    response.widget_info(|| WidgetInfo::labeled(Role::Label, ui.is_enabled(), &text));
    let visuals = ui.visuals();
    let (strong, normal) = (visuals.strong_text_color(), visuals.text_color());
    let painter = ui.painter();
    let center = rect.right_center();
    painter.text(center, Align2::RIGHT_BOTTOM, position, font.clone(), strong);
    painter.text(center, Align2::RIGHT_TOP, length, font, normal);
    response.hint("The play position and the song length (the end of the last clip) in min:sec");
}

/// Show the transport bar. Add the actions of the user to `actions`.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    automation: RecordButtons,
    record: &RecordPress,
    play: PlayState,
    actions: &mut Vec<Action>,
) {
    let settings = controller.settings();
    let scale = controller.project().song().scale;
    // A narrow window puts the last controls on a second line. A small
    // spacing keeps the bar on one line at a width of 1400 points.
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        let start = ui.button("⏮").hint("Go to bar 1");
        program_buttons::menu(&start, controller, &[ProgramButton::ToStart], actions);
        if start.clicked() {
            actions.push(TransportAction::ToStart.into());
        }
        let button = play_button(ui, settings.playing, play.waits);
        let buttons = [ProgramButton::Play, ProgramButton::PlayStop];
        program_buttons::menu(&button, controller, &buttons, actions);
        if button.clicked() {
            // While the transport plays, the button changes nothing.
            if !settings.playing {
                let go_on = ui.input(|i| i.modifiers.shift);
                actions.push(if go_on {
                    Action::Transport(TransportAction::Continue)
                } else {
                    Action::Transport(TransportAction::PlayStart)
                });
            }
        }
        let stop = ui
            .button("■ Stop")
            .hint("Stop at once. After a play of the grid the song keeps its position. Click again to go to the start. (Space)");
        let buttons = [ProgramButton::Stop, ProgramButton::PlayStop];
        program_buttons::menu(&stop, controller, &buttons, actions);
        if stop.clicked() {
            actions.push(TransportAction::Stop.into());
        }

        line_light::separator(ui);
        let signature = play.signature;
        // During a count-in the position shows the beats that are left: "3…".
        // Padded to `999.32.959` in the monospace font: the bar keeps its place.
        let position = if automation.count_in_beats > 0 {
            format!("{}…", automation.count_in_beats)
        } else {
            MusicalPosition::from_ticks(play.ticks, signature).to_string()
        };
        let position = format!("{position:>10}");
        ui.label(RichText::new(position).monospace().size(17.0))
            .hint("Position: bar.beat.tick. During a count-in: the beats that are left.");
        time_cell(ui, play);

        line_light::separator(ui);
        let mut tempo = play.tempo;
        let drag = DragValue::new(&mut tempo)
            .range(MIN_TEMPO..=MAX_TEMPO)
            .speed(0.1)
            .fixed_decimals(1)
            .suffix(" BPM");
        // `999.0 BPM`: the transport keeps its place while the tempo changes.
        if cell::drag_box(ui, drag, 9)
            .hint(
                "Tempo. Drag or double-click to type. Clips with warp follow the tempo \
                 and keep their pitch. Clips without warp keep their speed.",
            )
            .changed()
        {
            actions.push(SongAction::Tempo(tempo).into());
        }
        let tap = ui
            .button("Tap")
            .hint("Tap tempo: click two or more times in the beat to set the tempo");
        program_buttons::menu(&tap, controller, &[ProgramButton::TapTempo], actions);
        if tap.clicked() {
            actions.push(TransportAction::TapTempo.into());
        }
        nudge_buttons(ui, actions);

        signature_controls(ui, signature, actions);
        scale_menu(ui, scale, actions);

        let mut metronome = settings.metronome;
        let response = ui.toggle_value(&mut metronome, "Metronome");
        program_buttons::menu(&response, controller, &[ProgramButton::Metronome], actions);
        if response.changed() {
            actions.push(TransportAction::Metronome(metronome).into());
        }

        loop_controls(ui, controller, actions);

        line_light::separator(ui);
        record_buttons(ui, controller, automation, record, actions);
        if ui
            .add_enabled(automation.can_capture, Button::new("Capture MIDI"))
            .why("Capture MIDI: select a MIDI track and play notes while the transport runs")
            .hint(
                "Capture MIDI: make clips of the notes that you played on the MIDI tracks \
                 while the transport ran, with no recording (Ctrl+Shift+C)",
            )
            .clicked()
        {
            actions.push(MidiClipAction::Capture.into());
        }
        let mut write = automation.write;
        if ui
            .toggle_value(&mut write, "● Automation")
            .hint(
                "Automation recording: while the transport plays, changes of volume, pan, \
                 mute, sends and device parameters write automation points",
            )
            .changed()
        {
            actions.push(AutomationAction::Write(write).into());
        }
        // The mode shows while the recording is on: the bar stays short.
        let mut latch = automation.latch;
        let mode = if latch { "Latch" } else { "Touch" };
        if write
            && ui
                .toggle_value(&mut latch, mode)
                .hint(
                    "Touch: a value stays only while you move the control. \
                     Latch: the last value stays until the transport stops. Click to change.",
                )
                .changed()
        {
            actions.push(AutomationAction::Latch(latch).into());
        }
        // The button shows only when a manual change turned off a lane.
        if automation.overrides
            && ui
                .button("Re-enable automation")
                .hint("Turn on again the lanes that a manual change turned off")
                .clicked()
        {
            actions.push(AutomationAction::Reenable.into());
        }
    });
}

/// Show "●" with its target `record` in the hint, the overdub toggle and the "Record"
/// menu with all options of a recording.
fn record_buttons(
    ui: &mut Ui,
    controller: &Controller,
    automation: RecordButtons,
    record: &RecordPress,
    actions: &mut Vec<Action>,
) {
    let button = ui.selectable_label(record.on, "●").hint(&*record.hint);
    program_buttons::menu(&button, controller, &[ProgramButton::Record], actions);
    if button.clicked() {
        actions.push(Action::Window(WindowAction::Record));
    }
    let mut overdub = automation.overdub;
    if ui
        .toggle_value(&mut overdub, "● Overdub")
        .hint(
            "MIDI overdub: the armed MIDI tracks record their MIDI input into the \
             session clips that play. With no armed MIDI track, the keys track records",
        )
        .changed()
    {
        actions.push(TransportAction::Overdub(overdub).into());
    }
    ui.menu_button("Record ⏷", |ui| record_menu(ui, automation, actions))
        .response
        .hint("The options of a recording: count-in, quantization, punch, loop passes");
}

/// The items of the "Record" menu.
fn record_menu(ui: &mut Ui, automation: RecordButtons, actions: &mut Vec<Action>) {
    let on = automation.arrangement;
    let item = Button::new("● Record to the arrangement").selected(on);
    if ui
        .add(item)
        .hint(
            "Record the armed tracks and the session clips that play into the timeline, from \
             each view. Click again to stop the recording",
        )
        .clicked()
    {
        actions.push(TransportAction::ArrangementRecord(!on).into());
        ui.close();
    }
    line_light::separator(ui);
    ui.label("Count-in before a recording from stop");
    ui.horizontal(|ui| {
        for bars in [0, 1, 2, 4] {
            let label = match bars {
                0 => "None".to_owned(),
                1 => "1 bar".to_owned(),
                bars => format!("{bars} bars"),
            };
            if ui.radio(automation.count_in == bars, label).clicked() {
                actions.push(Action::Edit(EditAction::CountIn(bars)));
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label("Quantize the recorded notes");
        let mut quantization = automation.quantization;
        ComboBox::from_id_salt("transport record quantization")
            .width(60.0)
            .selected_text(quantization.to_string())
            .show_ui(ui, |ui| {
                for value in Quantization::ALL {
                    if ui
                        .selectable_value(&mut quantization, value, value.to_string())
                        .clicked()
                    {
                        actions.push(TransportAction::RecordQuantization(quantization).into());
                    }
                }
            });
    });
    line_light::separator(ui);
    let mut overdub = automation.overdub;
    if ui
        .checkbox(&mut overdub, "Overdub into the session clips that play")
        .changed()
    {
        actions.push(TransportAction::Overdub(overdub).into());
    }
    let mut all = automation.all_passes;
    if ui
        .checkbox(&mut all, "Loop record keeps all passes")
        .hint("Off: a MIDI recording in the arrangement loop keeps only the notes of the last pass")
        .changed()
    {
        actions.push(TransportAction::LoopRecordAllPasses(all).into());
    }
    let (mut punch_in, mut punch_out) = automation.punch;
    let changed_in = ui
        .checkbox(&mut punch_in, "Punch in")
        .hint("A recording keeps only the audio after the loop start")
        .changed();
    let changed_out = ui
        .checkbox(&mut punch_out, "Punch out")
        .hint("A recording keeps only the audio before the loop end")
        .changed();
    if changed_in || changed_out {
        actions.push(Action::Edit(EditAction::Punch(punch_in, punch_out)));
    }
    line_light::separator(ui);
    let mut open = automation.open_recorded_clip;
    if ui
        .checkbox(&mut open, "Open the clip after a slot recording")
        .changed()
    {
        actions.push(Action::Window(WindowAction::OpenRecordedClip(open)));
    }
}

/// The project scale: a menu with "No scale" and each root and scale.
fn scale_menu(ui: &mut Ui, scale: Option<ProjectScale>, actions: &mut Vec<Action>) {
    // A short text keeps the transport bar on one row: "Key Am", "Key D dor".
    let text = scale.map_or_else(
        || "Key".to_owned(),
        |s| {
            let mode = match s.scale {
                Scale::Major => "",
                Scale::Minor => "m",
                Scale::Dorian => " dor",
                Scale::Phrygian => " phr",
                Scale::Lydian => " lyd",
                Scale::Mixolydian => " mix",
                Scale::Locrian => " loc",
                Scale::HarmonicMinor => "m harm",
                Scale::MelodicMinor => "m mel",
                Scale::MajorPentatonic => " pent",
                Scale::MinorPentatonic => "m pent",
                Scale::Blues => " blues",
                Scale::Chromatic => " chrom",
            };
            format!("Key {}{mode}", NOTE_NAMES[usize::from(s.root % 12)])
        },
    );
    ui.menu_button(text, |ui| {
        if ui.selectable_label(scale.is_none(), "No scale").clicked() {
            actions.push(SongAction::Scale(None).into());
            ui.close();
        }
        let current = scale.unwrap_or(crate::controller::DEFAULT_SCALE);
        let mut root = current.root;
        let mut kind = current.scale;
        ui.horizontal(|ui| {
            ComboBox::from_id_salt("project root")
                .width(44.0)
                .selected_text(NOTE_NAMES[usize::from(root % 12)])
                .show_ui(ui, |ui| {
                    for (index, name) in NOTE_NAMES.iter().enumerate() {
                        ui.selectable_value(&mut root, index as u8, *name);
                    }
                });
            ComboBox::from_id_salt("project scale")
                .selected_text(kind.name())
                .show_ui(ui, |ui| {
                    for choice in Scale::ALL {
                        ui.selectable_value(&mut kind, choice, choice.name());
                    }
                });
        });
        let chosen = ProjectScale { root, scale: kind };
        if scale.is_some_and(|s| s != chosen) || (scale.is_none() && chosen != current) {
            actions.push(SongAction::Scale(Some(chosen)).into());
        }
        if scale.is_none() && ui.button("Use C major").clicked() {
            actions.push(SongAction::Scale(Some(current)).into());
            ui.close();
        }
    })
    .response
    .hint(scale.map_or_else(
        || "The project scale: none. The piano roll and the MIDI tools use it.".to_owned(),
        |s| {
            format!(
                "The project scale: {}. The piano roll and the MIDI tools use it.",
                s.name()
            )
        },
    ));
}

fn signature_controls(ui: &mut Ui, signature: TimeSignature, actions: &mut Vec<Action>) {
    let mut numerator = signature.numerator();
    let mut denominator = signature.denominator();
    let drag = DragValue::new(&mut numerator).range(1..=TimeSignature::MAX_NUMERATOR);
    let mut changed = cell::drag_box(ui, drag, 2)
        .hint("Beats in one bar")
        .changed();
    ui.label("/");
    let response = ComboBox::from_id_salt("denominator")
        .width(40.0)
        .selected_text(denominator.to_string())
        .show_ui(ui, |ui| {
            for value in DENOMINATORS {
                changed |= ui
                    .selectable_value(&mut denominator, value, value.to_string())
                    .changed();
            }
        })
        .response
        .hint("The note value of one beat");
    // The combo box has no label of its own: give screen readers a name.
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label("Beat note value");
    });
    if changed && let Some(signature) = TimeSignature::new(numerator, denominator) {
        actions.push(SongAction::Signature(signature).into());
    }
}

fn loop_controls(ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
    let settings = controller.settings();
    let mut enabled = settings.loop_enabled;
    let response = ui.toggle_value(&mut enabled, "Loop");
    program_buttons::menu(&response, controller, &[ProgramButton::Loop], actions);
    if response.changed() {
        actions.push(TransportAction::LoopEnabled(enabled).into());
    }
    let (mut start_bar, mut bars) = loop_bars(settings.loop_range, settings.time_signature);
    let start = DragValue::new(&mut start_bar)
        .range(1..=MAX_BAR)
        .speed(0.1)
        .prefix("bar ");
    // `bar 9999` and `1000 bars` (the ends of the ranges).
    let start_changed = cell::drag_box(ui, start, 8)
        .hint("The first bar of the loop")
        .changed();
    let length = DragValue::new(&mut bars)
        .range(1..=MAX_LOOP_BARS)
        .speed(0.1)
        .suffix(" bars");
    let length_changed = cell::drag_box(ui, length, 9)
        .hint("The loop length")
        .changed();
    if start_changed || length_changed {
        actions.push(TransportAction::LoopRange { start_bar, bars }.into());
    }
}

/// Show the nudge buttons: while the user holds one, the tempo is a little
/// slower or faster. The release gives back the set tempo.
fn nudge_buttons(ui: &mut Ui, actions: &mut Vec<Action>) {
    let mut direction = 0;
    for (label, value, text) in [
        ("−3 %", -1, "Hold to play 3 % slower (nudge down)"),
        ("+3 %", 1, "Hold to play 3 % faster (nudge up)"),
    ] {
        let response = ui.small_button(label).hint(text);
        if response.is_pointer_button_down_on() {
            direction = value;
        }
    }
    let id = Id::unique("transport-nudge");
    let previous = ui.data(|d| d.get_temp::<i8>(id).unwrap_or(0));
    if direction != previous {
        ui.data_mut(|d| d.insert_temp(id, direction));
        actions.push(TransportAction::Nudge(direction).into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_show_minutes_and_seconds() {
        assert_eq!(time_text(0.0), "0:00");
        assert_eq!(time_text(67.9), "1:07");
        assert_eq!(time_text(3_600.0), "60:00");
        assert_eq!(time_text(-1.0), "0:00");
    }
}
