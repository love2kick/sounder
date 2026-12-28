//! The tools of `transform`, the generators of `generate` and the scales.

use sounder_core::midi::{NOTE_NAMES, OffsetKind, Scale};
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_model::ProjectScale;
use sounder_model::generate::{ChordKind, Chords, Euclid, Melody};
use sounder_model::transform::ArpOrder;

use super::args::{
    parse_clip_ref, parse_midi_value, parse_number, parse_on_off, parse_ticks, parse_velocity,
};
use crate::controller::{Generator, NoteTool};

/// Read a percent from 0 to 100 (`20` or `20%`) as a part from 0 to 1.
fn parse_part(value: &str) -> Result<f64, String> {
    let percent: f64 = parse_number(value.trim_end_matches('%'))?;
    if !(0.0..=100.0).contains(&percent) {
        return Err("A percent must be 0 to 100.".into());
    }
    Ok(percent / 100.0)
}

/// Read a number of type `T` with a name for the error message.
fn number_of<T: std::str::FromStr>(args: &[&str], index: usize, what: &str) -> Result<T, String> {
    let value = args
        .get(index)
        .ok_or_else(|| format!("The {what} is missing."))?;
    parse_number(value)
}

/// Read the value of a drum note change and check its range.
fn parse_offset(kind: OffsetKind, args: &[&str]) -> Result<NoteTool, String> {
    let value: i8 = number_of(args, 0, "value")?;
    let max = kind.max();
    if !(-max..=max).contains(&value) {
        return Err(format!("The value must be -{max} to {max}."));
    }
    Ok(NoteTool::Offset(kind, value))
}

/// Read a note tool and its arguments for `transform`.
pub(super) fn parse_note_tool(name: &str, args: &[&str]) -> Result<NoteTool, String> {
    let n = |index: usize, what: &str| number_of::<f64>(args, index, what);
    Ok(match name {
        "scale" => NoteTool::TransposeInScale(number_of(args, 0, "number of scale steps")?),
        "invert" => NoteTool::Invert,
        "reverse" => NoteTool::Reverse,
        "stretch" => NoteTool::Stretch(n(0, "factor")?.clamp(0.01, 100.0)),
        "humanize" => NoteTool::Humanize {
            timing: n(0, "time in ticks")?,
            velocity: parse_midi_value(args.get(1).ok_or("The velocity is missing.")?)?,
            length: args.get(2).map_or(Ok(0.0), |v| parse_part(v))?,
        },
        "strum" => NoteTool::Strum(n(0, "time in ticks")?),
        "arp" => NoteTool::Arpeggiate(
            n(0, "step in ticks")?.max(1.0),
            args.get(1)
                .map_or(Some(ArpOrder::Up), |o| ArpOrder::parse(o))
                .ok_or("The order is up, down, updown or random.")?,
        ),
        "chop" => NoteTool::Chop(number_of::<usize>(args, 0, "number of parts")?.clamp(1, 64)),
        "join" => NoteTool::Join,
        "ramp" => NoteTool::VelocityRamp(
            parse_velocity(args.first().ok_or("The first velocity is missing.")?)?,
            parse_velocity(args.get(1).ok_or("The last velocity is missing.")?)?,
        ),
        "spread" => NoteTool::VelocitySpread(n(0, "factor")?.clamp(0.0, 10.0)),
        "length" => NoteTool::SetLength(n(0, "length in ticks")?.max(1.0)),
        "mute" => NoteTool::Mute(parse_on_off(args.first().ok_or("Type `on` or `off`.")?)?),
        "chance" => {
            let percent: u8 = number_of(args, 0, "chance")?;
            NoteTool::Chance(percent.clamp(1, 100))
        }
        "velrange" => NoteTool::VelocityRange(number_of(args, 0, "velocity range")?),
        "pitchoffset" => parse_offset(OffsetKind::Pitch, args)?,
        "panoffset" => parse_offset(OffsetKind::Pan, args)?,
        "decayoffset" => parse_offset(OffsetKind::Decay, args)?,
        _ => return Err(format!("`{name}` is not a transform tool. Type `help`.")),
    })
}

/// Read a generator and its arguments for `generate`.
pub(super) fn parse_generator(
    name: &str,
    args: &[&str],
    options: &[(&str, &str)],
) -> Result<Generator, String> {
    let option = |key: &str| options.iter().find_map(|(k, v)| (*k == key).then_some(*v));
    let n = |index: usize, what: &str| number_of::<f64>(args, index, what);
    Ok(match name {
        "euclid" => Generator::Euclid(Euclid {
            steps: number_of::<usize>(args, 0, "number of steps")?.clamp(1, 64),
            pulses: number_of(args, 1, "number of pulses")?,
            rotation: number_of(args, 2, "rotation")?,
            pitch: parse_midi_value(args.get(3).ok_or("The pitch is missing.")?)?,
            step: n(4, "step in ticks")?.max(1.0),
        }),
        "chords" => Generator::Chords(Chords {
            degrees: args
                .first()
                .ok_or("The scale degrees are missing, for example `1,6,4,5`.")?
                .split(',')
                .map(|d| parse_number::<u8>(d).map(|d| d.clamp(1, 28)))
                .collect::<Result<_, _>>()?,
            kind: match args.get(1).copied() {
                None | Some("triad") => ChordKind::Triad,
                Some("seventh") => ChordKind::Seventh,
                Some(other) => return Err(format!("`{other}` is not triad or seventh.")),
            },
            inversion: option("inv").map_or(Ok(0), parse_number)?,
            octave: option("oct").map_or(Ok(4), parse_number)?,
            length: option("len").map_or(Ok(f64::from(TICKS_PER_QUARTER) * 4.0), parse_ticks)?,
        }),
        "melody" => Generator::Melody(Melody {
            step: n(0, "step in ticks")?.max(1.0),
            low: parse_midi_value(args.get(1).ok_or("The lowest note is missing.")?)?,
            high: parse_midi_value(args.get(2).ok_or("The highest note is missing.")?)?,
            rests: option("rests").map_or(Ok(0.0), parse_part)?,
            seed: option("seed").map_or(Ok(1), parse_number)?,
        }),
        "bass" => Generator::Bass {
            source: parse_clip_ref(args.first().ok_or("The chord clip is missing.")?)?,
            step: n(1, "step in ticks")?.max(1.0),
            octaves: option("oct").map_or(Ok(1), parse_number)?,
        },
        _ => return Err(format!("`{name}` is not a generator. Type `help`.")),
    })
}

/// Read a project scale: a root note name (`c`, `f#`) and a scale name (`minor`, `harmonic minor`).
pub(crate) fn parse_scale(root: &str, scale: &str) -> Result<ProjectScale, String> {
    let root_index = NOTE_NAMES
        .iter()
        .position(|name| name.eq_ignore_ascii_case(root))
        .ok_or_else(|| format!("`{root}` is not a note name. Type C, C#, D, … B."))?;
    let scale = Scale::ALL
        .into_iter()
        .find(|s| s.name().eq_ignore_ascii_case(scale))
        .ok_or_else(|| {
            let names: Vec<&str> = Scale::ALL.iter().map(|s| s.name()).collect();
            format!("`{scale}` is not a scale. Scales: {}.", names.join(", "))
        })?;
    Ok(ProjectScale {
        root: root_index as u8,
        scale,
    })
}
