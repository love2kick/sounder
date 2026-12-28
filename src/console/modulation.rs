//! The routes and the modulators of the Mod kit.

use sounder_engine::TrackId;

use super::args::{parse_number, parse_track, quoted_words};
use super::synth::SynthCommand;
use crate::controller::{self, Controller};

/// The help lines of this subject.
pub(super) const HELP: &str =
    "  mod <TRACK>         Show the Mod kit routes of the Synth v2 of a track.
  mod <TRACK> add <SOURCE> <PARAM> <AMOUNT> [OPTIONS]
                      Add a route, for example `mod 3 add \"LFO 1\" \"Filter 1 cutoff\" 0.4`.
                      Options: bipolar, unipolar, curve=C, aux=SOURCE, aux=off, on, off.
  mod <TRACK> set <N> [amount=A] [OPTIONS]  Change route N.
  mod <TRACK> remove <N>  Remove route N and the routes on its amount.
";

/// The help lines of the modulators.
pub(super) const HELP_MODULATORS: &str =
    "  mod <TRACK> lfo|env|lane <N> <NAME=VALUE>...  Change LFO 3 to 8, Env 4 to 6 or
                      lane 1 to 4, for example `mod 3 lfo 3 rate=4 shape=square`.
                      LFO: rate (Hz), sync (quarter notes, 0 is free), mode
                      (retrigger, free, oneshot, envelope), phase, delay, rise,
                      sustain, shape (sine, triangle, saw, ramp, square), points
                      (x:y, x:y:curve or x:y:step, with commas).
                      Env: delay, attack, hold, decay, sustain, release,
                      attack_curve, decay_curve, release_curve.
                      Lane: steps (values with commas), length, sync, rate,
                      retrigger (on, off), glide (on, off).
";

/// A change of the Mod kit routes of an instrument (console `mod`).
#[derive(Debug, Clone, PartialEq)]
pub enum ModCommand {
    /// Show the routes.
    List,
    /// Add a route: the source name, the target parameter (name or number) and the options.
    Add(String, String, Vec<RouteOption>),
    /// Change route N (from 0).
    Set(usize, Vec<RouteOption>),
    /// Remove route N (from 0).
    Remove(usize),
    /// Change the settings of a modulator: the kind, the number in the synth
    /// (from 1) and `key=value` pairs.
    Modulator(
        crate::controller::mods::Modulator,
        usize,
        Vec<(String, String)>,
    ),
}

/// One setting of a route in a console `mod` line.
#[derive(Debug, Clone, PartialEq)]
pub enum RouteOption {
    /// The amount from -1 to 1.
    Amount(f32),
    /// The curve from -1 to 1.
    Curve(f32),
    /// The polarity: `true` for bipolar.
    Bipolar(bool),
    /// The aux source by name, or `None` for no aux source.
    Aux(Option<String>),
    /// The route plays or not.
    On(bool),
}

/// Read the words after `mod`.
pub(super) fn parse_mod(rest: &str) -> Result<SynthCommand, String> {
    let message = "Type `mod <TRACK>`, `mod <TRACK> add <SOURCE> <PARAM> <AMOUNT>`, \
                   `mod <TRACK> set <N> ...` or `mod <TRACK> remove <N>`.";
    let words = quoted_words(rest)?;
    let route_number = |text: &str| {
        text.parse::<usize>()
            .ok()
            .and_then(|n| n.checked_sub(1))
            .ok_or_else(|| "Route numbers start at 1. Type `mod <TRACK>` to see them.".to_owned())
    };
    let command = match words.as_slice() {
        [track] => (track, ModCommand::List),
        [track, list] if list == "list" => (track, ModCommand::List),
        [track, add, source, param, amount, options @ ..] if add == "add" => {
            let mut options = parse_route_options(options)?;
            options.insert(0, RouteOption::Amount(parse_number(amount)?));
            (
                track,
                ModCommand::Add(source.clone(), param.clone(), options),
            )
        }
        [track, set, number, options @ ..] if set == "set" && !options.is_empty() => (
            track,
            ModCommand::Set(route_number(number)?, parse_route_options(options)?),
        ),
        [track, remove, number] if remove == "remove" => {
            (track, ModCommand::Remove(route_number(number)?))
        }
        [track, kind, number, settings @ ..]
            if matches!(kind.as_str(), "lfo" | "env" | "lane") && !settings.is_empty() =>
        {
            use crate::controller::mods::Modulator;
            let modulator = match kind.as_str() {
                "lfo" => Modulator::Lfo,
                "env" => Modulator::Env,
                _ => Modulator::Lane,
            };
            let pairs = settings
                .iter()
                .map(|word| {
                    word.split_once('=')
                        .map(|(k, v)| (k.to_owned(), v.to_owned()))
                        .ok_or_else(|| format!("`{word}` is not a setting. Type `name=value`."))
                })
                .collect::<Result<_, _>>()?;
            (
                track,
                ModCommand::Modulator(modulator, parse_number(number)?, pairs),
            )
        }
        _ => return Err(message.into()),
    };
    Ok(SynthCommand::Mod(parse_track(command.0)?, command.1))
}

