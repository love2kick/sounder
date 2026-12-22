//! The MIDI tools of the piano roll: the items of the "Transform" menu, the
//! "Generate…" window, the clip operations and the step input.

use eframe::egui::{self, ComboBox, DragValue, TextEdit, Ui};
use sounder_core::midi::MidiEvent;
use sounder_core::time::{TICKS_PER_QUARTER, TimeSignature};
use sounder_engine::TrackId;
use sounder_model::generate::{ChordKind, Chords, Euclid, Melody};
use sounder_model::transform::ArpOrder;
use sounder_model::{MidiClip, Note, ProjectScale, SlotClip, TimelineContent};

use super::{ClipEditorUi, replace_notes};
use crate::controller::{ClipRef, Controller, Generator, NoteTool};
use crate::gui::actions::Action;
use crate::gui::info::Hint;

/// The values of the tools with settings. The menu keeps them between uses.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ToolSettings {
    stretch: f64,
    strum: f64,
    arp_step: f64,
    arp_order: ArpOrder,
    chop: usize,
    ramp: (u8, u8),
    spread: f64,
    humanize: (f64, u8, f64),
    velocity_range: i8,
}

impl Default for ToolSettings {
    fn default() -> Self {
        let sixteenth = f64::from(TICKS_PER_QUARTER) / 4.0;
        Self {
            stretch: 2.0,
            strum: 30.0,
            arp_step: sixteenth,
            arp_order: ArpOrder::Up,
            chop: 2,
            ramp: (40, 120),
            spread: 0.5,
            humanize: (20.0, 10, 0.1),
            velocity_range: -20,
        }
    }
}

/// The kinds of generator in the "Generate…" window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GeneratorKind {
    Rhythm,
    Chords,
    Melody,
    Bass,
}

/// The state of the "Generate…" window.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct GenerateUi {
    /// Tells if the window is open.
    pub(super) open: bool,
    kind: GeneratorKind,
    euclid: Euclid,
    degrees: String,
    chord_kind: ChordKind,
    inversion: u8,
    octave: u8,
    chord_bars: f64,
    melody: Melody,
    bass_source: Option<ClipRef>,
    bass_step: f64,
    bass_octaves: u8,
    /// Tells if the old notes in the range go away.
    replace: bool,
}

impl Default for GenerateUi {
    fn default() -> Self {
        let sixteenth = f64::from(TICKS_PER_QUARTER) / 4.0;
        Self {
            open: false,
            kind: GeneratorKind::Rhythm,
            euclid: Euclid {
                steps: 16,
                pulses: 5,
                rotation: 0,
                pitch: 36,
                step: sixteenth,
            },
            degrees: "1,6,4,5".to_owned(),
            chord_kind: ChordKind::Triad,
            inversion: 0,
            octave: 4,
            chord_bars: 1.0,
            melody: Melody {
                step: sixteenth * 2.0,
                low: 60,
                high: 76,
                rests: 0.2,
                seed: 1,
            },
            bass_source: None,
            bass_step: sixteenth * 2.0,
            bass_octaves: 1,
            replace: true,
        }
    }
}

/// The scale of the tools: the project scale, or C major without one.
fn tool_scale(state: &ClipEditorUi) -> ProjectScale {
    if state.scale_on {
        ProjectScale {
            root: state.root,
            scale: state.scale,
        }
    } else {
        crate::controller::DEFAULT_SCALE
    }
}

/// Change the selected notes (or all notes without a selection) with a tool.
pub(super) fn apply_tool(
    ui: &Ui,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    tool: NoteTool,
    actions: &mut Vec<Action>,
) {
    let targets: Vec<Note> = if state.selection.is_empty() {
        midi.notes().to_vec()
    } else {
        state.selection.clone()
    };
    if targets.is_empty() {
        return;
    }
    // Each use gives other random amounts.
    let seed = ui.input(|i| i.time.to_bits());
    let changed = tool.apply(&targets, tool_scale(state), seed);
    let notes = replace_notes(midi.notes(), &targets, &changed);
    if !state.selection.is_empty() {
        state.selection = changed;
    }
    actions.push(Action::SetNotes(clip, notes, tool.label().into()));
}

