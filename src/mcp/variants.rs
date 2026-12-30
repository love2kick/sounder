//! `render_variants`: render 2 to 6 variants of one change on copies of the
//! project and compare them. The project of the person does not change.
//!
//! A change on a track (a parameter, a preset, a device, the volume) can
//! reach only some tracks: the track, its group, the tracks that feed them
//! and the tracks that they reach (see [`live_tracks`]). Only these tracks
//! play in the render of a variant. The other tracks play from one render of
//! their sum before the master ("the rest"), which the render cache keeps
//! for the next call. The master effects play in each variant. The current
//! state renders in the same way, so a variant with the current value has
//! no difference. A change on a return track or on the master renders the
//! full project for each variant.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Value, json};
use sounder_core::buffer::AudioBuffer;
use sounder_core::level::{db_to_gain, gain_to_db};
use sounder_dsp::drums;
use sounder_engine::{ChannelTarget, DeviceId, EngineSettings, TrackId};
use sounder_model::{AutomationPoint, AutomationTarget, Envelope, InstrumentKind, Project};
use sounder_plugin::Owner;

use super::analysis::{self, Analysis};
use super::args::{ParamOwner, param_index, param_owner, param_value, params_of};
use super::audit::{self, Heard, band_power, heard, spread};
use super::ears::files::{RENDER_FOLDER, remove_old_files};
use super::ears::request::check_render_length;
use super::ears::{
    Export, NO_DIFFERENCE, Pictures, Task, cache_folder, clock_at, diff_answer, folder, next_call,
    range_of, rate_of, render_cached, request, run_exports, size_of, tail_of,
};
use super::hearing::{self, Hearing};
use super::limits::tell_limits;
use super::pictures::Canvas;
use super::tools::render::{VariantChange, VariantsArgs};
use super::{synth, timbre};
use crate::controller::synth_edit::SynthOwner;
use crate::controller::{
    Controller, Exporter, Stem, ValueScale, live_project, live_tracks, rest_project, stem_project,
};
use crate::project_io::{ExportContent, ExportProgress, ExportRange, range_ticks};

/// The highest volume of a variant in dB.
const MAX_VOLUME_DB: f32 = 6.0;

/// The default height of each spectrogram of the variant picture.
const PANEL_HEIGHT: u32 = 320;

/// The variants of a change: a label and a copy of the project for each.
type Variants = Vec<(String, Project)>;

/// The render of one state: the mix, the audible share of the changed
/// track and the track alone (`None` without a track).
type Output = (Arc<AudioBuffer>, Option<Heard>, Option<Arc<AudioBuffer>>);

/// One rendered state: the current state or a variant.
struct Rendered {
    label: String,
    analysis: Analysis,
    hearing: Hearing,
    /// The audible share of the changed track, or `None` without a track.
    track: Option<Heard>,
    /// The timbre distance of the changed track alone (the mix without a
    /// track) to the reference sample, or `None` without a reference.
    distance: Option<Distance>,
}

/// The timbre distance of a state to the reference sample.
#[derive(Debug, Clone, Copy)]
struct Distance {
    /// The MFCC distance in dB (see `timbre_compare`).
    mfcc: Option<f64>,
    /// The brightness against the reference in percent (0 is the same).
    brightness_percent: f64,
}