/// Read the options of a route: `amount=A`, `curve=C`, `bipolar`, `unipolar`,
/// `aux=SOURCE`, `aux=off`, `on` and `off`.
fn parse_route_options(words: &[String]) -> Result<Vec<RouteOption>, String> {
    words
        .iter()
        .map(|word| {
            Ok(match word.split_once('=') {
                Some(("amount", value)) => RouteOption::Amount(parse_number(value)?),
                Some(("curve", value)) => RouteOption::Curve(parse_number(value)?),
                Some(("aux", "off")) => RouteOption::Aux(None),
                Some(("aux", source)) => RouteOption::Aux(Some(source.to_owned())),
                None if word == "bipolar" => RouteOption::Bipolar(true),
                None if word == "unipolar" => RouteOption::Bipolar(false),
                None if word == "on" => RouteOption::On(true),
                None if word == "off" => RouteOption::On(false),
                _ => {
                    return Err(format!(
                        "`{word}` is not a route option. Use amount=A, curve=C, bipolar, \
                         unipolar, aux=SOURCE, aux=off, on or off."
                    ));
                }
            })
        })
        .collect()
}

/// Run a console `mod` command: show, add, change or remove the Mod kit
/// routes of the instrument of a track. Each change shows the routes.
pub(super) fn run_mod(
    controller: &mut Controller,
    track: TrackId,
    command: ModCommand,
) -> Result<(), String> {
    use controller::mods::{ModOwner, parse_target};
    use sounder_modkit::{Route, Source};

    let owner = ModOwner::Track(track);
    let kit = controller.mods(owner)?.kit;
    let apply = |route: &mut Route, options: &[RouteOption]| -> Result<(), String> {
        for option in options {
            match option {
                RouteOption::Amount(amount) => route.amount = *amount,
                RouteOption::Curve(curve) => route.curve = *curve,
                RouteOption::Bipolar(bipolar) => route.bipolar = *bipolar,
                RouteOption::Aux(None) => route.aux = Source::Off,
                RouteOption::Aux(Some(name)) => route.aux = kit.parse_source(name)?,
                RouteOption::On(on) => route.on = *on,
            }
        }
        Ok(())
    };
    match command {
        ModCommand::List => {}
        ModCommand::Add(source, param, options) => {
            let infos = controller.mods(owner)?.infos;
            let mut route = Route::new(
                kit.parse_source(&source)?,
                parse_target(infos, &param)?,
                0.0,
            );
            apply(&mut route, &options)?;
            controller.add_mod_route(owner, route)?;
        }
        ModCommand::Set(index, options) => {
            let mut route = *controller
                .mods(owner)?
                .mods
                .routes
                .get(index)
                .ok_or_else(|| format!("Route {} does not exist.", index + 1))?;
            apply(&mut route, &options)?;
            controller.change_mod_route(owner, index, |r| *r = route)?;
        }
        ModCommand::Remove(index) => controller.remove_mod_route(owner, index)?,
        ModCommand::Modulator(modulator, number, settings) => {
            controller.set_mod_modulator(owner, modulator, number, &settings)?;
        }
    }
    let place = controller.mods(owner)?;
    if place.mods.routes.is_empty() {
        say!(
            "Track {track} has no routes. Add one with `mod {track} add <SOURCE> <PARAM> <AMOUNT>`."
        );
    }
    for index in 0..place.mods.routes.len() {
        say!(
            "{}",
            controller::mods::describe_route(place.kit, place.infos, &place.mods.routes, index)
        );
    }
    Ok(())
}
