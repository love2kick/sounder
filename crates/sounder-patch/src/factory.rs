//! The factory patches. Each one is built through the edit API of
//! [`crate::model`], like the console and the agents build a patch.

use crate::library::ModuleKind;
use crate::model::{EditError, Graph, ModuleId, Patch, PatchKind};
use crate::panel::{Control, PanelItem, Source};

/// Give all factory patches.
pub fn all() -> Vec<Patch> {
    vec![
        subtractive(),
        fm_keys(),
        granular(),
        step_drums(),
        dub_delay(),
        spectral(),
    ]
}

/// Give the factory patch with this name (any case), or `None`.
pub fn by_name(name: &str) -> Option<Patch> {
    all()
        .into_iter()
        .find(|p| p.name.eq_ignore_ascii_case(name))
}

/// Give the patch of a new Sounder Patch instrument: a saw through a low
/// pass, with an envelope on the level. Knob 1 moves the cutoff.
pub fn init_instrument() -> Patch {
    build_init_instrument().expect("the init patch uses only valid ports and parameters")
}

fn build_init_instrument() -> Result<Patch, EditError> {
    let mut patch = Patch::new(PatchKind::Instrument, "Init");
    patch.knobs = vec!["Cutoff".into()];
    let mut b = Builder {
        graph: &mut patch.graph,
    };
    let voice = b.add(ModuleKind::VoiceIn, "Voice", &[])?;
    let osc = b.add(ModuleKind::Osc, "Saw", &[])?;
    let cutoff = b.add(
        ModuleKind::Knob,
        "Cutoff",
        &[("Knob", 1.0), ("Min", -24.0), ("Max", 24.0)],
    )?;
    let filter = b.add(ModuleKind::Filter, "Low pass", &[("Cutoff", 2_000.0)])?;
    let env = b.add(ModuleKind::Adsr, "Amp env", &[])?;
    let vca = b.add(ModuleKind::Multiply, "VCA", &[])?;
    let level = b.add(ModuleKind::Scale, "Level", &[("Gain", 0.3)])?;
    let out = b.add(ModuleKind::AudioOut, "Out", &[])?;
    b.wire(voice, "Pitch", osc, "Pitch")?;
    b.wire(voice, "Gate", env, "Gate")?;
    b.wire(voice, "Trigger", env, "Retrigger")?;
    b.wire(osc, "Out", filter, "In")?;
    b.wire(cutoff, "Out", filter, "Cutoff")?;
    b.wire(filter, "Out", vca, "A")?;
    b.wire(env, "Out", vca, "B")?;
    b.wire(vca, "Out", level, "In")?;
    b.wire(level, "Out", out, "L")?;
    b.wire(level, "Out", out, "R")?;
    Ok(patch)
}

/// Give the patch of a new Sounder Patch effect: the input goes to the output.
pub fn init_effect() -> Patch {
    let mut patch = Patch::new(PatchKind::Effect, "Init");
    let mut connect = || -> Result<(), EditError> {
        let input = patch.graph.add(ModuleKind::AudioIn)?;
        let out = patch.graph.add(ModuleKind::AudioOut)?;
        patch.graph.connect_named(input, "L", out, "L")?;
        patch.graph.connect_named(input, "R", out, "R")
    };
    connect().expect("the init patch uses only valid ports");
    patch
}

/// A small builder over a graph: add modules with parameter values, then cables.
struct Builder<'a> {
    graph: &'a mut Graph,
}

impl Builder<'_> {
    /// Add a module with a name and the parameter values `params` (name, value).
    fn add(
        &mut self,
        kind: ModuleKind,
        name: &str,
        params: &[(&str, f32)],
    ) -> Result<ModuleId, EditError> {
        let id = self.graph.add(kind)?;
        if let Some(module) = self.graph.module_mut(id) {
            module.name = name.to_owned();
            for (param, value) in params {
                module.set_param(&id.to_string(), param, *value)?;
            }
        }
        Ok(id)
    }

    /// Add a Core module with its code.
    fn core(&mut self, name: &str, code: &str) -> Result<ModuleId, EditError> {
        let id = self.add(ModuleKind::Core, name, &[])?;
        if let Some(module) = self.graph.module_mut(id) {
            module.set_code(code)?;
        }
        Ok(id)
    }

    /// Add a knob module for panel knob `slot` (from 1) with the range from `min` to `max`.
    fn knob(&mut self, name: &str, slot: u8, min: f32, max: f32) -> Result<ModuleId, EditError> {
        self.add(
            ModuleKind::Knob,
            name,
            &[("Knob", f32::from(slot)), ("Min", min), ("Max", max)],
        )
    }

    /// Connect output `output` of `from` to input `input` of `to`, by port names.
    fn wire(
        &mut self,
        from: ModuleId,
        output: &str,
        to: ModuleId,
        input: &str,
    ) -> Result<(), EditError> {
        self.graph.connect_named(from, output, to, input)
    }
}