/// Prepare `render_variants`: render the current state and 2 to 6 variants
/// of one change on copies of the project and compare them.
///
/// `presets` holds the preset file of each variant of a `preset` change.
/// `reference` is the checked path of the reference sample, or `None`.
///
/// # Errors
///
/// Gives a message for an incorrect input or a render that is too long.
pub fn render_variants(
    c: &mut Controller,
    args: VariantsArgs,
    presets: Vec<PathBuf>,
    reference: Option<PathBuf>,
) -> Result<Task, String> {
    let (range, range_name) = range_of(args.range.as_deref())?;
    let tail = tail_of(args.tail_seconds, 0.0)?;
    check_render_length(c, range, ExportContent::Mix, tail)?;
    let (start, end) = range_ticks(c.project(), c.settings(), range);
    if end <= start {
        return Err("The range is empty: the arrangement has no clips.".into());
    }
    // The plugins of the copies start from the current plugin states.
    c.store_plugin_states();
    let (variants, track, what) = variants_of(c, &args, &presets)?;
    let mut notes = vec![
        "Each variant is a copy of the project: the project did not change. `vs_now` is the \
         variant minus the current state. `track_audible_percent` is the loudness of the \
         changed track in the mix against its loudness alone (see `mix_audit`)."
            .to_owned(),
    ];
    notes.extend(automation_warning(c, &args, track));
    notes.extend(pad_warning(c, &args));
    let renders = folder(c, RENDER_FOLDER)?;
    remove_old_files(&renders, "variant-", ".wav", 2 * (variants.len() + 1));
    let job = Job {
        exporter: c.exporter(),
        settings: *c.settings(),
        // All copies render the range of the full project.
        range: ExportRange::Ticks(start, end),
        tail,
        start,
        cache: cache_folder(c)?,
        renders,
        call: next_call(),
        options: c.import_options(rate_of(c)),
    };
    let clock = clock_at(c, start);
    let plan = track.map(|t| (t, live_tracks(c.project(), t)));
    let mut states = vec![("now".to_owned(), c.project().clone())];
    states.extend(variants);
    let images = args.images.unwrap_or(true);
    let (width, _) = size_of(args.image_width, None);
    let height = args.image_height.unwrap_or(PANEL_HEIGHT).clamp(240, 1_400) as usize;
    let reference_clock = clock_at(c, 0.0);
    Ok(Box::new(move || {
        let reference = match &reference {
            Some(path) => {
                let sample = analysis::read_file(path, &job.options)?;
                let name = path.display().to_string();
                Some(
                    timbre::measure(&name, &sample, reference_clock)
                        .ok_or_else(|| format!("{name} is silent: nothing to compare."))?,
                )
            }
            None => None,
        };
        let outputs = match plan {
            Some((t, live)) => job.live_renders(&states, t, &live)?,
            None => job.full_renders(&states)?,
        };
        let rendered = outputs
            .into_iter()
            .zip(states)
            .map(|((mix, track, alone), (label, _))| {
                let distance = reference.as_ref().map(|reference| {
                    let sound = alone.as_deref().unwrap_or(&mix);
                    let timbre = timbre::measure(&label, sound, clock.clone());
                    Distance {
                        mfcc: timbre.as_ref().and_then(|t| t.distance(reference)),
                        brightness_percent: timbre
                            .as_ref()
                            .map_or(-100.0, |t| t.brightness_percent(reference)),
                    }
                });
                Rendered {
                    label,
                    analysis: analysis::analyze(&mix),
                    hearing: hearing::listen(&mix, clock.clone()),
                    track,
                    distance,
                }
            })
            .collect::<Vec<_>>();
        let mut pictures = Pictures::new();
        if images {
            pictures.push((
                "variants".to_owned(),
                picture(&rendered[1..], width, height, &range_name).png()?,
            ));
        }
        Ok((answer(&rendered, &what, &range_name, &notes), pictures))
    }))
}

/// The variants of a change, the track that it changes (or `None`) and the change in words.
type Changed = (Variants, Option<TrackId>, String);

/// Make the project copies of the variants.
fn variants_of(
    c: &mut Controller,
    args: &VariantsArgs,
    presets: &[PathBuf],
) -> Result<Changed, String> {
    let count = match args.change {
        VariantChange::Bypass => 2,
        VariantChange::Preset => presets.len(),
        _ => args.values.len(),
    };
    if !(2..=6).contains(&count) {
        return Err("Give 2 to 6 `values`: one for each variant.".into());
    }
    match args.change {
        VariantChange::Param => param_variants(c, args),
        VariantChange::Preset => preset_variants(c, args, presets),
        VariantChange::Patch => patch_variants(c, args),
        VariantChange::Bypass => bypass_variants(c, args),
        VariantChange::Volume => volume_variants(c, args),
    }
}

