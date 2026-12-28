//! The "Generate…" window.

use eframe::egui::{self, ComboBox, DragValue, TextEdit, Ui};
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_model::generate::{ChordKind, Chords, Euclid, Melody};
use sounder_model::{MidiClip, SlotClip, TimelineContent};

use super::ClipEditorUi;
use super::midi_tools::tool_scale;
use crate::controller::{ClipRef, Controller, Generator};
use crate::gui::actions::{Action, MidiClipAction};
use crate::gui::info::Hint;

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
                actions.push(MidiClipAction::Generate(clip, generator, range.0, range.1, g.replace).into());
            }
        });
    state.generate.open = open;
}

/// Tell if the range is not the loop range of the clip: it comes from the selection.
fn state_has_selection(range: (f64, f64), midi: &MidiClip) -> bool {
    range != (midi.loop_start(), midi.length())
}