/// A classic subtractive synth: two detuned saws, a ladder filter with its
/// envelope and key tracking, an amp envelope, velocity, and a vibrato on
/// the mod wheel. Knobs: cutoff, resonance, filter envelope amount, level.
pub fn subtractive() -> Patch {
    build_subtractive().expect("the factory patch uses only valid ports and parameters")
}

fn build_subtractive() -> Result<Patch, EditError> {
    let mut patch = Patch::new(PatchKind::Instrument, "Classic subtractive");
    patch.tags = vec!["synth".into(), "bass".into(), "lead".into()];
    patch.knobs = vec![
        "Cutoff".into(),
        "Resonance".into(),
        "Env amount".into(),
        "Level".into(),
    ];
    let mut b = Builder {
        graph: &mut patch.graph,
    };
    let voice = b.add(ModuleKind::VoiceIn, "Voice", &[])?;
    let midi = b.add(ModuleKind::MidiIn, "MIDI", &[])?;
    let lfo = b.add(ModuleKind::Lfo, "Vibrato LFO", &[("Rate", 5.5)])?;
    let vibrato = b.add(ModuleKind::Multiply, "Vibrato depth", &[])?;
    let vibrato_scale = b.add(ModuleKind::Scale, "Vibrato range", &[("Gain", 0.5)])?;
    let osc_a = b.add(ModuleKind::Osc, "Saw A", &[("Wave", 0.0)])?;
    let osc_b = b.add(ModuleKind::Osc, "Saw B", &[("Wave", 0.0), ("Fine", 7.0)])?;
    let mix = b.add(ModuleKind::Mix, "Osc mix", &[("Amount", 0.5)])?;
    let cutoff = b.add(
        ModuleKind::Knob,
        "Cutoff",
        &[("Knob", 1.0), ("Min", -36.0), ("Max", 36.0)],
    )?;
    let resonance = b.add(
        ModuleKind::Knob,
        "Resonance",
        &[("Knob", 2.0), ("Min", -0.3), ("Max", 0.6)],
    )?;
    let env_amount = b.add(
        ModuleKind::Knob,
        "Env amount",
        &[("Knob", 3.0), ("Min", 0.0), ("Max", 72.0)],
    )?;
    let level = b.add(
        ModuleKind::Knob,
        "Level",
        &[("Knob", 4.0), ("Min", 0.0), ("Max", 0.8)],
    )?;
    let filter_env = b.add(
        ModuleKind::Adsr,
        "Filter env",
        &[
            ("Attack", 0.004),
            ("Decay", 0.35),
            ("Sustain", 0.25),
            ("Release", 0.3),
        ],
    )?;
    let env_depth = b.add(ModuleKind::Multiply, "Env depth", &[])?;
    let tracking = b.add(
        ModuleKind::Scale,
        "Key tracking",
        &[("Gain", 0.5), ("Offset", -30.0)],
    )?;
    let filter = b.add(
        ModuleKind::Filter,
        "Ladder",
        &[("Type", 4.0), ("Cutoff", 300.0), ("Resonance", 0.3)],
    )?;
    let amp_env = b.add(
        ModuleKind::Adsr,
        "Amp env",
        &[
            ("Attack", 0.003),
            ("Decay", 0.3),
            ("Sustain", 0.8),
            ("Release", 0.25),
        ],
    )?;
    let vca = b.add(ModuleKind::Multiply, "VCA", &[])?;
    let velocity = b.add(
        ModuleKind::Scale,
        "Velocity curve",
        &[("Gain", 0.6), ("Offset", 0.4)],
    )?;
    let dynamics = b.add(ModuleKind::Multiply, "Velocity", &[])?;
    let volume = b.add(ModuleKind::Multiply, "Volume", &[])?;
    let out = b.add(ModuleKind::AudioOut, "Out", &[])?;

    b.wire(midi, "Mod wheel", vibrato, "A")?;
    b.wire(lfo, "Out", vibrato, "B")?;
    b.wire(vibrato, "Out", vibrato_scale, "In")?;
    for osc in [osc_a, osc_b] {
        b.wire(voice, "Pitch", osc, "Pitch")?;
        b.wire(vibrato_scale, "Out", osc, "Pitch")?;
    }
    b.wire(osc_a, "Out", mix, "A")?;
    b.wire(osc_b, "Out", mix, "B")?;
    for env in [filter_env, amp_env] {
        b.wire(voice, "Gate", env, "Gate")?;
        b.wire(voice, "Trigger", env, "Retrigger")?;
    }
    b.wire(filter_env, "Out", env_depth, "A")?;
    b.wire(env_amount, "Out", env_depth, "B")?;
    b.wire(voice, "Pitch", tracking, "In")?;
    b.wire(mix, "Out", filter, "In")?;
    b.wire(env_depth, "Out", filter, "Cutoff")?;
    b.wire(tracking, "Out", filter, "Cutoff")?;
    b.wire(cutoff, "Out", filter, "Cutoff")?;
    b.wire(resonance, "Out", filter, "Resonance")?;
    b.wire(filter, "Out", vca, "A")?;
    b.wire(amp_env, "Out", vca, "B")?;
    b.wire(voice, "Velocity", velocity, "In")?;
    b.wire(vca, "Out", dynamics, "A")?;
    b.wire(velocity, "Out", dynamics, "B")?;
    b.wire(dynamics, "Out", volume, "A")?;
    b.wire(level, "Out", volume, "B")?;
    b.wire(volume, "Out", out, "L")?;
    b.wire(volume, "Out", out, "R")?;
    finish(&mut patch, &[Some(filter), Some(amp_env)])?;
    Ok(patch)
}