/// Make a variant for each value of a parameter.
fn param_variants(c: &mut Controller, args: &VariantsArgs) -> Result<Changed, String> {
    let owner = param_owner(args.device, args.track)?;
    let param = args
        .param
        .as_deref()
        .ok_or("Give `param`: the parameter name or number.")?;
    let (infos, _) = params_of(c, owner)?;
    let index = param_index(infos, param)?;
    let info = &infos[index];
    let given = args
        .values
        .iter()
        .map(|value| param_value(info, value))
        .collect::<Result<Vec<f32>, String>>()?;
    let list = given
        .iter()
        .map(|value| {
            let value = info.clamp(*value);
            let (project, set) = match owner {
                ParamOwner::Device(id) => c.project_with_device_param(id, index, value)?,
                ParamOwner::Instrument(t) => c.project_with_instrument_param(t, index, value)?,
            };
            Ok((format!("{} {}", info.name, info.format(set)), project))
        })
        .collect::<Result<Variants, String>>()?;
    tell_limits(c, info.name, ValueScale::Param(info), &given);
    let what = format!("{} of {}", info.name, owner_text(owner));
    Ok((list, track_of(c, owner), what))
}

/// Make a variant for each preset of a device or an instrument.
fn preset_variants(
    c: &mut Controller,
    args: &VariantsArgs,
    presets: &[PathBuf],
) -> Result<Changed, String> {
    let owner = param_owner(args.device, args.track)?;
    let plugin_owner = match owner {
        ParamOwner::Device(id) => Owner::Device(id),
        ParamOwner::Instrument(t) => Owner::Instrument(t),
    };
    let list = presets
        .iter()
        .map(|path| {
            let (project, name) = c.project_with_preset(plugin_owner, path)?;
            Ok((format!("preset {name}"), project))
        })
        .collect::<Result<Variants, String>>()?;
    let what = format!("the preset of {}", owner_text(owner));
    Ok((list, track_of(c, owner), what))
}

/// Make a variant for each patch of a synth.
fn patch_variants(c: &mut Controller, args: &VariantsArgs) -> Result<Changed, String> {
    let owner = synth::owner_of(args.track, args.device)?;
    let list = synth::variant_edits(c, owner, &args.values)?
        .into_iter()
        .map(|(label, edit)| Ok((label, c.project_with_synth_edit(owner, &edit)?)))
        .collect::<Result<Variants, String>>()?;
    let (what, track) = match owner {
        SynthOwner::Track(t) => (format!("the synth of track {t}"), Some(t)),
        SynthOwner::Device(id) => (
            format!("the patch of device {}", id.0),
            track_of(c, ParamOwner::Device(id)),
        ),
    };
    Ok((list, track, what))
}

/// Make the two variants of a device: on and bypassed.
fn bypass_variants(c: &Controller, args: &VariantsArgs) -> Result<Changed, String> {
    let id = DeviceId(args.device.ok_or("Give the `device` of a bypass change.")?);
    if !args.values.is_empty() {
        return Err("A bypass change has no `values`: the variants are on and bypassed.".into());
    }
    let list = [("on", false), ("bypassed", true)]
        .into_iter()
        .map(|(label, bypass)| {
            let mut project = c.project().clone();
            let device = project
                .device_mut(id)
                .ok_or_else(|| format!("Device {id} does not exist."))?;
            device.bypass = bypass;
            Ok((format!("device {} {label}", id.0), project))
        })
        .collect::<Result<Variants, String>>()?;
    let owner = ParamOwner::Device(id);
    let what = format!("the bypass of {}", owner_text(owner));
    Ok((list, track_of(c, owner), what))
}

