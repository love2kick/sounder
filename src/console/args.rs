//! Values in a console line: tracks, clips, positions, levels and other values that more than one
//! subject reads.

use std::path::PathBuf;

use sounder_core::level::db_to_gain;
use sounder_core::time::{MAX_TEMPO, MIN_TEMPO, TICKS_PER_QUARTER, TimeSignature, bar_to_ticks};
use sounder_dsp::{ParamInfo, Unit};
use sounder_engine::{
    ChannelTarget, DeviceId, DeviceKind, InstrumentKind, Quantization, ReturnId, TrackId,
};
use sounder_model::{AutomationOwner, AutomationTarget, ClipId, RackOwner};

use crate::controller::ClipRef;

/// The longest loop in bars.
const MAX_LOOP_BARS: u64 = 1_000;

/// Give the rest of the line after the command `name` as a path, or `None` if
/// the line is not this command. A path can have spaces and quotes.
pub(super) fn path_after(line: &str, name: &str) -> Option<String> {
    let rest = line.trim_start().strip_prefix(name)?;
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return None;
    }
    Some(
        rest.trim()
            .trim_matches(|c| c == '"' || c == '\'')
            .to_owned(),
    )
}

/// Join the words of a path with spaces and remove the quotes around it, as
/// `export` does (D125).
pub(super) fn joined_path(words: &[&str]) -> PathBuf {
    PathBuf::from(
        words
            .join(" ")
            .trim_matches(|c| c == '"' || c == '\'')
            .to_owned(),
    )
}

pub(super) fn parse_number<T: std::str::FromStr>(value: &str) -> Result<T, String> {
    value
        .parse()
        .map_err(|_| format!("`{value}` is not a correct number."))
}

/// Read a MIDI value from 0 to 127 (a note number).
pub(super) fn parse_midi_value(value: &str) -> Result<u8, String> {
    let number: u8 = parse_number(value)?;
    if number > 127 {
        return Err("A MIDI note must be 0 to 127.".into());
    }
    Ok(number)
}

pub(super) fn parse_velocity(value: &str) -> Result<u8, String> {
    let velocity = parse_midi_value(value)?;
    if velocity == 0 {
        return Err("The velocity must be 1 to 127.".into());
    }
    Ok(velocity)
}

/// Read a parameter number from 1. Give the index from 0.
pub(super) fn parse_param_index(value: &str) -> Result<usize, String> {
    let number: usize = parse_number(value)?;
    number
        .checked_sub(1)
        .ok_or_else(|| "Parameter numbers start at 1. Type `params <TRACK>` to see them.".into())
}

/// Read a list number from 1.
pub(super) fn parse_list_number(text: &str) -> Result<usize, String> {
    match text.parse::<usize>() {
        Ok(number) if number > 0 => Ok(number),
        _ => Err(format!("{text} is not a number from 1.")),
    }
}

pub(super) fn parse_repeats(value: &str) -> Result<u32, String> {
    let times: u32 = parse_number(value)?;
    if !(1..=256).contains(&times) {
        return Err("The number of times must be 1 to 256.".into());
    }
    Ok(times)
}

pub(super) fn parse_on_off(value: &str) -> Result<bool, String> {
    match value {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => Err(format!("Type `on` or `off`, not `{value}`.")),
    }
}

pub(super) fn parse_bar(value: &str) -> Result<u64, String> {
    let bar: u64 = parse_number(value)?;
    if bar == 0 {
        return Err("Bars start at 1.".into());
    }
    Ok(bar)
}

pub(super) fn parse_loop_bars(value: &str) -> Result<u64, String> {
    let bars: u64 = parse_number(value)?;
    if !(1..=MAX_LOOP_BARS).contains(&bars) {
        return Err(format!(
            "The loop length must be 1 to {MAX_LOOP_BARS} bars."
        ));
    }
    Ok(bars)
}