/// A menu item: a button that closes the menu. Give `true` after a click.
fn item(ui: &mut Ui, text: &str, hint: &str) -> bool {
    let clicked = ui.button(text).hint(hint).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

/// The phase 36 items of the "Transform" menu: each with its value field.
pub(super) fn transform_items(
    ui: &mut Ui,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    actions: &mut Vec<Action>,
) {
    let mut tool = None;
    let s = &mut state.tools;
    ui.horizontal(|ui| {
        if item(
            ui,
            "Scale step up",
            "Move the notes up one note of the project scale",
        ) {
            tool = Some(NoteTool::TransposeInScale(1));
        }
        if item(
            ui,
            "down",
            "Move the notes down one note of the project scale",
        ) {
            tool = Some(NoteTool::TransposeInScale(-1));
        }
    });
    if item(
        ui,
        "Invert",
        "Mirror the pitches: the highest note becomes the lowest",
    ) {
        tool = Some(NoteTool::Invert);
    }
    if item(ui, "Reverse", "Play the notes from the last to the first") {
        tool = Some(NoteTool::Reverse);
    }
    ui.horizontal(|ui| {
        if item(
            ui,
            "Stretch",
            "Multiply the time and the lengths (2 is twice as slow)",
        ) {
            tool = Some(NoteTool::Stretch(s.stretch));
        }
        ui.add(
            DragValue::new(&mut s.stretch)
                .range(0.125..=8.0)
                .speed(0.01)
                .prefix("× "),
        );
    });
    ui.horizontal(|ui| {
        if item(
            ui,
            "Strum",
            "Play the notes of each chord one after the other",
        ) {
            tool = Some(NoteTool::Strum(s.strum));
        }
        ui.add(
            DragValue::new(&mut s.strum)
                .range(-480.0..=480.0)
                .suffix(" ticks"),
        )
        .hint("A negative value strums down");
    });
    ui.horizontal(|ui| {
        if item(ui, "Arpeggiate", "Play each chord as an arpeggio") {
            tool = Some(NoteTool::Arpeggiate(s.arp_step, s.arp_order));
        }
        ui.add(
            DragValue::new(&mut s.arp_step)
                .range(10.0..=3_840.0)
                .suffix(" ticks"),
        );
        ComboBox::from_id_salt("arp order")
            .selected_text(arp_name(s.arp_order))
            .show_ui(ui, |ui| {
                for order in [
                    ArpOrder::Up,
                    ArpOrder::Down,
                    ArpOrder::UpDown,
                    ArpOrder::Random(1),
                ] {
                    ui.selectable_value(&mut s.arp_order, order, arp_name(order));
                }
            });
    });
    ui.horizontal(|ui| {
        if item(ui, "Chop", "Cut each note into parts") {
            tool = Some(NoteTool::Chop(s.chop));
        }
        ui.add(DragValue::new(&mut s.chop).range(2..=16).suffix(" parts"));
    });
    if item(ui, "Join", "Join touching notes of the same pitch") {
        tool = Some(NoteTool::Join);
    }
    ui.horizontal(|ui| {
        if item(
            ui,
            "Humanize",
            "Move the notes and change velocities and lengths by chance",
        ) {
            let (timing, velocity, length) = s.humanize;
            tool = Some(NoteTool::Humanize {
                timing,
                velocity,
                length,
            });
        }
        ui.add(
            DragValue::new(&mut s.humanize.0)
                .range(0.0..=240.0)
                .suffix(" ticks"),
        );
        ui.add(
            DragValue::new(&mut s.humanize.1)
                .range(0..=64)
                .prefix("vel ±"),
        );
        ui.add(
            DragValue::new(&mut s.humanize.2)
                .range(0.0..=0.5)
                .speed(0.01)
                .prefix("len ±")
                .custom_formatter(|v, _| format!("{:.0} %", v * 100.0)),
        );
    });
    ui.separator();
    ui.horizontal(|ui| {
        if item(
            ui,
            "Velocity ramp",
            "Velocities in a line from the first to the last note",
        ) {
            tool = Some(NoteTool::VelocityRamp(s.ramp.0, s.ramp.1));
        }
        ui.add(DragValue::new(&mut s.ramp.0).range(1..=127));
        ui.label("→");
        ui.add(DragValue::new(&mut s.ramp.1).range(1..=127));
    });
    ui.horizontal(|ui| {
        if item(
            ui,
            "Velocity spread",
            "Under 1 compresses the velocities, over 1 expands them",
        ) {
            tool = Some(NoteTool::VelocitySpread(s.spread));
        }
        ui.add(
            DragValue::new(&mut s.spread)
                .range(0.0..=3.0)
                .speed(0.01)
                .prefix("× "),
        );
    });
    ui.horizontal(|ui| {
        if item(
            ui,
            "Velocity range",
            "Each play gives a random velocity in this range",
        ) {
            tool = Some(NoteTool::VelocityRange(s.velocity_range));
        }
        ui.add(DragValue::new(&mut s.velocity_range).range(-127..=127));
    });
    if let Some(tool) = tool {
        apply_tool(ui, state, clip, midi, tool, actions);
    }
}

fn arp_name(order: ArpOrder) -> &'static str {
    match order {
        ArpOrder::Up => "Up",
        ArpOrder::Down => "Down",
        ArpOrder::UpDown => "Up and down",
        ArpOrder::Random(_) => "Random",
    }
}