/// Make a variant for each volume of a track.
fn volume_variants(c: &Controller, args: &VariantsArgs) -> Result<Changed, String> {
    let id = TrackId(args.track.ok_or("Give the `track` of a volume change.")?);
    let track = c.project().track(id);
    let track = track.ok_or_else(|| format!("Track {id} does not exist."))?;
    let current = gain_to_db(track.channel.volume);
    let list = args
        .values
        .iter()
        .map(|value| {
            let (db, label) = volume_db(value, current)?;
            let mut project = c.project().clone();
            set_volume(&mut project, id, db);
            Ok((label, project))
        })
        .collect::<Result<Variants, String>>()?;
    Ok((list, Some(id), format!("the volume of track {id}")))
}

/// Set the volume of track `id` in `project` to `db`. A volume automation
/// lane of the track overrides the fader while the song plays: its points
/// move by the same difference in dB (D99).
fn set_volume(project: &mut Project, id: TrackId, db: f32) {
    let Some(channel) = project.channel_mut(ChannelTarget::Track(id)) else {
        return;
    };
    let factor = db_to_gain(db) / channel.volume.max(f32::MIN_POSITIVE);
    channel.volume = db_to_gain(db);
    let Some(track) = project.track_mut(id) else {
        return;
    };
    let top = db_to_gain(MAX_VOLUME_DB);
    for lane in &mut track.automation {
        if lane.target == AutomationTarget::Volume {
            let points = lane
                .envelope
                .points()
                .iter()
                .map(|p| AutomationPoint {
                    value: (p.value * factor).min(top),
                    ..*p
                })
                .collect();
            lane.envelope = Envelope::new(points);
        }
    }
}

/// Read a volume in dB: a level (a number or a text such as `-6 dB`), or a
/// change from the `current` level in dB (a text such as `-3 dB change`,
/// D128). Gives the level and the label of the variant.
fn volume_db(value: &Value, current: f32) -> Result<(f32, String), String> {
    let error = || format!("`{value}` is not a volume in dB.");
    let (text, change) = match value {
        Value::Number(n) => (n.to_string(), false),
        Value::String(text) => {
            let text = text.trim().to_lowercase();
            match text.strip_suffix("change") {
                Some(rest) => (rest.trim().to_owned(), true),
                None => (text, false),
            }
        }
        _ => return Err(error()),
    };
    let db: f32 = text
        .trim_end_matches("db")
        .trim()
        .parse()
        .map_err(|_| error())?;
    if !change {
        return if (-70.0..=MAX_VOLUME_DB).contains(&db) {
            Ok((db, format!("volume {db} dB")))
        } else {
            Err("The volume must be -70 to 6 dB.".into())
        };
    }
    if !db.is_finite() {
        return Err(error());
    }
    let level = (current + db).clamp(-70.0, MAX_VOLUME_DB);
    // `+ 0.0` gives 0 for -0.
    let level = (level * 10.0).round() / 10.0 + 0.0;
    Ok((level, format!("volume {db:+} dB: {level} dB")))
}

/// Give the track of a parameter owner, or `None` for a device on a return
/// track or the master.
fn track_of(c: &Controller, owner: ParamOwner) -> Option<TrackId> {
    match owner {
        ParamOwner::Instrument(t) => Some(t),
        ParamOwner::Device(id) => match c.project().device_channel(id)? {
            ChannelTarget::Track(t) => Some(t),
            _ => None,
        },
    }
}

/// Give a parameter owner for people.
fn owner_text(owner: ParamOwner) -> String {
    match owner {
        ParamOwner::Device(id) => format!("device {}", id.0),
        ParamOwner::Instrument(t) => format!("the instrument of track {t}"),
    }
}