pub(super) fn parse_tempo(value: &str) -> Result<f64, String> {
    let bpm: f64 = parse_number(value)?;
    if !(MIN_TEMPO..=MAX_TEMPO).contains(&bpm) {
        return Err(format!("The tempo must be {MIN_TEMPO} to {MAX_TEMPO} BPM."));
    }
    Ok(bpm)
}

pub(crate) fn parse_signature(value: &str) -> Result<TimeSignature, String> {
    let message =
        || format!("`{value}` is not a correct time signature. Type for example `4/4` or `6/8`.");
    let (numerator, denominator) = value.split_once('/').ok_or_else(message)?;
    let numerator: u8 = numerator.parse().map_err(|_| message())?;
    let denominator: u8 = denominator.parse().map_err(|_| message())?;
    TimeSignature::new(numerator, denominator).ok_or_else(message)
}

/// Read a device, for example `d3` or `3`.
/// A position on the timeline: a bar, a beat in the bar and a tick in the beat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BarPosition {
    /// The bar, from 1.
    pub bar: u64,
    /// The beat in the bar, from 1.
    pub beat: u32,
    /// The tick in the beat, from 0.
    pub tick: u32,
}

impl BarPosition {
    /// Give the position in ticks for the time signature `signature`.
    pub fn ticks(self, signature: TimeSignature) -> f64 {
        let beat = f64::from(signature.ticks_per_beat());
        bar_to_ticks(self.bar, signature)
            + f64::from(self.beat.saturating_sub(1)) * beat
            + f64::from(self.tick)
    }
}

/// Read a position: `BAR`, `BAR.BEAT` or `BAR.BEAT.TICK`. Bars and beats start at 1.
pub(super) fn parse_bar_position(value: &str) -> Result<BarPosition, String> {
    let message = || {
        format!(
            "`{value}` is not a position. Type BAR, BAR.BEAT or BAR.BEAT.TICK, for example `5.3`."
        )
    };
    let mut parts = value.split('.');
    let bar: u64 = parts
        .next()
        .and_then(|p| p.parse().ok())
        .ok_or_else(message)?;
    let beat: u32 = match parts.next() {
        Some(part) => part.parse().map_err(|_| message())?,
        None => 1,
    };
    let tick: u32 = match parts.next() {
        Some(part) => part.parse().map_err(|_| message())?,
        None => 0,
    };
    if bar == 0 || beat == 0 || parts.next().is_some() {
        return Err(message());
    }
    Ok(BarPosition { bar, beat, tick })
}

pub(super) fn parse_quantization(value: &str) -> Result<Quantization, String> {
    Quantization::parse(value).ok_or_else(|| {
        format!("`{value}` is not a launch grid. Type none, 1/16, 1/8, 1/4, 1, 2 or 4.")
    })
}

/// Read a grid: a note value `1/16`, `1/8`, `1/4` or `1/2`. Give it in ticks.
pub(super) fn parse_grid(value: &str) -> Result<f64, String> {
    let quarter = f64::from(TICKS_PER_QUARTER);
    match value {
        "1/32" => Ok(quarter / 8.0),
        "1/16" => Ok(quarter / 4.0),
        "1/8" => Ok(quarter / 2.0),
        "1/4" => Ok(quarter),
        "1/2" => Ok(quarter * 2.0),
        _ => Err(format!(
            "`{value}` is not a grid. Type 1/32, 1/16, 1/8, 1/4 or 1/2."
        )),
    }
}

/// Read a length in ticks (more than 0).
pub(super) fn parse_ticks(value: &str) -> Result<f64, String> {
    let ticks: f64 = parse_number(value)?;
    if ticks.is_nan() || ticks <= 0.0 {
        return Err("The length must be more than 0 ticks.".into());
    }
    Ok(ticks)
}

/// Read a percent from 0 to 100. Give a part from 0 to 1.
pub(super) fn parse_percent(value: &str) -> Result<f32, String> {
    let percent: f32 = parse_number(value.trim_end_matches('%'))?;
    if !(0.0..=100.0).contains(&percent) {
        return Err("The strength must be 0 to 100 %.".into());
    }
    Ok(percent / 100.0)
}