/// A dub delay effect: a ping-pong of two delay lines. The repeats go
/// through a low pass and a soft clip in Core code, and back into the
/// first line through a cable loop. Knobs: time, feedback, tone, wet.
pub fn dub_delay() -> Patch {
    build_dub_delay().expect("the factory patch uses only valid ports and parameters")
}

/// The soft clip with the feedback gain of the dub delay, in Core code.
const DUB_CLIP: &str = "\
// The feedback of the repeats with a soft clip: loud repeats get warm, not loud.
in x, amount;
out y;
y = tanh(x * amount * 1.4) / 1.4;
";

fn build_dub_delay() -> Result<Patch, EditError> {
    let mut patch = Patch::new(PatchKind::Effect, "Dub delay");
    patch.tags = vec!["delay".into(), "dub".into(), "echo".into()];
    patch.knobs = vec![
        "Time".into(),
        "Feedback".into(),
        "Tone".into(),
        "Wet".into(),
    ];
    let mut b = Builder {
        graph: &mut patch.graph,
    };
    let input = b.add(ModuleKind::AudioIn, "In", &[])?;
    let mono = b.add(ModuleKind::Mix, "Mono", &[("Amount", 0.5)])?;
    let time = b.add(
        ModuleKind::Knob,
        "Time",
        &[("Knob", 1.0), ("Min", 0.05), ("Max", 0.8)],
    )?;
    let half = b.add(ModuleKind::Scale, "Half time", &[("Gain", 0.5)])?;
    let feedback = b.add(
        ModuleKind::Knob,
        "Feedback",
        &[("Knob", 2.0), ("Min", 0.0), ("Max", 0.95)],
    )?;
    let tone = b.add(
        ModuleKind::Knob,
        "Tone",
        &[("Knob", 3.0), ("Min", -36.0), ("Max", 24.0)],
    )?;
    let wet = b.add(
        ModuleKind::Knob,
        "Wet",
        &[("Knob", 4.0), ("Min", 0.0), ("Max", 1.0)],
    )?;
    let left_line = b.add(
        ModuleKind::Delay,
        "Left line",
        &[("Time", 0.0001), ("Feedback", 0.0), ("Mix", 1.0)],
    )?;
    let right_line = b.add(
        ModuleKind::Delay,
        "Right line",
        &[("Time", 0.0001), ("Feedback", 0.0), ("Mix", 1.0)],
    )?;
    let low_pass = b.add(
        ModuleKind::Filter,
        "Tone filter",
        &[("Type", 0.0), ("Cutoff", 2_500.0), ("Resonance", 0.1)],
    )?;
    let clip = b.core("Repeat clip", DUB_CLIP)?;
    let wet_left = b.add(ModuleKind::Multiply, "Wet left", &[])?;
    let wet_right = b.add(ModuleKind::Multiply, "Wet right", &[])?;
    let out = b.add(ModuleKind::AudioOut, "Out", &[])?;

    b.wire(input, "L", mono, "A")?;
    b.wire(input, "R", mono, "B")?;
    b.wire(mono, "Out", left_line, "In")?;
    b.wire(time, "Out", left_line, "Time")?;
    b.wire(time, "Out", half, "In")?;
    b.wire(half, "Out", right_line, "Time")?;
    b.wire(left_line, "Out", low_pass, "In")?;
    b.wire(tone, "Out", low_pass, "Cutoff")?;
    b.wire(low_pass, "Out", right_line, "In")?;
    b.wire(right_line, "Out", clip, "x")?;
    b.wire(feedback, "Out", clip, "amount")?;
    // The loop: the clipped repeats go back into the left line.
    b.wire(clip, "y", left_line, "In")?;
    b.wire(low_pass, "Out", wet_left, "A")?;
    b.wire(wet, "Out", wet_left, "B")?;
    b.wire(right_line, "Out", wet_right, "A")?;
    b.wire(wet, "Out", wet_right, "B")?;
    b.wire(input, "L", out, "L")?;
    b.wire(input, "R", out, "R")?;
    b.wire(wet_left, "Out", out, "L")?;
    b.wire(wet_right, "Out", out, "R")?;
    finish(&mut patch, &[Some(clip)])?;
    Ok(patch)
}

