//! The factory patches. Each one is built through the edit API of
//! [`crate::model`], like the console and the agents build a patch.

use crate::library::ModuleKind;
use crate::model::{EditError, Graph, ModuleId, Patch, PatchKind};

/// Give all factory patches.
pub fn all() -> Vec<Patch> {
    vec![subtractive(), dub_delay()]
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
    Ok(patch)
}
