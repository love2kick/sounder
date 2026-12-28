//! The tool `wavetable_make`.

use serde_json::{Value, json};
use sounder_core::wave::{OSCILLATORS, Recipe, TableData};
use sounder_dsp::synth2 as s2;
use sounder_dsp::wavebank::TableForm;
use sounder_dsp::wavedit::{self, MorphMode};
use sounder_engine::TrackId;
use sounder_model::ClipId;

use super::read::padded;
use crate::controller::Controller;
use crate::controller::mods::ModOwner;
use crate::mcp::tools::synths::{MorphArg, WavetableArgs};

/// The frames of a formula table or a morph without `frames`.
const DEFAULT_FRAMES: usize = 64;

/// Give the answer of `wavetable_make`. `file` is the checked path of `path`.
///
/// # Errors
///
/// Gives a message for no source or more than one, an error of the formula,
/// a file or clip that gives no frames, or a synth that is not a Synth v2.
pub fn wavetable_make(
    c: &mut Controller,
    args: &WavetableArgs,
    file: Option<std::path::PathBuf>,
) -> Result<Value, String> {
    let owner = ModOwner::Track(TrackId(args.track));
    let osc = match args.osc {
        osc @ 1..=3 => usize::from(osc) - 1,
        _ => return Err(format!("`osc` must be 1 to {OSCILLATORS}.")),
    };
    let sources = [
        args.formula.is_some(),
        args.harmonics.is_some(),
        args.factory.is_some(),
        args.clip.is_some(),
        file.is_some(),
    ];
    if sources.iter().filter(|s| **s).count() != 1 {
        return Err("Give one source: `formula`, `harmonics`, `factory`, `clip` or `path`.".into());
    }
    let frames = args.frames.map(|f| f as usize);
    let form = match (args.frame_size, args.cut) {
        (None, None) => TableForm::Auto,
        (Some(size), None) => TableForm::Frames(size as usize),
        (None, Some(cut)) => TableForm::Cut(cut as usize),
        _ => return Err("Give `frame_size` or `cut`, not both.".into()),
    };
    if let Some(text) = &args.formula {
        let expr =
            wavedit::Expr::parse(text).map_err(|e| format!("The formula has an error: {e}."))?;
        let recipe = Recipe::Formula {
            text: text.clone(),
            frames: frames.unwrap_or(if expr.uses_y() { DEFAULT_FRAMES } else { 1 }),
        };
        let name = args.name.as_deref().unwrap_or("Formula");
        c.set_wavetable(owner, osc, Some(TableData::from_recipe(name, recipe)?))?;
    } else if let Some(harmonics) = &args.harmonics {
        let recipe = harmonic_recipe(harmonics, frames, args.morph);
        let name = args.name.as_deref().unwrap_or("Harmonics");
        c.set_wavetable(owner, osc, Some(TableData::from_recipe(name, recipe)?))?;
    } else if let Some(name) = &args.factory {
        if sounder_dsp::wavefactory::table(name).is_none() {
            let names: Vec<&str> = sounder_dsp::wavefactory::names().map(|(n, _)| n).collect();
            return Err(format!(
                "No factory wavetable '{name}'. Use one of: {}.",
                names.join(", ")
            ));
        }
        c.factory_wavetable(owner, osc, name)?;
    } else if let Some(clip) = args.clip {
        let part = match (args.start_seconds, args.seconds) {
            (None, None) => None,
            (start, length) => Some((start.unwrap_or(0.0), length.unwrap_or(20.0))),
        };
        c.wavetable_from_clip_part(owner, osc, ClipId(clip), part, form)?;
    } else if let Some(file) = file {
        c.import_wavetable(owner, osc, &file, form)?;
    }
    let table = c.waves(owner)?.tables[osc]
        .clone()
        .ok_or("The oscillator has no table.")?;
    let instrument = c
        .project()
        .track(TrackId(args.track))
        .and_then(|t| t.instrument.as_ref())
        .ok_or("The track has no instrument.")?;
    let wave = s2::osc_param(osc, s2::WAVE);
    let wave_text = s2::PARAMS[wave].format(padded(&s2::PARAMS, &instrument.params)[wave]);
    Ok(json!({
        "summary": format!(
            "Osc {} plays the table '{}' with {} frames.",
            osc + 1,
            table.name,
            table.frame_count()
        ),
        "osc": osc + 1,
        "table": { "name": table.name, "factory": table.is_factory(), "frames": table.frame_count() },
        "wave": wave_text,
        "note": format!(
            "`Osc {} shape` is the position in the table: a Mod kit route to it sweeps the frames.",
            osc + 1
        ),
    }))
}

/// Give the recipe of a table from harmonic levels: one list for each frame.
/// With `morph` or more `frames` than lists, the lists are key frames and the
/// frames between them come from a morph (default spectral, 64 frames).
fn harmonic_recipe(
    harmonics: &[Vec<f32>],
    frames: Option<usize>,
    morph: Option<MorphArg>,
) -> Recipe {
    let keys = harmonics.len();
    let frames = frames.unwrap_or(if morph.is_some() && keys > 1 {
        DEFAULT_FRAMES
    } else {
        keys
    });
    let morph = (frames != keys || morph.is_some()).then_some(match morph {
        Some(MorphArg::Crossfade) => MorphMode::Crossfade,
        Some(MorphArg::Spectral) | None => MorphMode::Spectral,
    });
    Recipe::Harmonics {
        levels: harmonics.to_vec(),
        frames,
        morph,
    }
}