/// Arrange the modules of a factory patch and give it its panel: a row of
/// knobs for the named knobs, a scope of the first output of each module of
/// `scopes` below them, and the name of the patch.
fn finish(patch: &mut Patch, scopes: &[Option<ModuleId>]) -> Result<(), EditError> {
    patch.graph.arrange();
    let mut title = PanelItem::new(Control::Label);
    title.text = patch.name.clone();
    title.size = (8, 1);
    patch.add_panel_item(title, Some((0, 0)))?;
    for knob in 0..patch.knobs.len() {
        let mut item = PanelItem::new(Control::Knob);
        item.knob = knob as u8;
        patch.add_panel_item(item, Some((3 * knob as u8, 1)))?;
    }
    for (index, module) in scopes.iter().flatten().enumerate() {
        let mut scope = PanelItem::new(Control::Scope);
        scope.source = Some(Source {
            module: module.to_string(),
            output: 0,
        });
        patch.add_panel_item(scope, Some((6 * index as u8, 4)))?;
        let mut value = PanelItem::new(Control::Value);
        value.size = (6, 1);
        value.source = Some(Source {
            module: module.to_string(),
            output: 0,
        });
        patch.add_panel_item(value, Some((6 * index as u8, 7)))?;
    }
    Ok(())
}

/// An FM electric piano of four operators in two stacks: a body (a sine
/// with a modulator of the same ratio and feedback) and a tine (a modulator
/// of ratio 14 with a short decay). Velocity makes it brighter. A chorus
/// for all voices widens it. Knobs: brightness, tine, feedback, level.
pub fn fm_keys() -> Patch {
    build_fm_keys().expect("the factory patch uses only valid ports and parameters")
}

fn build_fm_keys() -> Result<Patch, EditError> {
    let mut patch = Patch::new(PatchKind::Instrument, "FM keys");
    patch.tags = vec!["keys".into(), "synth".into(), "fm".into()];
    patch.knobs = vec![
        "Brightness".into(),
        "Tine".into(),
        "Feedback".into(),
        "Level".into(),
    ];
    let mut b = Builder {
        graph: &mut patch.graph,
    };
    let voice = b.add(ModuleKind::VoiceIn, "Voice", &[])?;
    let brightness = b.knob("Brightness", 1, 0.0, 5.0)?;
    let tine = b.knob("Tine", 2, 0.0, 4.0)?;
    let feedback = b.knob("Feedback", 3, 0.0, 0.5)?;
    let level = b.knob("Level", 4, 0.0, 0.6)?;
    let velocity = b.add(
        ModuleKind::Scale,
        "Velocity curve",
        &[("Gain", 0.8), ("Offset", 0.2)],
    )?;
    let body_env = b.add(
        ModuleKind::Adsr,
        "Body index env",
        &[
            ("Attack", 0.001),
            ("Decay", 1.2),
            ("Sustain", 0.2),
            ("Release", 0.4),
        ],
    )?;
    let tine_env = b.add(
        ModuleKind::Decay,
        "Tine env",
        &[("Attack", 0.0005), ("Decay", 0.3)],
    )?;
    let amp_env = b.add(
        ModuleKind::Adsr,
        "Amp env",
        &[
            ("Attack", 0.002),
            ("Decay", 2.5),
            ("Sustain", 0.35),
            ("Release", 0.45),
        ],
    )?;
    let body_depth = b.add(ModuleKind::Multiply, "Body depth", &[])?;
    let body_index = b.add(ModuleKind::Multiply, "Body index", &[])?;
    let tine_depth = b.add(ModuleKind::Multiply, "Tine depth", &[])?;
    let tine_index = b.add(ModuleKind::Multiply, "Tine index", &[])?;
    let body_mod = b.add(ModuleKind::Operator, "Body modulator", &[("Ratio", 1.0)])?;
    let body = b.add(ModuleKind::Operator, "Body carrier", &[("Ratio", 1.0)])?;
    let tine_mod = b.add(ModuleKind::Operator, "Tine modulator", &[("Ratio", 14.0)])?;
    let tine_carrier = b.add(
        ModuleKind::Operator,
        "Tine carrier",
        &[("Ratio", 1.0), ("Detune", 0.8), ("Level", 0.7)],
    )?;
    let sum = b.add(ModuleKind::Add, "Stacks", &[])?;
    let dynamics = b.add(ModuleKind::Multiply, "Velocity", &[])?;
    let volume = b.add(ModuleKind::Multiply, "Volume", &[])?;
    let chorus = b.add(
        ModuleKind::Chorus,
        "Chorus",
        &[("Rate", 0.6), ("Amount", 0.35), ("Mix", 0.35)],
    )?;
    let out = b.add(ModuleKind::AudioOut, "Out", &[])?;

    b.wire(voice, "Velocity", velocity, "In")?;
    for env in [body_env, amp_env] {
        b.wire(voice, "Gate", env, "Gate")?;
        b.wire(voice, "Trigger", env, "Retrigger")?;
    }
    b.wire(voice, "Trigger", tine_env, "Trigger")?;
    b.wire(body_env, "Out", body_depth, "A")?;
    b.wire(brightness, "Out", body_depth, "B")?;
    b.wire(body_depth, "Out", body_index, "A")?;
    b.wire(velocity, "Out", body_index, "B")?;
    b.wire(tine_env, "Out", tine_depth, "A")?;
    b.wire(tine, "Out", tine_depth, "B")?;
    b.wire(tine_depth, "Out", tine_index, "A")?;
    b.wire(velocity, "Out", tine_index, "B")?;
    for op in [body_mod, body, tine_mod, tine_carrier] {
        b.wire(voice, "Pitch", op, "Pitch")?;
    }
    b.wire(body_index, "Out", body_mod, "Amp")?;
    b.wire(feedback, "Out", body_mod, "Feedback")?;
    b.wire(body_mod, "Out", body, "PM")?;
    b.wire(amp_env, "Out", body, "Amp")?;
    b.wire(tine_index, "Out", tine_mod, "Amp")?;
    b.wire(tine_mod, "Out", tine_carrier, "PM")?;
    b.wire(amp_env, "Out", tine_carrier, "Amp")?;
    b.wire(body, "Out", sum, "A")?;
    b.wire(tine_carrier, "Out", sum, "B")?;
    b.wire(sum, "Out", dynamics, "A")?;
    b.wire(velocity, "Out", dynamics, "B")?;
    b.wire(dynamics, "Out", volume, "A")?;
    b.wire(level, "Out", volume, "B")?;
    b.wire(volume, "Out", chorus, "L")?;
    b.wire(volume, "Out", chorus, "R")?;
    b.wire(chorus, "L", out, "L")?;
    b.wire(chorus, "R", out, "R")?;
    finish(&mut patch, &[Some(body_mod), Some(sum)])?;
    Ok(patch)
}

