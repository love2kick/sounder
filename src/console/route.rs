//! The voice route of a Synth v2.

use sounder_engine::TrackId;

use super::args::{parse_number, parse_points, parse_track, quoted_words};
use super::synth::SynthCommand;
use crate::controller::{self, Controller};

/// The help lines of this subject.
pub(super) const HELP: &str =
    "  route <TRACK>       Show the voice route of the Synth v2 of a track: the links, the order
                      of the nodes and the links that read the frame before (feedback).
  route <TRACK> preset serial|parallel|fx  Put a ready route: classic serial, parallel,
                      or filter into FX (filter 1, filter 2, FX 1, FX 2).
  route <TRACK> link <FROM> <TO> [LEVEL]  Link two nodes (level -2 to 2, default 1).
                      Nodes: osc1 osc2 osc3 sub noise ring filter1 filter2 fx1 fx2 fx3
                      fx4 out. A link into an oscillator modulates its phase. Set the
                      inserts with `param`: \"FX 1 type\" (Soft drive, Hard drive, Tube
                      drive, Fold, Crush, Comb, Shift, Ring, Delay, Formant) and so on.
  route <TRACK> unlink <FROM> <TO>  Remove a link. No links: the fixed flow.
  route <TRACK> response <1|2> <X:Y,...>|off  Set the response of the \"Drawn\" type of
                      a filter: x from 4 octaves below to 4 above the cutoff, y from
                      -24 dB to +24 dB (0.5 is 0 dB).
";

/// A change of the voice route of a Synth v2 (console `route`).
#[derive(Debug, Clone, PartialEq)]
pub enum RouteCommand {
    /// Show the route.
    List,
    /// Put a ready route.
    Preset(crate::controller::RoutePreset),
    /// Link two nodes with a level.
    Link(sounder_core::route::Node, sounder_core::route::Node, f32),
    /// Remove a link.
    Unlink(sounder_core::route::Node, sounder_core::route::Node),
    /// Set the drawn response of a filter (from 0, no points: the default).
    Response(usize, Vec<[f32; 2]>),
}

/// Read the words after `route`.
pub(super) fn parse_route(rest: &str) -> Result<SynthCommand, String> {
    use crate::controller::RoutePreset;
    use sounder_core::route::Node;
    let message = "Type `route <TRACK>`, `route <TRACK> preset serial|parallel|fx`, \
                   `route <TRACK> link <FROM> <TO> [LEVEL]`, `route <TRACK> unlink <FROM> <TO>` \
                   or `route <TRACK> response <1|2> <X:Y,...>|off`.";
    let words = quoted_words(rest)?;
    let node = |word: &str| {
        Node::parse(word).ok_or_else(|| {
            format!(
                "`{word}` is not a node. Type osc1, osc2, osc3, sub, noise, ring, filter1, \
                 filter2, fx1 to fx4 or out."
            )
        })
    };
    let (track, command) = match words.as_slice() {
        [track] => (track, RouteCommand::List),
        [track, preset, name] if preset == "preset" => (
            track,
            RouteCommand::Preset(RoutePreset::parse(name).ok_or_else(|| {
                format!("`{name}` is not a route preset. Type serial, parallel or fx.")
            })?),
        ),
        [track, link, from, to, level @ ..] if link == "link" && level.len() <= 1 => {
            let level = level.first().map_or(Ok(1.0), |l| parse_number(l))?;
            (track, RouteCommand::Link(node(from)?, node(to)?, level))
        }
        [track, unlink, from, to] if unlink == "unlink" => {
            (track, RouteCommand::Unlink(node(from)?, node(to)?))
        }
        [track, response, filter, points] if response == "response" => {
            let filter = match filter.as_str() {
                "1" => 0,
                "2" => 1,
                _ => return Err(format!("`{filter}` is not a filter. Type 1 or 2.")),
            };
            (track, RouteCommand::Response(filter, parse_points(points)?))
        }
        _ => return Err(message.into()),
    };
    Ok(SynthCommand::Route(parse_track(track)?, command))
}

/// Run a console `route` command and show the route of the track.
pub(super) fn run_route(
    controller: &mut Controller,
    track: TrackId,
    command: RouteCommand,
) -> Result<(), String> {
    use controller::mods::ModOwner;

    let owner = ModOwner::Track(track);
    match command {
        RouteCommand::List => {}
        RouteCommand::Preset(preset) => {
            controller.route_preset(owner, preset)?;
            say!("Route preset: {}.", preset.name());
        }
        RouteCommand::Link(from, to, level) => controller.link_nodes(owner, from, to, level)?,
        RouteCommand::Unlink(from, to) => controller.unlink_nodes(owner, from, to)?,
        RouteCommand::Response(filter, points) => {
            controller.set_filter_response(owner, filter, points)?;
        }
    }
    let route = controller.route(owner)?.clone();
    let links = controller.route_links(owner)?;
    let schedule =
        sounder_dsp::synth2::route::Schedule::compile(&sounder_core::route::RoutePatch {
            links: links.clone(),
            ..Default::default()
        });
    let delayed = schedule.delayed_links();
    if route.links.is_empty() {
        say!("Fixed flow (no drawn links):");
    }
    for link in &links {
        let note = if delayed.contains(&(link.from, link.to)) {
            " (frame before)"
        } else {
            ""
        };
        say!("  {} -> {}  {:.2}{note}", link.from, link.to, link.level);
    }
    let order: Vec<&str> = schedule.order().iter().map(|n| n.name()).collect();
    say!("Order: {}", order.join(", "));
    for (filter, points) in route.responses.iter().enumerate() {
        if !points.is_empty() {
            let points: Vec<String> = points.iter().map(|[x, y]| format!("{x}:{y}")).collect();
            say!("Filter {} response: {}", filter + 1, points.join(","));
        }
    }
    Ok(())
}