/// Give a warning if automation of the track sets the changed value while
/// the song plays: then the variants can sound the same.
fn automation_warning(
    c: &Controller,
    args: &VariantsArgs,
    track: Option<TrackId>,
) -> Option<String> {
    let lanes = &c.project().track(track?)?.automation;
    let automated = |target: AutomationTarget| lanes.iter().any(|lane| lane.target == target);
    let found = match args.change {
        VariantChange::Volume => automated(AutomationTarget::Volume),
        VariantChange::Param => {
            let owner = param_owner(args.device, args.track).ok()?;
            let (infos, _) = params_of(c, owner).ok()?;
            let index = param_index(infos, args.param.as_deref()?).ok()?;
            automated(match owner {
                ParamOwner::Device(id) => AutomationTarget::Device(id, index),
                ParamOwner::Instrument(_) => AutomationTarget::Instrument(index),
            })
        }
        _ => false,
    };
    found.then(|| match args.change {
        VariantChange::Volume => "The track has volume automation: each variant moves the \
             automation points by the same difference in dB as the fader."
            .to_owned(),
        _ => "The changed value has automation on the track: the automation sets it while the \
              song plays, so the variants can sound the same."
            .to_owned(),
    })
}

/// Give a warning if the changed parameter is a drum pad parameter that has
/// no effect in the current pad settings (D99): the decay of a sample pad
/// with a sustain of 100 %, or the release of a one-shot sample pad.
fn pad_warning(c: &Controller, args: &VariantsArgs) -> Option<String> {
    if args.change != VariantChange::Param || args.device.is_some() {
        return None;
    }
    let track = TrackId(args.track?);
    let instrument = c.project().track(track)?.instrument.as_ref()?;
    if instrument.kind != InstrumentKind::Drums {
        return None;
    }
    let (infos, _) = params_of(c, ParamOwner::Instrument(track)).ok()?;
    let index = param_index(infos, args.param.as_deref()?).ok()?;
    let reason = pad_param_without_effect(&instrument.params, index)?;
    Some(format!(
        "{} has no effect: {reason} The variants sound the same.",
        infos[index].name
    ))
}

/// Give the reason why the drum machine parameter `index` has no effect
/// with the values `params`, or `None` if it can have an effect.
fn pad_param_without_effect(params: &[f32], index: usize) -> Option<&'static str> {
    let (pad, param) = drums::split_pad_param(index)?;
    if drums::PadMutes::of(params).silent()[pad] {
        return Some(
            "the pad is silent through its mute or the solo of another pad. Turn them off \
             first (`track_set` with `pad`).",
        );
    }
    let value = |param: usize| {
        let index = drums::pad_param(pad, param);
        params.get(index).copied().unwrap_or_default()
    };
    // Voice step 0 is the sample. Mode step 0 is one-shot.
    let sample = value(drums::VOICE).round() == 0.0;
    let one_shot = value(drums::MODE).round() == 0.0;
    match param {
        drums::DECAY if sample && value(drums::SUSTAIN) >= 0.999 => Some(
            "the pad plays a sample with a sustain of 100 %, so the level does not fall. \
             Set a lower Sustain first.",
        ),
        drums::RELEASE if sample && one_shot => Some(
            "the pad is one-shot and plays its sample to the end, with no release. Set the \
             pad Mode to Gate first.",
        ),
        drums::START | drums::END if !sample => {
            Some("only a sample has a start and an end. Set the pad Voice to Sample first.")
        }
        drums::PITCH_TIME if value(drums::PITCH_AMOUNT) == 0.0 => {
            Some("the pitch envelope is 0 semitones. Set the pad Pitch envelope first.")
        }
        _ => None,
    }
}

/// What the worker needs for the renders of the variants.
struct Job {
    exporter: Exporter,
    settings: EngineSettings,
    range: ExportRange,
    tail: f64,
    /// The start of the range in ticks.
    start: f64,
    cache: PathBuf,
    renders: PathBuf,
    call: usize,
    options: sounder_io::import::ImportOptions,
}

impl Job {
    /// Render `project` through the render cache and read it.
    fn cached(&self, project: &Project) -> Result<Arc<AudioBuffer>, String> {
        let summary = render_cached(
            &self.exporter,
            &self.cache,
            project,
            &self.settings,
            self.range,
            self.tail,
        )?;
        self.read(&summary.files)
    }