/// A granular sampler: grains of sample 1 of the instrument at the pitch
/// of each note. Without a sample the grains read a wavetable at C4 that
/// moves slowly, so the patch plays a cloud pad as it is. A slow amp
/// envelope and a reverb for all voices. Knobs: position, spray, size, density.
pub fn granular() -> Patch {
    build_granular().expect("the factory patch uses only valid ports and parameters")
}

fn build_granular() -> Result<Patch, EditError> {
    let mut patch = Patch::new(PatchKind::Instrument, "Granular cloud");
    patch.tags = vec!["pad".into(), "synth".into(), "granular".into()];
    patch.voices = 6;
    patch.knobs = vec![
        "Position".into(),
        "Spray".into(),
        "Size".into(),
        "Density".into(),
        "Level".into(),
    ];
    let mut b = Builder {
        graph: &mut patch.graph,
    };
    let voice = b.add(ModuleKind::VoiceIn, "Voice", &[])?;
    let position = b.knob("Position", 1, -0.3, 0.3)?;
    let spray = b.knob("Spray", 2, 0.0, 0.6)?;
    let size = b.knob("Size", 3, 0.0, 0.3)?;
    let density = b.knob("Density", 4, 0.0, 40.0)?;
    let level = b.knob("Level", 5, 0.0, 0.5)?;
    let root = b.add(ModuleKind::Constant, "C4", &[("Value", 60.0)])?;
    let drift = b.add(
        ModuleKind::Lfo,
        "Table drift",
        &[("Shape", 0.0), ("Rate", 0.07)],
    )?;
    let drift_range = b.add(
        ModuleKind::Scale,
        "Drift range",
        &[("Gain", 0.4), ("Offset", 0.45)],
    )?;
    let source = b.add(ModuleKind::Wavetable, "Source table", &[("Table", 5.0)])?;
    let grain = b.add(
        ModuleKind::Grain,
        "Grains",
        &[
            ("Source", 1.0),
            ("Position", 0.4),
            ("Spray", 0.1),
            ("Size", 0.05),
            ("Density", 12.0),
            ("Pitch spread", 0.1),
            ("Width", 0.9),
            ("Scan", 0.3),
        ],
    )?;
    let amp_env = b.add(
        ModuleKind::Adsr,
        "Amp env",
        &[
            ("Attack", 0.35),
            ("Decay", 1.0),
            ("Sustain", 0.85),
            ("Release", 1.6),
        ],
    )?;
    let vca_left = b.add(ModuleKind::Multiply, "VCA L", &[])?;
    let vca_right = b.add(ModuleKind::Multiply, "VCA R", &[])?;
    let volume_left = b.add(ModuleKind::Multiply, "Volume L", &[])?;
    let volume_right = b.add(ModuleKind::Multiply, "Volume R", &[])?;
    let reverb = b.add(
        ModuleKind::Reverb,
        "Reverb",
        &[("Size", 0.8), ("Damping", 0.55), ("Mix", 0.35)],
    )?;
    let out = b.add(ModuleKind::AudioOut, "Out", &[])?;

    b.wire(drift, "Out", drift_range, "In")?;
    b.wire(root, "Out", source, "Pitch")?;
    b.wire(drift_range, "Out", source, "Position")?;
    b.wire(source, "Out", grain, "In")?;
    b.wire(voice, "Pitch", grain, "Pitch")?;
    b.wire(voice, "Trigger", grain, "Trigger")?;
    b.wire(position, "Out", grain, "Position")?;
    b.wire(spray, "Out", grain, "Spray")?;
    b.wire(size, "Out", grain, "Size")?;
    b.wire(density, "Out", grain, "Density")?;
    b.wire(voice, "Gate", amp_env, "Gate")?;
    b.wire(voice, "Trigger", amp_env, "Retrigger")?;
    b.wire(grain, "L", vca_left, "A")?;
    b.wire(grain, "R", vca_right, "A")?;
    b.wire(amp_env, "Out", vca_left, "B")?;
    b.wire(amp_env, "Out", vca_right, "B")?;
    b.wire(vca_left, "Out", volume_left, "A")?;
    b.wire(vca_right, "Out", volume_right, "A")?;
    b.wire(level, "Out", volume_left, "B")?;
    b.wire(level, "Out", volume_right, "B")?;
    b.wire(volume_left, "Out", reverb, "L")?;
    b.wire(volume_right, "Out", reverb, "R")?;
    b.wire(reverb, "L", out, "L")?;
    b.wire(reverb, "R", out, "R")?;
    finish(&mut patch, &[Some(source), Some(amp_env)])?;
    Ok(patch)
}