/// Read a gain as a linear gain (`0.5`) or in decibels (`-6db`).
///
/// The highest gain is `max_db` dB.
pub(super) fn parse_gain(value: &str, max_db: f32) -> Result<f32, String> {
    let lower = value.to_ascii_lowercase();
    let max_gain = db_to_gain(max_db);
    let gain = match lower.strip_suffix("db") {
        Some(db) => {
            let db: f32 = db
                .parse()
                .map_err(|_| format!("`{value}` is not a level in dB."))?;
            if db > max_db {
                return Err(format!("The level must be {max_db} dB or less."));
            }
            db_to_gain(db)
        }
        None => parse_number(&lower)?,
    };
    // A small tolerance: `db_to_gain` of 0 dB is not always exactly 1.
    if !(0.0..=max_gain + 1e-6).contains(&gain) {
        return Err(format!("The gain must be 0 to {max_gain:.0}."));
    }
    Ok(gain.min(max_gain))
}

pub(super) fn parse_track(value: &str) -> Result<TrackId, String> {
    let id: u32 = parse_number(value)?;
    if id == 0 {
        return Err("Track numbers start at 1. Type `tracks` to see them.".into());
    }
    Ok(TrackId(id))
}

/// Read the end of a command that adds a track: nothing, or `after <TRACK>`.
pub(super) fn parse_after(words: &[&str]) -> Result<Option<TrackId>, String> {
    match words {
        [] => Ok(None),
        ["after", track] => parse_track(track).map(Some),
        _ => Err("Type `after <TRACK>` to put the new track next to a track.".into()),
    }
}

/// Read a mixer channel: a track number, a return track (`r1`) or `master`.
pub(super) fn parse_target(value: &str) -> Result<ChannelTarget, String> {
    match value {
        "master" | "m" => Ok(ChannelTarget::Master),
        _ if value.starts_with('r') => parse_return(value).map(ChannelTarget::Return),
        _ => parse_track(value).map(ChannelTarget::Track),
    }
}

/// Read a return track, for example `r1`.
pub(super) fn parse_return(value: &str) -> Result<ReturnId, String> {
    let message = || format!("`{value}` is not a return track. Type for example `r1`.");
    let number = value.strip_prefix('r').ok_or_else(message)?;
    match number.parse::<u32>() {
        Ok(id) if id > 0 => Ok(ReturnId(id)),
        _ => Err(message()),
    }
}

/// Read a clip ID: `c3` or `3`.
pub(super) fn parse_clip(value: &str) -> Result<ClipId, String> {
    let number = value.strip_prefix('c').unwrap_or(value);
    match number.parse::<u32>() {
        Ok(id) if id > 0 => Ok(ClipId(id)),
        _ => Err(format!(
            "`{value}` is not a clip. Type for example `c3`. `clips` shows the clips."
        )),
    }
}

/// Read a MIDI clip: a timeline clip (`c3`) or a slot (`TRACK:SCENE`, like `10:2`).
pub(super) fn parse_clip_ref(value: &str) -> Result<ClipRef, String> {
    match value.split_once(':') {
        Some((track, scene)) => Ok(ClipRef::Slot(parse_track(track)?, parse_scene(scene)?)),
        None => parse_clip(value).map(ClipRef::Timeline),
    }
}

/// Read a scene number (from 1). Give the scene index (from 0).
pub(super) fn parse_scene(value: &str) -> Result<usize, String> {
    let scene: usize = parse_number(value)?;
    if scene == 0 {
        return Err("Scene numbers start at 1. Type `session` to see them.".into());
    }
    Ok(scene - 1)
}

