//! The transport bar: play, stop, position, tempo, time signature, metronome and loop.

use eframe::egui::{Button, ComboBox, DragValue, Id, RichText, Ui};
use sounder_core::time::{MAX_TEMPO, MIN_TEMPO, MusicalPosition, TimeSignature};
use sounder_engine::EngineSettings;

use super::actions::{Action, EditAction, loop_bars};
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
    /// Tells if manual changes write automation while the transport plays.
    pub write: bool,
    /// Tells if a manual change turned off a lane.
    pub overrides: bool,
    /// Tells if the overdub into the session clips is on.
    pub overdub: bool,
    /// The count-in in bars before a recording from stop.
    pub count_in: u32,
    /// The punch in and punch out settings.
    pub punch: (bool, bool),
    /// Tells if the armed tracks played notes that "Capture MIDI" can keep.
    pub can_capture: bool,
}

/// Show the transport bar. Add the actions of the user to `actions`.
pub fn show(
    ui: &mut Ui,
    settings: &EngineSettings,
    automation: RecordButtons,
    actions: &mut Vec<Action>,
) {
    // A narrow window puts the last controls on a second line.
    ui.horizontal_wrapped(|ui| {
        if ui.button("⏮").hint("Go to bar 1").clicked() {
            actions.push(Action::ToStart);
        }
        if ui
            .add(Button::new("▶ Play").selected(settings.playing))
            .hint("Play (Space)")
            .clicked()
        {
            actions.push(Action::Play);
        }
        if ui
            .button("■ Stop")
            .hint("Stop. Click again to go to the start. (Space)")
            .clicked()
        {
            actions.push(Action::Stop);
        }

        ui.separator();
        let signature = settings.time_signature;
        let position = MusicalPosition::from_ticks(settings.position, signature);
        ui.label(RichText::new(position.to_string()).monospace().size(20.0))
            .hint("Position: bar.beat.tick");

        ui.separator();
        let mut tempo = settings.tempo;
        if ui
            .add(
                DragValue::new(&mut tempo)
                    .range(MIN_TEMPO..=MAX_TEMPO)
                    .speed(0.1)
                    .fixed_decimals(1)
                    .suffix(" BPM"),
            )
            .hint("Tempo. Drag or double-click to type.")
            .changed()
        {
            actions.push(Action::Tempo(tempo));
        }
        if ui
            .button("Tap")
            .hint("Tap tempo: click two or more times in the beat to set the tempo")
            .clicked()
        {
            actions.push(Action::TapTempo);
        }
        nudge_buttons(ui, actions);

        signature_controls(ui, signature, actions);

        ui.separator();
        let mut metronome = settings.metronome;
        if ui.toggle_value(&mut metronome, "Metronome").changed() {
            actions.push(Action::Metronome(metronome));
        }

        ui.separator();
        loop_controls(ui, settings, actions);

        ui.separator();
        let mut count_in = automation.count_in;
        ComboBox::from_id_salt("count-in")
            .selected_text(match count_in {
                0 => "No count-in".to_owned(),
                1 => "Count-in 1 bar".to_owned(),
                bars => format!("Count-in {bars} bars"),
            })
            .show_ui(ui, |ui| {
                for bars in [0, 1, 2, 4] {
                    let label = if bars == 0 {
                        "None".to_owned()
                    } else {
                        format!("{bars} bars")
                    };
                    ui.selectable_value(&mut count_in, bars, label);
                }
            })
            .response
            .hint("Metronome bars before a recording that starts from stop");
        if count_in != automation.count_in {
            actions.push(Action::Edit(EditAction::CountIn(count_in)));
        }
        let (mut punch_in, mut punch_out) = automation.punch;
        let changed_in = ui
            .toggle_value(&mut punch_in, "Punch in")
            .hint("A recording keeps only the audio after the loop start")
            .changed();
        let changed_out = ui
            .toggle_value(&mut punch_out, "Punch out")
            .hint("A recording keeps only the audio before the loop end")
            .changed();
        if changed_in || changed_out {
            actions.push(Action::Edit(EditAction::Punch(punch_in, punch_out)));
        }

        ui.separator();
        let mut overdub = automation.overdub;
        if ui
            .toggle_value(&mut overdub, "● Overdub")
            .hint(
                "MIDI overdub: the armed MIDI tracks record their MIDI input into the \
                 session clips that play",
            )
            .changed()
        {
            actions.push(Action::Overdub(overdub));
        }
        if ui
            .add_enabled(automation.can_capture, Button::new("Capture"))
            .hint(
                "Capture MIDI: make clips of the notes that the armed MIDI tracks played                  while the transport ran, with no recording (Ctrl+Shift+C)",
            )
            .clicked()
        {
            actions.push(Action::CaptureMidi);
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
            actions.push(Action::AutomationWrite(write));
        }
        if ui
            .add_enabled(automation.overrides, Button::new("Re-enable automation"))
            .hint("Turn on again the lanes that a manual change turned off")
            .clicked()
        {
            actions.push(Action::ReenableAutomation);
        }

        ui.separator();
        if ui.button("Load files…").clicked() {
            actions.push(Action::OpenFileDialog);
        }
        if ui.button("Add return").clicked() {
            actions.push(Action::AddReturn);
        }
        if ui
            .button("MIDI…")
            .hint("MIDI devices, computer keyboard, record quantization, MIDI learn")
            .clicked()
        {
            actions.push(Action::OpenMidiWindow);
        }
    });
}

fn signature_controls(ui: &mut Ui, signature: TimeSignature, actions: &mut Vec<Action>) {
    let mut numerator = signature.numerator();
    let mut denominator = signature.denominator();
    let mut changed = ui
        .add(DragValue::new(&mut numerator).range(1..=TimeSignature::MAX_NUMERATOR))
        .hint("Beats in one bar")
        .changed();
    ui.label("/");
    ComboBox::from_id_salt("denominator")
        .width(40.0)
        .selected_text(denominator.to_string())
        .show_ui(ui, |ui| {
            for value in DENOMINATORS {
                changed |= ui
                    .selectable_value(&mut denominator, value, value.to_string())
                    .changed();
            }
        });
    if changed && let Some(signature) = TimeSignature::new(numerator, denominator) {
        actions.push(Action::Signature(signature));
    }
}

fn loop_controls(ui: &mut Ui, settings: &EngineSettings, actions: &mut Vec<Action>) {
    let mut enabled = settings.loop_enabled;
    if ui.toggle_value(&mut enabled, "Loop").changed() {
        actions.push(Action::LoopEnabled(enabled));
    }
    let (mut start_bar, mut bars) = loop_bars(settings.loop_range, settings.time_signature);
    ui.label("from bar");
    let start_changed = ui
        .add(DragValue::new(&mut start_bar).range(1..=MAX_BAR).speed(0.1))
        .changed();
    ui.label("length");
    let length_changed = ui
        .add(
            DragValue::new(&mut bars)
                .range(1..=MAX_LOOP_BARS)
                .speed(0.1)
                .suffix(" bars"),
        )
        .changed();
    if start_changed || length_changed {
        actions.push(Action::LoopRange { start_bar, bars });
    }
}

/// Show the nudge buttons: while the user holds one, the tempo is a little
/// slower or faster. The release gives back the set tempo.
fn nudge_buttons(ui: &mut Ui, actions: &mut Vec<Action>) {
    let mut direction = 0;
    for (label, value, text) in [
        ("◀", -1, "Hold to play a little slower (nudge down)"),
        ("▶", 1, "Hold to play a little faster (nudge up)"),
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
        actions.push(Action::Nudge(direction));
    }
}