/// The steps of the kick, snare and hat patterns of [`step_drums`]: 1 is a
/// hit, a hat step between 0.5 and 1 is a softer hit.
const KICK_STEPS: [f32; 16] = [
    1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0,
];
const SNARE_STEPS: [f32; 16] = [
    0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0,
];
const HAT_STEPS: [f32; 16] = [
    0.6, 0.0, 1.0, 0.0, 0.6, 0.0, 1.0, 0.6, 0.6, 0.0, 1.0, 0.0, 0.6, 0.0, 1.0, 0.8,
];

/// A step-sequenced drum synth: while a key is down, a clock on the 1/16
/// grid of the song plays three 16-step patterns from the first step: a
/// sine kick with a pitch drop, a snare of noise and a tone, and a hat of
/// high noise. Knobs: kick tune, snare tone, hat tone, level.
pub fn step_drums() -> Patch {
    build_step_drums().expect("the factory patch uses only valid ports and parameters")
}

fn build_step_drums() -> Result<Patch, EditError> {
    let mut patch = Patch::new(PatchKind::Instrument, "Step drums");
    patch.tags = vec!["drums".into(), "sequencer".into(), "beat".into()];
    patch.voices = 4;
    patch.knobs = vec![
        "Kick tune".into(),
        "Snare tone".into(),
        "Hat tone".into(),
        "Level".into(),
    ];
    let mut b = Builder {
        graph: &mut patch.graph,
    };
    let voice = b.add(ModuleKind::VoiceIn, "Voice", &[])?;
    let keys = b.add(ModuleKind::Gate, "Keys down", &[("Threshold", 0.5)])?;
    if let Some(module) = b.graph.module_mut(keys) {
        module.voicing = crate::model::Voicing::Mono;
    }
    let start = b.add(ModuleKind::Trigger, "Key start", &[])?;
    let clock = b.add(
        ModuleKind::Clock,
        "1/16 clock",
        &[("Rate", 8.0), ("Sync", 8.0), ("Width", 0.5)],
    )?;
    let run = b.add(ModuleKind::Logic, "Run", &[("Mode", 0.0)])?;
    let kick_tune = b.knob("Kick tune", 1, 28.0, 44.0)?;
    let snare_tone = b.knob("Snare tone", 2, -12.0, 12.0)?;
    let hat_tone = b.knob("Hat tone", 3, -12.0, 12.0)?;
    let level = b.knob("Level", 4, 0.0, 1.0)?;
    let mut lanes = Vec::new();
    for (name, steps) in [
        ("Kick", KICK_STEPS),
        ("Snare", SNARE_STEPS),
        ("Hat", HAT_STEPS),
    ] {
        let mut params: Vec<(String, f32)> = vec![("Steps".into(), 16.0)];
        params.extend(
            steps
                .iter()
                .enumerate()
                .map(|(i, v)| (format!("Step {}", i + 1), *v)),
        );
        let params: Vec<(&str, f32)> = params.iter().map(|(n, v)| (n.as_str(), *v)).collect();
        let seq = b.add(ModuleKind::StepSeq, &format!("{name} steps"), &params)?;
        let hit = b.add(ModuleKind::Multiply, &format!("{name} hit"), &[])?;
        let gate = b.add(
            ModuleKind::Gate,
            &format!("{name} gate"),
            &[("Threshold", 0.3)],
        )?;
        b.wire(run, "Out", seq, "Clock")?;
        b.wire(start, "Out", seq, "Reset")?;
        b.wire(seq, "Value", hit, "A")?;
        b.wire(run, "Out", hit, "B")?;
        b.wire(hit, "Out", gate, "In")?;
        lanes.push((seq, gate));
    }
    let (_, kick_gate) = lanes[0];
    let (_, snare_gate) = lanes[1];
    let (hat_seq, hat_gate) = lanes[2];

    // The kick: a sine that falls from 3 octaves above its tune.
    let kick_env = b.add(
        ModuleKind::Decay,
        "Kick env",
        &[("Attack", 0.001), ("Decay", 0.45)],
    )?;
    let kick_drop = b.add(
        ModuleKind::Decay,
        "Kick drop",
        &[("Attack", 0.0005), ("Decay", 0.06)],
    )?;
    let drop_range = b.add(ModuleKind::Scale, "Drop range", &[("Gain", 36.0)])?;
    let kick_osc = b.add(ModuleKind::Osc, "Kick sine", &[("Wave", 3.0)])?;
    let kick_vca = b.add(ModuleKind::Multiply, "Kick VCA", &[])?;
    let kick_clip = b.add(
        ModuleKind::Clip,
        "Kick drive",
        &[("Mode", 1.0), ("Min", -0.9), ("Max", 0.9)],
    )?;
    b.wire(kick_gate, "Out", kick_env, "Trigger")?;
    b.wire(kick_gate, "Out", kick_drop, "Trigger")?;
    b.wire(kick_drop, "Out", drop_range, "In")?;
    b.wire(kick_tune, "Out", kick_osc, "Pitch")?;
    b.wire(drop_range, "Out", kick_osc, "Pitch")?;
    b.wire(kick_osc, "Out", kick_vca, "A")?;
    b.wire(kick_env, "Out", kick_vca, "B")?;
    b.wire(kick_vca, "Out", kick_clip, "In")?;

    // The snare: band-passed noise and a short tone.
    let noise = b.add(ModuleKind::Noise, "Noise", &[])?;
    let snare_filter = b.add(
        ModuleKind::Filter,
        "Snare filter",
        &[("Type", 1.0), ("Cutoff", 2_200.0), ("Resonance", 0.2)],
    )?;
    let snare_env = b.add(
        ModuleKind::Decay,
        "Snare env",
        &[("Attack", 0.001), ("Decay", 0.2)],
    )?;
    let snare_vca = b.add(ModuleKind::Multiply, "Snare VCA", &[])?;
    let body_pitch = b.add(ModuleKind::Constant, "Snare body pitch", &[("Value", 55.0)])?;
    let body = b.add(ModuleKind::Osc, "Snare body", &[("Wave", 2.0)])?;
    let body_env = b.add(
        ModuleKind::Decay,
        "Body env",
        &[("Attack", 0.001), ("Decay", 0.09)],
    )?;
    let body_vca = b.add(ModuleKind::Multiply, "Body VCA", &[])?;
    let snare_mix = b.add(ModuleKind::Mix, "Snare mix", &[("Amount", 0.3)])?;
    let snare_gain = b.add(ModuleKind::Scale, "Snare gain", &[("Gain", 3.0)])?;
    b.wire(noise, "Out", snare_filter, "In")?;
    b.wire(snare_tone, "Out", snare_filter, "Cutoff")?;
    b.wire(snare_gate, "Out", snare_env, "Trigger")?;
    b.wire(snare_gate, "Out", body_env, "Trigger")?;
    b.wire(snare_filter, "Out", snare_gain, "In")?;
    b.wire(snare_gain, "Out", snare_vca, "A")?;
    b.wire(snare_env, "Out", snare_vca, "B")?;
    b.wire(body_pitch, "Out", body, "Pitch")?;
    b.wire(snare_tone, "Out", body, "Pitch")?;
    b.wire(body, "Out", body_vca, "A")?;
    b.wire(body_env, "Out", body_vca, "B")?;
    b.wire(snare_vca, "Out", snare_mix, "A")?;
    b.wire(body_vca, "Out", snare_mix, "B")?;

    // The hat: high noise, its step value is its level.
    let hat_filter = b.add(
        ModuleKind::Filter,
        "Hat filter",
        &[("Type", 2.0), ("Cutoff", 7_500.0), ("Resonance", 0.3)],
    )?;
    let hat_env = b.add(
        ModuleKind::Decay,
        "Hat env",
        &[("Attack", 0.0005), ("Decay", 0.07)],
    )?;
    let hat_level = b.add(ModuleKind::SampleHold, "Hat accent", &[])?;
    let hat_vca = b.add(ModuleKind::Multiply, "Hat VCA", &[])?;
    let hat_accent = b.add(ModuleKind::Multiply, "Hat level", &[])?;
    b.wire(noise, "Out", hat_filter, "In")?;
    b.wire(hat_gate, "Out", hat_env, "Trigger")?;
    b.wire(hat_tone, "Out", hat_filter, "Cutoff")?;
    b.wire(hat_seq, "Value", hat_level, "In")?;
    b.wire(hat_gate, "Out", hat_level, "Trigger")?;
    b.wire(hat_filter, "Out", hat_vca, "A")?;
    b.wire(hat_env, "Out", hat_vca, "B")?;
    b.wire(hat_vca, "Out", hat_accent, "A")?;
    b.wire(hat_level, "Out", hat_accent, "B")?;

    let bus = b.add(ModuleKind::Add, "Kick + snare", &[])?;
    let all = b.add(ModuleKind::Add, "Drums", &[])?;
    let volume = b.add(ModuleKind::Multiply, "Volume", &[])?;
    let hat_left = b.add(ModuleKind::Scale, "Hat left", &[("Gain", 0.32)])?;
    let hat_right = b.add(ModuleKind::Scale, "Hat right", &[("Gain", 0.45)])?;
    let out = b.add(ModuleKind::AudioOut, "Out", &[])?;
    b.wire(voice, "Gate", keys, "In")?;
    b.wire(keys, "Out", start, "In")?;
    b.wire(clock, "Out", run, "A")?;
    b.wire(keys, "Out", run, "B")?;
    b.wire(kick_clip, "Out", bus, "A")?;
    b.wire(snare_mix, "Out", bus, "B")?;
    b.wire(bus, "Out", all, "A")?;
    b.wire(all, "Out", volume, "A")?;
    b.wire(level, "Out", volume, "B")?;
    b.wire(hat_accent, "Out", hat_left, "In")?;
    b.wire(hat_accent, "Out", hat_right, "In")?;
    b.wire(volume, "Out", out, "L")?;
    b.wire(volume, "Out", out, "R")?;
    b.wire(hat_left, "Out", out, "L")?;
    b.wire(hat_right, "Out", out, "R")?;
    finish(&mut patch, &[Some(kick_osc), Some(volume)])?;
    Ok(patch)
}

