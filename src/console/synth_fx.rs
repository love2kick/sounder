//! The effect chain of a Synth v2.

use sounder_engine::TrackId;

use super::args::{parse_track, quoted_words};
use super::synth::SynthCommand;
use crate::controller::Controller;

/// The help lines of this subject.
pub(super) const HELP: &str =
    "  synthfx <TRACK>     Show the effect chain of the Synth v2 of a track: the order, the
                      effects that are on and the numbers of their knobs for `param`.
  synthfx <TRACK> order <FX>...  Put these effects first in this order (hyper, distortion,
                      flanger, phaser, chorus, delay, compressor, reverb, eq, filter).
  synthfx <TRACK> on|off <FX>  Turn an effect of the chain on or off.
";

/// A change of the effect chain of a Synth v2 (console `synthfx`).
#[derive(Debug, Clone, PartialEq)]
pub enum SynthFxCommand {
    /// Show the chain.
    List,
    /// Put these effects first, in this order. The others follow in their order.
    Order(Vec<sounder_dsp::synth2::Fx>),
    /// Turn an effect on (`true`) or off.
    On(sounder_dsp::synth2::Fx, bool),
}

/// Read the name of an effect of the chain of a Synth v2.
pub(crate) fn parse_synth_fx(word: &str) -> Result<sounder_dsp::synth2::Fx, String> {
    use sounder_dsp::synth2::Fx;
    let word = word.to_ascii_lowercase();
    let fx = match word.as_str() {
        "dimension" => Some(Fx::Hyper),
        "drive" | "dist" => Some(Fx::Distortion),
        "ott" | "comp" => Some(Fx::Compressor),
        _ => Fx::ALL
            .into_iter()
            .find(|fx| fx.name().eq_ignore_ascii_case(&word)),
    };
    fx.ok_or_else(|| {
        format!(
            "`{word}` is not an effect of the chain. Type hyper, distortion, flanger, phaser, \
             chorus, delay, compressor, reverb, eq or filter."
        )
    })
}

/// Read the words after `synthfx`.
pub(super) fn parse_synthfx(rest: &str) -> Result<SynthCommand, String> {
    let message = "Type `synthfx <TRACK>`, `synthfx <TRACK> order <FX>...` or \
                   `synthfx <TRACK> on|off <FX>`.";
    let words = quoted_words(rest)?;
    let (track, command) = match words.as_slice() {
        [track] => (track, SynthFxCommand::List),
        [track, order, names @ ..] if order == "order" && !names.is_empty() => {
            let list = names
                .iter()
                .map(|name| parse_synth_fx(name))
                .collect::<Result<_, _>>()?;
            (track, SynthFxCommand::Order(list))
        }
        [track, on, name] if on == "on" || on == "off" => {
            (track, SynthFxCommand::On(parse_synth_fx(name)?, on == "on"))
        }
        _ => return Err(message.into()),
    };
    Ok(SynthCommand::SynthFx(parse_track(track)?, command))
}

/// Run a `synthfx` command, then show the effect chain.
pub(super) fn run_synth_fx(
    controller: &mut Controller,
    track: TrackId,
    command: SynthFxCommand,
) -> Result<(), String> {
    use sounder_dsp::synth2::{self as s2, FX_SLOT1};

    let values = controller
        .project()
        .track(track)
        .and_then(|t| t.instrument.as_ref())
        .filter(|i| i.kind == sounder_engine::InstrumentKind::Synth2 && i.plugin.is_none())
        .map(|i| i.params.clone())
        .ok_or_else(|| format!("Track {track} has no Synth v2."))?;
    let order = s2::chain_order(&values);
    match command {
        SynthFxCommand::List => {}
        SynthFxCommand::Order(first) => {
            let rest = order.iter().filter(|fx| !first.contains(fx));
            let changes: Vec<(usize, f32)> = first
                .iter()
                .chain(rest)
                .enumerate()
                .map(|(place, fx)| (FX_SLOT1 + place, *fx as usize as f32))
                .collect();
            controller.set_instrument_params(track, &changes)?;
        }
        SynthFxCommand::On(fx, on) => {
            controller.set_instrument_param(track, fx.on_param(), f32::from(u8::from(on)))?;
        }
    }
    let values = controller
        .project()
        .track(track)
        .and_then(|t| t.instrument.as_ref())
        .map(|i| i.params.clone())
        .unwrap_or_default();
    let value = |index: usize| {
        values
            .get(index)
            .copied()
            .unwrap_or(s2::PARAMS[index].default)
    };
    for (place, fx) in s2::chain_order(&values).into_iter().enumerate() {
        let (on, knobs) = s2::fx_controls(fx);
        let state = if value(on) > 0.5 { "on " } else { "off" };
        let knobs: Vec<String> = knobs
            .iter()
            .map(|&index| {
                let info = &s2::PARAMS[index];
                format!("{} {}={}", index + 1, info.name, info.format(value(index)))
            })
            .collect();
        say!(
            "{:>2}. {:<10} {state} (param {})  {}",
            place + 1,
            fx.name(),
            on + 1,
            knobs.join(", ")
        );
    }
    Ok(())
}