/// The clip operations of the "…" menu: loop to selection, crop, duplicate
/// the loop, insert and delete time at the insert marker.
pub(super) fn clip_items(
    ui: &mut Ui,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    signature: TimeSignature,
    actions: &mut Vec<Action>,
) {
    if ui
        .add_enabled(
            !state.selection.is_empty(),
            egui::Button::new("Loop to selection (Ctrl+L)"),
        )
        .why("Loop to selection: select notes first")
        .clicked()
    {
        loop_to_selection(state, clip, signature, actions);
        ui.close();
    }
    if item(ui, "Crop to loop", "Remove the part before the loop start") {
        actions.push(Action::CropMidiClip(clip));
    }
    if item(
        ui,
        "Duplicate loop",
        "Copy the loop after the clip end: the loop gets twice as long",
    ) {
        actions.push(Action::DuplicateMidiLoop(clip));
    }
    let bar = f64::from(signature.ticks_per_bar());
    if item(
        ui,
        "Insert one bar at the marker",
        "Move the notes after the insert marker one bar later",
    ) {
        actions.push(Action::ShiftMidiTime(clip, state.insert, bar));
    }
    let can_delete = state.insert + bar <= midi.length();
    if ui
        .add_enabled(
            can_delete,
            egui::Button::new("Delete one bar at the marker"),
        )
        .why("Delete one bar: the marker is in the last bar of the clip")
        .hint("Remove the notes of one bar from the insert marker and move the later notes earlier")
        .clicked()
    {
        actions.push(Action::ShiftMidiTime(clip, state.insert, -bar));
        ui.close();
    }
}

/// Set the clip loop to the range of the selected notes, on whole beats.
pub(super) fn loop_to_selection(
    state: &ClipEditorUi,
    clip: ClipRef,
    signature: TimeSignature,
    actions: &mut Vec<Action>,
) {
    let Some((start, end)) = sounder_model::transform::span(&state.selection) else {
        return;
    };
    let beat = f64::from(signature.ticks_per_beat());
    let start = (start / beat).floor() * beat;
    let end = ((end / beat).ceil() * beat).max(start + beat);
    actions.push(Action::MidiClipLoop(clip, start, end));
}

/// The MIDI clips that a bass line can follow: the slot clips of the same
/// scene on the other tracks, or the timeline clips of the other tracks
/// with the same start.
fn chord_clips(controller: &Controller, clip: ClipRef) -> Vec<(ClipRef, String)> {
    let project = controller.project();
    let mut clips = Vec::new();
    match clip {
        ClipRef::Slot(track, scene) => {
            for other in project.tracks().iter().filter(|t| t.id != track) {
                if let Some(Some(slot)) = other.slots.get(scene)
                    && matches!(slot.clip, SlotClip::Midi(_))
                {
                    clips.push((ClipRef::Slot(other.id, scene), other.name.clone()));
                }
            }
        }
        ClipRef::Timeline(id) => {
            let Some((track, this)) = project.clip(id) else {
                return clips;
            };
            for other in project.tracks().iter().filter(|t| t.id != track) {
                for timeline in &other.clips {
                    if timeline.start() == this.start()
                        && matches!(timeline.content, TimelineContent::Midi(_))
                    {
                        clips.push((ClipRef::Timeline(timeline.id), other.name.clone()));
                    }
                }
            }
        }
    }
    clips
}