    /// Read the first file of a render.
    fn read(&self, files: &[PathBuf]) -> Result<Arc<AudioBuffer>, String> {
        let file = files.first().ok_or("The render gave no file.")?;
        analysis::read_file(file, &self.options)
    }

    /// Give an export of `project` into the render folder, as file `name`.
    fn export(&self, project: Project, name: &str) -> Export {
        let (exporter, settings) = (self.exporter.clone(), self.settings);
        let request = request(
            self.renders.join(name),
            self.range,
            self.tail,
            ExportContent::Mix,
        );
        Box::new(move || exporter.export(&project, &settings, &request, &ExportProgress::default()))
    }

    /// Render each state with the tracks of `live` and the rest from one
    /// cached render. Give the mix and the audible share of track `t` of
    /// each state.
    fn live_renders(
        &self,
        states: &[(String, Project)],
        t: TrackId,
        live: &[TrackId],
    ) -> Result<Vec<Output>, String> {
        let now = &states[0].1;
        let rest = self.rest(now, live)?;
        // The masker of the track: all other tracks in the current state.
        let masker = match live {
            [only] if *only == t => rest.clone(),
            _ => self.rest(now, &[t])?,
        };
        let masker = masker.map_or_else(Vec::new, |m| spread(&band_power(&m)));
        let mut exports = Vec::new();
        for (i, (label, project)) in states.iter().enumerate() {
            let mix = live_project(project, live, rest.clone().map(|r| (r, self.start)));
            let alone = stem_project(&live_project(project, live, None), Stem::Track(t));
            let name = |part: &str| format!("variant-{}-{i}{part}.wav", self.call);
            exports.push((label.clone(), self.export(mix, &name(""))));
            exports.push((label.clone(), self.export(alone, &name("-track"))));
        }
        let buffers = run_exports(exports)
            .into_iter()
            .map(|(_, summary)| self.read(&summary?.files))
            .collect::<Result<Vec<_>, String>>()?;
        Ok(buffers
            .chunks(2)
            .map(|pair| {
                let track = heard(&band_power(&pair[1]), &masker);
                (
                    Arc::clone(&pair[0]),
                    Some(track),
                    Some(Arc::clone(&pair[1])),
                )
            })
            .collect())
    }

    /// Give the render of the tracks outside `live` before the master, or
    /// `None` if no track is outside.
    fn rest(&self, now: &Project, live: &[TrackId]) -> Result<Option<Arc<AudioBuffer>>, String> {
        let project = rest_project(now, live);
        if project.tracks().is_empty() {
            return Ok(None);
        }
        self.cached(&project).map(Some)
    }

    /// Render the full copy of each state.
    fn full_renders(&self, states: &[(String, Project)]) -> Result<Vec<Output>, String> {
        states
            .iter()
            .map(|(_, project)| Ok((self.cached(project)?, None, None)))
            .collect()
    }
}

/// Give the spectrograms of the variants under each other on one color scale.
fn picture(variants: &[Rendered], width: usize, height: usize, range: &str) -> Canvas {
    let top = variants
        .iter()
        .map(|v| v.hearing.top_db())
        .fold(f32::MIN, f32::max);
    let panels: Vec<Canvas> = variants
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let title = format!("Variant {} - {} - {range}", i + 1, v.label);
            v.hearing.spectrogram_at(width, height, &title, top)
        })
        .collect();
    Canvas::stack(&panels)
}