/// A scene for a console command: a scene number, the selected scene, or a selection move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneChoice {
    /// A scene index.
    Index(usize),
    /// The selected scene.
    Selected,
    /// The scene above the selected scene.
    Up,
    /// The scene below the selected scene.
    Down,
}

/// Read a scene number, `selected`, `up` or `down`.
pub(super) fn parse_scene_choice(value: &str) -> Result<SceneChoice, String> {
    Ok(match value {
        "selected" => SceneChoice::Selected,
        "up" => SceneChoice::Up,
        "down" => SceneChoice::Down,
        scene => SceneChoice::Index(parse_scene(scene)?),
    })
}

pub(super) fn parse_device(value: &str) -> Result<DeviceId, String> {
    let number = value.strip_prefix('d').unwrap_or(value);
    match number.parse::<u32>() {
        Ok(id) if id > 0 => Ok(DeviceId(id)),
        _ => Err(format!(
            "`{value}` is not a device. Type for example `d3`. `fx <CHANNEL>` shows the devices."
        )),
    }
}

/// Read a rack: a device (`d3`) or a track with an instrument rack (`4`).
pub(super) fn parse_rack(value: &str) -> Result<RackOwner, String> {
    if value.starts_with('d') {
        parse_device(value).map(RackOwner::Device)
    } else {
        parse_track(value).map(RackOwner::Instrument)
    }
}

/// Read a chain or a pad number (from 1). Give the index (from 0).
pub(super) fn parse_chain(value: &str) -> Result<usize, String> {
    let number: usize = parse_number(value)?;
    number
        .checked_sub(1)
        .ok_or_else(|| "Chain and pad numbers start at 1.".into())
}

/// Read a device kind.
pub(super) fn parse_kind(value: &str) -> Result<DeviceKind, String> {
    DeviceKind::parse(value).ok_or_else(|| {
        format!("`{value}` is not a device. Type for example eq, reverb, chord or audiorack.")
    })
}

/// Read a chain position (from 1). Give the index (from 0).
pub(super) fn parse_position(value: &str) -> Result<usize, String> {
    let number: usize = parse_number(value)?;
    number
        .checked_sub(1)
        .ok_or_else(|| "Positions start at 1.".into())
}

/// Read a drum pad number from 1 to 16. Gives the index from 0.
pub(super) fn parse_pad(value: &str) -> Result<usize, String> {
    let pad: usize = parse_number(value)?;
    if !(1..=sounder_dsp::drums::PADS).contains(&pad) {
        return Err(format!("Pads are 1 to {}.", sounder_dsp::drums::PADS));
    }
    Ok(pad - 1)
}

/// Read an instrument: `synth`, `classic` (the first synth), `sampler`,
/// `drums`, `rack`, or `none` for no instrument.
pub(crate) fn parse_instrument(value: &str) -> Result<Option<InstrumentKind>, String> {
    match value {
        "none" => Ok(None),
        "synth" => Ok(Some(InstrumentKind::Synth2)),
        "classic" => Ok(Some(InstrumentKind::Synth)),
        "rack" => Ok(Some(InstrumentKind::Rack)),
        _ => InstrumentKind::parse(value)
            .filter(|kind| *kind != InstrumentKind::Plugin)
            .map(Some)
            .ok_or_else(|| {
                format!(
                    "`{value}` is not an instrument. Type synth, classic, patch, sampler, drums, rack, external or none."
                )
            }),
    }
}

/// Read an automation owner: a track (`3`), a slot (`TRACK:SCENE`, like
/// `10:2`) or the envelopes of a timeline clip (`TRACK:cCLIP`, like `10:c4`).
pub(crate) fn parse_owner(value: &str) -> Result<AutomationOwner, String> {
    match value.split_once(':') {
        Some((track, clip)) if clip.starts_with('c') => Ok(AutomationOwner::Clip(
            parse_track(track)?,
            parse_clip(clip)?,
        )),
        Some((track, scene)) => Ok(AutomationOwner::Slot(
            parse_track(track)?,
            parse_scene(scene)?,
        )),
        None if value == "master" => Ok(AutomationOwner::Master),
        None if value.starts_with('r') => value[1..]
            .parse()
            .map(|id| AutomationOwner::Return(ReturnId(id)))
            .map_err(|_| format!("`{value}` is not a return track. Type for example `r1`.")),
        None => parse_track(value).map(AutomationOwner::Track),
    }
}