/// A spectral effect: each side goes through a spectral processor that
/// blurs the spectrum in time and can shift it, freeze it or give it random
/// phases, then through a reverb. Knobs: blur, shift, freeze, whisper, mix.
pub fn spectral() -> Patch {
    build_spectral().expect("the factory patch uses only valid ports and parameters")
}

fn build_spectral() -> Result<Patch, EditError> {
    let mut patch = Patch::new(PatchKind::Effect, "Spectral smear");
    patch.tags = vec!["spectral".into(), "fx".into(), "ambient".into()];
    patch.knobs = vec![
        "Blur".into(),
        "Shift".into(),
        "Freeze".into(),
        "Whisper".into(),
        "Mix".into(),
    ];
    let mut b = Builder {
        graph: &mut patch.graph,
    };
    let input = b.add(ModuleKind::AudioIn, "In", &[])?;
    let blur = b.knob("Blur", 1, 0.0, 0.98)?;
    let shift = b.knob("Shift", 2, -24.0, 24.0)?;
    let freeze = b.knob("Freeze", 3, -1.0, 1.0)?;
    let whisper = b.knob("Whisper", 4, 0.0, 0.4)?;
    let mix = b.knob("Mix", 5, 0.0, 1.0)?;
    let left = b.add(
        ModuleKind::Spectral,
        "Spectral L",
        &[("Blur", 0.0), ("Mix", 0.0)],
    )?;
    let right = b.add(
        ModuleKind::Spectral,
        "Spectral R",
        &[("Blur", 0.0), ("Mix", 0.0)],
    )?;
    let reverb = b.add(
        ModuleKind::Reverb,
        "Space",
        &[("Size", 0.75), ("Damping", 0.6), ("Mix", 0.25)],
    )?;
    let out = b.add(ModuleKind::AudioOut, "Out", &[])?;
    for (side, port) in [(left, "L"), (right, "R")] {
        b.wire(input, port, side, "In")?;
        b.wire(freeze, "Out", side, "Freeze")?;
        b.wire(blur, "Out", side, "Blur")?;
        b.wire(shift, "Out", side, "Shift")?;
        b.wire(whisper, "Out", side, "Whisper")?;
        b.wire(mix, "Out", side, "Mix")?;
        b.wire(side, "Out", reverb, port)?;
    }
    b.wire(reverb, "L", out, "L")?;
    b.wire(reverb, "R", out, "R")?;
    finish(&mut patch, &[Some(left)])?;
    if let Some(item) = patch
        .panel
        .iter_mut()
        .find(|i| i.knob == 2 && i.control == Control::Knob)
    {
        item.control = Control::Button;
        item.size = (3, 1);
    }
    Ok(patch)
}