/// Give the numbers of one state.
fn numbers(state: &Rendered) -> Value {
    let percent = state.track.and_then(|h| h.percent());
    json!({
        "label": state.label,
        "loudness_lufs": state.analysis.loudness_lufs,
        "true_peak_dbtp": state.analysis.true_peak_dbtp,
        "peak_dbfs": state.analysis.peak_dbfs,
        "bands_db": state.hearing.detail.bands_db,
        "track_audible_percent": percent,
        "track_mark": percent.map(audit::mark),
        "track_drowns_in": state.track.and_then(|h| h.drowns_in()).map(audit::band_name),
        "reference_distance": state.distance.map(|d| json!({
            "mfcc": d.mfcc,
            "brightness_percent": d.brightness_percent,
        })),
    })
}

/// Give the variant that is closest to the reference sample (the lowest
/// MFCC distance) as `(variant number, distance)`, or `None` without a reference.
fn closest(rendered: &[Rendered]) -> Option<(usize, f64)> {
    rendered
        .iter()
        .enumerate()
        .skip(1)
        .filter_map(|(i, r)| Some((i, r.distance?.mfcc?)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// Give the answer of `render_variants`. `rendered` starts with the current state.
fn answer(rendered: &[Rendered], what: &str, range: &str, notes: &[String]) -> Value {
    let now = &rendered[0];
    let mut table = String::from("variant | LUFS | true peak dBTP | track heard % | vs now\n");
    let variants: Vec<Value> = rendered[1..]
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let diff = diff_answer(
                &v.analysis,
                &v.hearing,
                &now.analysis,
                &now.hearing,
                "now",
                range,
            );
            let mut value = numbers(v);
            value["variant"] = json!(i + 1);
            value["vs_now"] = json!({
                "summary": diff["summary"],
                "loudness_lu": diff["difference"]["loudness_lu"],
                "bands_db": diff["difference"]["bands_db"],
            });
            table.push_str(&format!(
                "{} {} | {} | {} | {} | {}\n",
                i + 1,
                v.label,
                v.analysis.loudness_lufs,
                v.analysis.true_peak_dbtp,
                value["track_audible_percent"],
                diff["summary"].as_str().unwrap_or_default(),
            ));
            value
        })
        .collect();
    let mut notes = notes.to_vec();
    let same = variants.iter().all(|v| {
        v["vs_now"]["summary"]
            .as_str()
            .is_some_and(|t| t.starts_with(NO_DIFFERENCE))
    });
    if same {
        notes.push(
            "No variant differs audibly from the current state: the change has no effect in \
             this range. Check the automation, the mode of the device and the range."
                .to_owned(),
        );
    }
    let mut summary = summary(rendered, what, range);
    let best = closest(rendered);
    if let (Some((variant, distance)), Some(now)) = (best, now.distance.and_then(|d| d.mfcc)) {
        summary.push_str(&format!(
            " Closest to the reference: variant {variant} ({}, MFCC distance {distance}, now {now}).",
            rendered[variant].label
        ));
    }
    json!({
        "range": range,
        "change": what,
        "summary": summary,
        "now": numbers(now),
        "variants": variants,
        "closest": best.map(|(variant, distance)| json!({
            "variant": variant,
            "label": rendered[variant].label,
            "mfcc_distance": distance,
        })),
        "table": table,
        "note": notes.join(" "),
    })
}

/// Give the summary line: the range of the loudness and the variants where
/// the changed track is heard most and least.
fn summary(rendered: &[Rendered], what: &str, range: &str) -> String {
    let variants: Vec<(usize, &Rendered)> = rendered.iter().enumerate().skip(1).collect();
    let loudness = |r: &Rendered| r.analysis.loudness_lufs;
    let (low, high) = variants
        .iter()
        .fold((f64::MAX, f64::MIN), |(l, h), (_, r)| {
            (l.min(loudness(r)), h.max(loudness(r)))
        });
    let mut line = format!(
        "{} variants of {what} ({range}): {low} to {high} LUFS.",
        variants.len()
    );
    let heard: Vec<(usize, &str, f64)> = variants
        .iter()
        .filter_map(|(i, r)| Some((*i, r.label.as_str(), r.track?.percent()?)))
        .collect();
    let most = heard.iter().max_by(|a, b| a.2.total_cmp(&b.2));
    let least = heard.iter().min_by(|a, b| a.2.total_cmp(&b.2));
    if let (Some(most), Some(least)) = (most, least) {
        line.push_str(&format!(
            " The changed track is heard most in variant {} ({}, {} %) and least in variant {} \
             ({}, {} %).",
            most.0, most.1, most.2, least.0, least.1, least.2
        ));
    }
    line.push_str(" The project did not change.");
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pad_decay_and_release_without_effect_are_found() {
        let mut params = vec![0.0; drums::PARAM_COUNT];
        let pad = drums::pad_param(3, 0);
        // Pad 4 plays a sample, one-shot, with a sustain of 100 %.
        params[pad + drums::SUSTAIN] = 1.0;
        assert!(pad_param_without_effect(&params, pad + drums::DECAY).is_some());
        assert!(pad_param_without_effect(&params, pad + drums::RELEASE).is_some());
        assert!(pad_param_without_effect(&params, pad + drums::CUTOFF).is_none());
        assert!(pad_param_without_effect(&params, drums::VOLUME).is_none());
        // A lower sustain and the gate mode give both an effect.
        params[pad + drums::SUSTAIN] = 0.5;
        params[pad + drums::MODE] = 1.0;
        assert!(pad_param_without_effect(&params, pad + drums::DECAY).is_none());
        assert!(pad_param_without_effect(&params, pad + drums::RELEASE).is_none());
        // A synthesized voice: the decay sets when the one-shot release starts.
        params[pad + drums::VOICE] = 1.0;
        params[pad + drums::SUSTAIN] = 1.0;
        let time = drums::pad_param(3, drums::PITCH_TIME);
        assert!(pad_param_without_effect(&params, time).is_some());
        params[drums::pad_param(3, drums::PITCH_AMOUNT)] = 12.0;
        assert!(pad_param_without_effect(&params, time).is_none());
        let end = drums::pad_param(3, drums::END);
        assert!(pad_param_without_effect(&params, end).is_some());
        params[pad + drums::VOICE] = 0.0;
        assert!(pad_param_without_effect(&params, end).is_none());
        params[pad + drums::VOICE] = 1.0;
        params[pad + drums::MODE] = 0.0;
        params[drums::mute_param(3)] = 1.0;
        assert!(pad_param_without_effect(&params, pad + drums::CUTOFF).is_some());
        assert!(pad_param_without_effect(&params, drums::mute_param(3)).is_none());
        params[drums::mute_param(3)] = 0.0;
        assert!(pad_param_without_effect(&params, pad + drums::DECAY).is_none());
    }

    #[test]
    fn a_volume_is_a_level_or_a_change_from_the_current_level() {
        // D128: the values were levels only, and the help did not say it.
        let (db, label) = volume_db(&json!(-6), -4.0).unwrap();
        assert_eq!((db, label.as_str()), (-6.0, "volume -6 dB"));
        let (db, _) = volume_db(&json!("-6 dB"), -4.0).unwrap();
        assert_eq!(db, -6.0);
        let (db, label) = volume_db(&json!("-3 dB change"), -4.0).unwrap();
        assert_eq!((db, label.as_str()), (-7.0, "volume -3 dB: -7 dB"));
        let (db, label) = volume_db(&json!("+2 dB change"), -4.0).unwrap();
        assert_eq!((db, label.as_str()), (-2.0, "volume +2 dB: -2 dB"));
        let (_, label) = volume_db(&json!("+4 dB change"), -4.0).unwrap();
        assert_eq!(label, "volume +4 dB: 0 dB");
        // A change stops at the top of the fader.
        assert_eq!(
            volume_db(&json!("+20 dB change"), 0.0).unwrap().0,
            MAX_VOLUME_DB
        );
        assert!(volume_db(&json!(9), 0.0).is_err());
        assert!(volume_db(&json!("loud change"), 0.0).is_err());
    }
}