pub(super) fn parse_automation_target(value: &str) -> Result<AutomationTarget, String> {
    AutomationTarget::parse(value).ok_or_else(|| {
        format!(
            "`{value}` is not an automation target. Type volume, pan, mute, xfade, send:r1, d3:2 or inst:4."
        )
    })
}

/// Read an automation value: a number, a gain in dB (`-6db`), or `on` and `off` (1 and 0).
pub(crate) fn parse_automation_value(value: &str) -> Result<f32, String> {
    match value {
        "on" => return Ok(1.0),
        "off" => return Ok(0.0),
        _ => {}
    }
    match value.to_ascii_lowercase().strip_suffix("db") {
        Some(db) => Ok(db_to_gain(parse_number(db.trim_end())?)),
        None => parse_number(value),
    }
}

/// Read the value of a parameter: a number in its stored unit (the step number
/// for a parameter with steps), or a text with the unit such as `50 %`,
/// `250 ms` or `Saw`. An amount also takes a percent without its sign (`50`).
///
/// # Errors
///
/// Gives a message if the text is not a value of the parameter.
pub(super) fn parse_param_value(info: &ParamInfo, text: &str) -> Result<f32, String> {
    match text.parse::<f32>() {
        Ok(number) if info.unit != Unit::Percent => Ok(info.clamp(number)),
        _ => info
            .parse(text)
            .ok_or_else(|| format!("`{text}` is not a value of {}.", info.name)),
    }
}

/// Read points `x:y,x:y,...`, or `off` for no points.
pub(super) fn parse_points(text: &str) -> Result<Vec<[f32; 2]>, String> {
    if text == "off" {
        return Ok(Vec::new());
    }
    text.split(',')
        .map(|point| {
            let (x, y) = point.trim().split_once(':').ok_or_else(|| {
                format!("`{point}` is not a point. Type x:y, for example 0.5:0.8.")
            })?;
            Ok([parse_number(x)?, parse_number(y)?])
        })
        .collect()
}

/// Split a line into words. A text in double quotes is one word, also after `name=`.
pub(super) fn quoted_words(line: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    let mut started = false;
    for c in line.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            c if c.is_whitespace() && !quoted => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            c => {
                word.push(c);
                started = true;
            }
        }
    }
    if quoted {
        return Err("A quote is not closed.".into());
    }
    if started {
        words.push(word);
    }
    Ok(words)
}

/// Give the description of parameter `index` (from 0) of a device or an instrument.
pub(super) fn param_of(
    infos: &'static [ParamInfo],
    index: usize,
) -> Result<&'static ParamInfo, String> {
    let count = infos.len();
    infos.get(index).ok_or_else(|| {
        format!(
            "There is no parameter {}. The last one is {count}.",
            index + 1
        )
    })
}

/// Give the first word of a text and the rest after it, or `None` if no text follows.
pub(super) fn next_word(text: &str) -> Option<(&str, &str)> {
    text.trim_start().split_once(char::is_whitespace)
}

/// Give a path without the spaces and the quotes around it, or `None` for an empty path.
pub(super) fn unquoted_path(text: &str) -> Option<PathBuf> {
    let path = text.trim().trim_matches(|c| c == '"' || c == '\'');
    (!path.is_empty()).then(|| PathBuf::from(path))
}

/// Read a number from 1. Give the index from 0.
pub(super) fn parse_index(value: &str) -> Result<usize, String> {
    parse_number::<usize>(value)?
        .checked_sub(1)
        .ok_or_else(|| "Numbers start at 1.".to_owned())
}
