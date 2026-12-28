//! The factory patch "Step drums": a kick, a snare and a hat that play their own steps.

use super::{Builder, finish};
use crate::library::ModuleKind;
use crate::model::{EditError, ModuleId, Patch, PatchKind};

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
    let (_, kick_gate) = step_lane(&mut b, "Kick", KICK_STEPS, run, start)?;
    let (_, snare_gate) = step_lane(&mut b, "Snare", SNARE_STEPS, run, start)?;
    let hat_lane = step_lane(&mut b, "Hat", HAT_STEPS, run, start)?;
    let (kick_osc, kick_clip) = step_kick(&mut b, kick_gate, kick_tune)?;
    let (noise, snare_mix) = step_snare(&mut b, snare_gate, snare_tone)?;
    let hat_accent = step_hat(&mut b, hat_lane, hat_tone, noise)?;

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

/// Add the step row `name` of the step drums. Give its sequencer and the gate of its hits.
fn step_lane(
    b: &mut Builder<'_>,
    name: &str,
    steps: [f32; 16],
    run: ModuleId,
    start: ModuleId,
) -> Result<(ModuleId, ModuleId), EditError> {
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
    Ok((seq, gate))
}

/// Add the kick of the step drums: a sine that falls from 3 octaves above its tune.
/// Give the oscillator and the output.
fn step_kick(
    b: &mut Builder<'_>,
    kick_gate: ModuleId,
    kick_tune: ModuleId,
) -> Result<(ModuleId, ModuleId), EditError> {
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
    Ok((kick_osc, kick_clip))
}

/// Add the snare of the step drums: band-passed noise and a short tone.
/// Give the noise and the output.
fn step_snare(
    b: &mut Builder<'_>,
    snare_gate: ModuleId,
    snare_tone: ModuleId,
) -> Result<(ModuleId, ModuleId), EditError> {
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
    Ok((noise, snare_mix))
}

/// Add the hat of the step drums: high noise, its step value is its level.
/// The lane is its sequencer and its gate. Give the output.
fn step_hat(
    b: &mut Builder<'_>,
    (hat_seq, hat_gate): (ModuleId, ModuleId),
    hat_tone: ModuleId,
    noise: ModuleId,
) -> Result<ModuleId, EditError> {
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
    Ok(hat_accent)
}