/// The "Generate…" window: a generator and its settings fill the loop
/// range of the clip, or the range of the selection.
pub(super) fn generate_window(
    ui: &Ui,
    controller: &Controller,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    actions: &mut Vec<Action>,
) {
    let mut open = state.generate.open;
    if !open {
        return;
    }
    let range = sounder_model::transform::span(&state.selection)
        .unwrap_or((midi.loop_start(), midi.length()));
    let scale = tool_scale(state);
    let bar = f64::from(controller.settings().time_signature.ticks_per_bar());
    let sources = chord_clips(controller, clip);
    let g = &mut state.generate;
    egui::Window::new("Generate notes")
        .open(&mut open)
        .resizable(false)
        .collapsible(false)
        .show(ui.ctx(), |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut g.kind, GeneratorKind::Rhythm, "Rhythm");
                ui.selectable_value(&mut g.kind, GeneratorKind::Chords, "Chords");
                ui.selectable_value(&mut g.kind, GeneratorKind::Melody, "Melody");
                ui.selectable_value(&mut g.kind, GeneratorKind::Bass, "Bass");
            });
            ui.separator();
            let generator = match g.kind {
                GeneratorKind::Rhythm => {
                    let e = &mut g.euclid;
                    ui.horizontal(|ui| {
                        ui.add(DragValue::new(&mut e.steps).range(1..=64).prefix("Steps "));
                        ui.add(DragValue::new(&mut e.pulses).range(0..=64).prefix("Hits "));
                        ui.add(DragValue::new(&mut e.rotation).range(0..=63).prefix("Rotate "));
                    });
                    ui.horizontal(|ui| {
                        ui.add(DragValue::new(&mut e.pitch).range(0..=127).prefix("Note "));
                        ui.add(DragValue::new(&mut e.step).range(10.0..=3_840.0).suffix(" ticks"))
                            .hint("The length of one step. 240 ticks are a 1/16 note.");
                    });
                    ui.weak("The hits spread as evenly as possible on the steps (Euclid).");
                    Some(Generator::Euclid(*e))
                }
                GeneratorKind::Chords => {
                    ui.horizontal(|ui| {
                        ui.label("Degrees");
                        ui.add(TextEdit::singleline(&mut g.degrees).desired_width(90.0))
                            .hint("The scale degrees of the chords, for example 1,6,4,5");
                        ComboBox::from_id_salt("chord kind")
                            .selected_text(match g.chord_kind {
                                ChordKind::Triad => "Triads",
                                ChordKind::Seventh => "Sevenths",
                            })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut g.chord_kind, ChordKind::Triad, "Triads");
                                ui.selectable_value(&mut g.chord_kind, ChordKind::Seventh, "Sevenths");
                            });
                    });
                    ui.horizontal(|ui| {
                        ui.add(DragValue::new(&mut g.inversion).range(0..=3).prefix("Inversion "));
                        ui.add(DragValue::new(&mut g.octave).range(1..=7).prefix("Octave "));
                        ui.add(DragValue::new(&mut g.chord_bars).range(0.25..=4.0).speed(0.05).suffix(" bars"));
                    });
                    let degrees: Option<Vec<u8>> = g
                        .degrees
                        .split(',')
                        .map(|d| d.trim().parse::<u8>().ok().filter(|d| (1..=28).contains(d)))
                        .collect();
                    match degrees {
                        Some(degrees) if !degrees.is_empty() => Some(Generator::Chords(Chords {
                            degrees,
                            kind: g.chord_kind,
                            inversion: g.inversion,
                            octave: g.octave,
                            length: g.chord_bars * bar,
                        })),
                        _ => {
                            ui.colored_label(ui.visuals().warn_fg_color, "Type degrees from 1, for example 1,6,4,5.");
                            None
                        }
                    }
                }
                GeneratorKind::Melody => {
                    let m = &mut g.melody;
                    ui.horizontal(|ui| {
                        ui.add(DragValue::new(&mut m.step).range(10.0..=3_840.0).suffix(" ticks"));
                        ui.add(DragValue::new(&mut m.low).range(0..=127).prefix("From "));
                        ui.add(DragValue::new(&mut m.high).range(0..=127).prefix("to "));
                    });
                    ui.horizontal(|ui| {
                        ui.add(
                            DragValue::new(&mut m.rests)
                                .range(0.0..=0.9)
                                .speed(0.01)
                                .prefix("Rests ")
                                .custom_formatter(|v, _| format!("{:.0} %", v * 100.0)),
                        );
                        ui.add(DragValue::new(&mut m.seed).prefix("Seed "));
                        if ui.small_button("🎲").hint("Another seed").clicked() {
                            m.seed = m.seed.wrapping_add(1);
                        }
                    });
                    Some(Generator::Melody(*m))
                }
                GeneratorKind::Bass => {
                    if g.bass_source.is_none_or(|s| !sources.iter().any(|(c, _)| *c == s)) {
                        g.bass_source = sources.first().map(|(c, _)| *c);
                    }
                    let name = |c: Option<ClipRef>| {
                        sources
                            .iter()
                            .find(|(s, _)| Some(*s) == c)
                            .map_or("No chord clip", |(_, n)| n.as_str())
                            .to_owned()
                    };
                    ComboBox::from_id_salt("bass source")
                        .selected_text(name(g.bass_source))
                        .show_ui(ui, |ui| {
                            for (source, track) in &sources {
                                ui.selectable_value(&mut g.bass_source, Some(*source), track);
                            }
                        })
                        .response
                        .hint("The clip with the chords: the same scene, or the same start on the timeline");
                    ui.horizontal(|ui| {
                        ui.add(DragValue::new(&mut g.bass_step).range(10.0..=3_840.0).suffix(" ticks"));
                        ui.add(DragValue::new(&mut g.bass_octaves).range(0..=4).prefix("Octaves down "));
                    });
                    g.bass_source.map(|source| Generator::Bass {
                        source,
                        step: g.bass_step,
                        octaves: g.bass_octaves,
                    })
                }
            };
            ui.separator();
            ui.checkbox(&mut g.replace, "Replace the notes in the range");
            ui.weak(format!(
                "Range: {} · scale {}",
                if state_has_selection(range, midi) { "the selection" } else { "the loop" },
                scale.name()
            ));
            if ui
                .add_enabled(generator.is_some(), egui::Button::new("Generate"))
                .why("Generate: choose a clip with chords first")
                .clicked()
                && let Some(generator) = generator
            {
                actions.push(Action::GenerateNotes(clip, generator, range.0, range.1, g.replace));
            }
        });
    state.generate.open = open;
}

/// Tell if the range is not the loop range of the clip: it comes from the selection.
fn state_has_selection(range: (f64, f64), midi: &MidiClip) -> bool {
    range != (midi.loop_start(), midi.length())
}

/// The step input: while the transport stops and "Step" is on, the notes
/// that the keys track and the armed tracks play go in at the insert marker
/// (only the notes of the clip track when the keys play it). When all keys are
/// up, the chord goes into the clip and the marker moves one grid step.
pub(super) fn step_input(
    controller: &Controller,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    track: TrackId,
    midi: &MidiClip,
    step: f64,
    actions: &mut Vec<Action>,
) {
    let events: Vec<(u64, TrackId, MidiEvent)> = controller.step_events(state.step_seen).collect();
    if let Some((last, ..)) = events.last() {
        state.step_seen = *last;
    }
    if !state.step_input || controller.settings().playing {
        state.step_held.clear();
        state.step_chord.clear();
        return;
    }
    // The notes of the clip track, or of all played tracks when the keys do
    // not play the clip track: the user can play into a clip of another track.
    let own = controller.live_tracks().contains(&track);
    let played: Vec<MidiEvent> = events
        .into_iter()
        .filter(|(_, from, _)| !own || *from == track)
        .map(|(.., event)| event)
        .collect();
    hold_step_notes(state, &played);
    if state.step_held.is_empty() && !state.step_chord.is_empty() {
        let start = state.insert;
        let chord = std::mem::take(&mut state.step_chord);
        if start + 1.0 > midi.length() {
            return;
        }
        let new: Vec<Note> = chord
            .into_iter()
            .map(|(pitch, velocity)| {
                Note::new(start, step.min(midi.length() - start), pitch, velocity)
            })
            .collect();
        let mut notes = midi.notes().to_vec();
        notes.extend(new.iter().copied());
        state.selection = new;
        state.insert = start + step;
        actions.push(Action::SetNotes(clip, notes, "Step input".into()));
    }
}

/// Keep the keys that are down and the notes of the next step.
fn hold_step_notes(state: &mut ClipEditorUi, played: &[MidiEvent]) {
    for event in played {
        match *event {
            MidiEvent::NoteOn { pitch, velocity } => {
                state.step_held.push(pitch);
                if !state.step_chord.iter().any(|(p, _)| *p == pitch) {
                    state.step_chord.push((pitch, velocity));
                }
            }
            MidiEvent::NoteOff { pitch, .. } => state.step_held.retain(|p| *p != pitch),
            MidiEvent::Control { .. } => {}
        }
    }
}

/// The keys of the step input that were pressed in this frame.
#[derive(Clone, Copy, Default)]
pub(super) struct StepKeys {
    /// Right: a rest, the marker moves one step.
    pub rest: bool,
    /// Left: the marker moves one step back and the notes stay.
    pub left: bool,
    /// Backspace: the marker moves one step back and the notes there go.
    pub back: bool,
}

/// Apply the step input keys to the insert marker and the notes.
pub(super) fn step_keys(
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    step: f64,
    keys: StepKeys,
    actions: &mut Vec<Action>,
) {
    if keys.rest {
        state.insert = (state.insert + step).min(midi.length());
    }
    if keys.left {
        state.insert = (state.insert - step).max(0.0);
        state.selection.clear();
    }
    if keys.back {
        let start = (state.insert - step).max(0.0);
        let notes: Vec<Note> = midi
            .notes()
            .iter()
            .filter(|n| !(n.start >= start - 0.5 && n.start < state.insert - 0.5))
            .copied()
            .collect();
        state.insert = start;
        state.selection.clear();
        if notes.len() != midi.notes().len() {
            actions.push(Action::SetNotes(clip, notes, "Step back".into()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_chord_waits_for_all_keys_up() {
        let mut state = ClipEditorUi::default();
        let on = |pitch| MidiEvent::NoteOn {
            pitch,
            velocity: 90,
        };
        let off = MidiEvent::note_off;
        hold_step_notes(&mut state, &[on(60), on(64)]);
        hold_step_notes(&mut state, &[off(60)]);
        assert_eq!(state.step_held, [64], "one key is still down");
        hold_step_notes(&mut state, &[on(67), off(64), off(67)]);
        assert!(state.step_held.is_empty());
        assert_eq!(state.step_chord, [(60, 90), (64, 90), (67, 90)]);
    }

    #[test]
    fn step_keys_add_rests_and_go_back() {
        let clip = ClipRef::Slot(TrackId(1), 0);
        let midi = MidiClip::new(
            vec![
                Note::new(0.0, 240.0, 60, 100),
                Note::new(240.0, 240.0, 62, 100),
            ],
            3_840.0,
            true,
        );
        let mut state = ClipEditorUi::default();
        let mut actions = Vec::new();
        state.insert = 480.0;
        let rest = StepKeys {
            rest: true,
            ..StepKeys::default()
        };
        step_keys(&mut state, clip, &midi, 240.0, rest, &mut actions);
        assert_eq!(state.insert, 720.0, "a rest");
        let left = StepKeys {
            left: true,
            ..StepKeys::default()
        };
        step_keys(&mut state, clip, &midi, 240.0, left, &mut actions);
        assert_eq!(state.insert, 480.0, "back without a removal");
        assert!(actions.is_empty());
        let back = StepKeys {
            back: true,
            ..StepKeys::default()
        };
        step_keys(&mut state, clip, &midi, 240.0, back, &mut actions);
        assert_eq!(state.insert, 240.0);
        let [Action::SetNotes(_, notes, _)] = actions.as_slice() else {
            panic!("one note edit");
        };
        assert_eq!(notes.len(), 1, "the note of the last step goes away");
    }
}
