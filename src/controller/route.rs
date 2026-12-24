//! The voice route of Synth v2.
//!
//! A Synth v2 keeps a [`RoutePatch`] in its instrument model: the links
//! between the oscillators, the filters, the inserts and the output, and the
//! drawn filter responses. A change makes one undo step and a new render
//! graph: the new synth compiles the route, and the graph swap moves it into
//! the running synth (see `sounder_dsp::synth2::route`).

use sounder_core::route::{FILTERS, Link, MAX_LINKS, MAX_RESPONSE_POINTS, Node, RoutePatch};
use sounder_dsp::synth2::{FILTER_ROUTING, INSERT_TYPE, insert_param};
use sounder_engine::InstrumentKind;
use sounder_model::RackOwner;

use super::Controller;
use super::mods::ModOwner;
use super::racks::set_chain_param;

/// A ready route of the routing page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoutePreset {
    /// The fixed flow: filter 2 after filter 1.
    Serial,
    /// The fixed flow: filter 1 and filter 2 next to each other.
    Parallel,
    /// The sources into filter 1 and filter 2, then FX 1 and FX 2.
    FilterIntoFx,
}

impl RoutePreset {
    /// Give the name for people.
    pub fn name(self) -> &'static str {
        match self {
            Self::Serial => "Classic serial",
            Self::Parallel => "Parallel",
            Self::FilterIntoFx => "Filter into FX",
        }
    }

    /// Read a preset from a console word: `serial`, `parallel` or `fx`.
    pub fn parse(word: &str) -> Option<Self> {
        match word.to_ascii_lowercase().as_str() {
            "serial" | "classic" => Some(Self::Serial),
            "parallel" => Some(Self::Parallel),
            "fx" | "filter-fx" | "filterfx" => Some(Self::FilterIntoFx),
            _ => None,
        }
    }
}

/// The insert types that "Filter into FX" gives to FX 1 and FX 2 when they are off: a soft drive and a delay.
const FX_PRESET_TYPES: [f32; 2] = [1.0, 9.0];

impl Controller {
    /// Give the parameter values and the voice route of the Synth v2 of `owner`.
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument does not exist or is not a Synth v2.
    fn route_place(&self, owner: ModOwner) -> Result<(&[f32], &RoutePatch), String> {
        let instrument = match owner {
            ModOwner::Track(track) => self
                .project
                .track(track)
                .and_then(|t| t.instrument.as_ref())
                .map(|i| (i.kind, i.plugin.is_some(), i.params.as_slice(), &i.route))
                .ok_or_else(|| format!("Track {track} is not a MIDI track."))?,
            ModOwner::Chain(track, chain) => self
                .project
                .rack(RackOwner::Instrument(track))
                .and_then(|r| r.chains.get(chain))
                .and_then(|c| c.instrument.as_ref())
                .map(|i| (i.kind, i.plugin.is_some(), i.params.as_slice(), &i.route))
                .ok_or_else(|| format!("The {owner} has no instrument."))?,
        };
        let (kind, plugin, params, route) = instrument;
        if kind != InstrumentKind::Synth2 || plugin {
            return Err(format!(
                "The instrument of the {owner} has no voice route. Synth v2 has one."
            ));
        }
        Ok((params, route))
    }

    /// Give the voice route of the Synth v2 of `owner`.
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument does not exist or is not a Synth v2.
    pub fn route(&self, owner: ModOwner) -> Result<&RoutePatch, String> {
        self.route_place(owner).map(|(_, route)| route)
    }

    /// Give the links of the Synth v2 of `owner` as they play: the links of
    /// the fixed flow when the route has none.
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument is not a Synth v2.
    pub fn route_links(&self, owner: ModOwner) -> Result<Vec<Link>, String> {
        let (params, route) = self.route_place(owner)?;
        Ok(if route.links.is_empty() {
            let parallel = params.get(FILTER_ROUTING).is_some_and(|v| *v >= 0.5);
            RoutePatch::classic_links(parallel)
        } else {
            route.links.clone()
        })
    }

    /// Replace the voice route of the Synth v2 of `owner` in one undo step.
    /// Then set the parameters `changes` and make a new render graph.
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument is not a Synth v2.
    pub fn set_route(
        &mut self,
        owner: ModOwner,
        route: RoutePatch,
        changes: &[(usize, f32)],
    ) -> Result<(), String> {
        let route = route.normalized();
        if *self.route(owner)? == route && changes.is_empty() {
            return Ok(());
        }
        self.checkpoint("Voice route", None);
        match owner {
            ModOwner::Track(track) => {
                if let Some(instrument) = self
                    .project
                    .track_mut(track)
                    .and_then(|t| t.instrument.as_mut())
                {
                    instrument.route = route;
                }
                for &(index, value) in changes {
                    self.apply_instrument_param(track, index, value)?;
                }
            }
            ModOwner::Chain(track, chain) => {
                if let Some(instrument) = self
                    .project
                    .rack_mut(RackOwner::Instrument(track))
                    .and_then(|r| r.chains.get_mut(chain))
                    .and_then(|c| c.instrument.as_mut())
                {
                    instrument.route = route;
                }
                let owner = RackOwner::Instrument(track);
                for &(index, value) in changes {
                    set_chain_param(&mut self.project, owner, chain, index, value);
                }
            }
        }
        self.rebuild_graph();
        Ok(())
    }

    /// Put the preset `preset` on the Synth v2 of `owner` in one undo step.
    /// The drawn responses stay.
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument is not a Synth v2.
    pub fn route_preset(&mut self, owner: ModOwner, preset: RoutePreset) -> Result<(), String> {
        let (params, route) = self.route_place(owner)?;
        let mut route = route.clone();
        let mut changes = Vec::new();
        match preset {
            RoutePreset::Serial | RoutePreset::Parallel => {
                route.links.clear();
                let parallel = f32::from(u8::from(preset == RoutePreset::Parallel));
                changes.push((FILTER_ROUTING, parallel));
            }
            RoutePreset::FilterIntoFx => {
                route.links = RoutePatch::filter_into_fx_links();
                for (n, kind) in FX_PRESET_TYPES.into_iter().enumerate() {
                    let index = insert_param(n, INSERT_TYPE);
                    if params.get(index).is_some_and(|v| *v < 1.0) {
                        changes.push((index, kind));
                    }
                }
            }
        }
        self.set_route(owner, route, &changes)
    }

    /// Remove all links of the Synth v2 of `owner` in one undo step: the
    /// fixed flow plays ("Filter routing"). The drawn responses stay.
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument is not a Synth v2.
    pub fn clear_route_links(&mut self, owner: ModOwner) -> Result<(), String> {
        let mut route = self.route(owner)?.clone();
        route.links.clear();
        self.set_route(owner, route, &[])
    }

    /// Link the output of `from` to the input of `to` with `level` on the
    /// Synth v2 of `owner` in one undo step. A link that exists gets the new
    /// level. A route without links starts from the links of the fixed flow.
    ///
    /// # Errors
    ///
    /// Gives a message if the link cannot exist, the route is full or the
    /// instrument is not a Synth v2.
    pub fn link_nodes(
        &mut self,
        owner: ModOwner,
        from: Node,
        to: Node,
        level: f32,
    ) -> Result<(), String> {
        let link = Link { from, to, level };
        if !link.is_valid() {
            return Err(match (from.gives_output(), to.takes_input()) {
                (false, _) => format!("{from} has no output."),
                (_, false) => format!("{to} has no input."),
                _ => format!("The level {level} is not a number."),
            });
        }
        let mut links = self.route_links(owner)?;
        let full = links.len() >= MAX_LINKS;
        match links.iter_mut().find(|l| l.from == from && l.to == to) {
            Some(existing) => existing.level = level,
            None if full => return Err(format!("A route has at most {MAX_LINKS} links.")),
            None => links.push(link),
        }
        let mut route = self.route(owner)?.clone();
        route.links = links;
        self.set_route(owner, route, &[])
    }

    /// Remove the link from `from` to `to` of the Synth v2 of `owner` in one
    /// undo step. A route without links plays the fixed flow.
    ///
    /// # Errors
    ///
    /// Gives a message if there is no such link or the instrument is not a Synth v2.
    pub fn unlink_nodes(&mut self, owner: ModOwner, from: Node, to: Node) -> Result<(), String> {
        let mut links = self.route_links(owner)?;
        let count = links.len();
        links.retain(|l| l.from != from || l.to != to);
        if links.len() == count {
            return Err(format!("There is no link from {from} to {to}."));
        }
        let mut route = self.route(owner)?.clone();
        route.links = links;
        self.set_route(owner, route, &[])
    }

    /// Set the drawn response of filter `filter` (0 or 1) of the Synth v2
    /// of `owner` in one undo step: points `[x, y]` from 0 to 1. No points:
    /// the default response.
    ///
    /// # Errors
    ///
    /// Gives a message if `filter` is out of range, there are too many
    /// points or the instrument is not a Synth v2.
    pub fn set_filter_response(
        &mut self,
        owner: ModOwner,
        filter: usize,
        points: Vec<[f32; 2]>,
    ) -> Result<(), String> {
        if filter >= FILTERS {
            return Err(format!("Filter {} does not exist. Use 1 or 2.", filter + 1));
        }
        if points.len() > MAX_RESPONSE_POINTS {
            return Err(format!(
                "A response has at most {MAX_RESPONSE_POINTS} points."
            ));
        }
        let mut route = self.route(owner)?.clone();
        route.responses[filter] = points;
        self.set_route(owner, route, &[])
    }
}

#[cfg(test)]
mod tests {
    use sounder_dsp::synth2::FILTER2;

    use super::*;
    use crate::controller::{InstrumentChoice, NewTrack, offline_controller};
    use crate::presets;

    fn synth_track(controller: &mut Controller) -> sounder_engine::TrackId {
        controller
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth2))),
                None,
            )
            .unwrap()
    }

    fn params(c: &Controller, track: sounder_engine::TrackId) -> Vec<f32> {
        c.project
            .track(track)
            .unwrap()
            .instrument
            .as_ref()
            .unwrap()
            .params
            .clone()
    }

    #[test]
    fn links_start_from_the_fixed_flow_and_each_change_is_one_undo_step() {
        let mut c = offline_controller();
        let track = synth_track(&mut c);
        let owner = ModOwner::Track(track);
        assert!(c.route(owner).unwrap().is_empty());
        assert_eq!(
            c.route_links(owner).unwrap(),
            RoutePatch::classic_links(false)
        );
        c.link_nodes(owner, Node::Filter(1), Node::Insert(0), 0.5)
            .unwrap();
        assert_eq!(c.route(owner).unwrap().links.len(), 9);
        assert_eq!(
            c.route(owner)
                .unwrap()
                .level(Node::Filter(1), Node::Insert(0)),
            Some(0.5)
        );
        c.link_nodes(owner, Node::Filter(1), Node::Insert(0), 0.25)
            .unwrap();
        assert_eq!(c.route(owner).unwrap().links.len(), 9);
        c.unlink_nodes(owner, Node::Filter(1), Node::Out).unwrap();
        assert!(c.unlink_nodes(owner, Node::Filter(1), Node::Out).is_err());
        assert!(
            c.link_nodes(owner, Node::Out, Node::Filter(0), 1.0)
                .is_err()
        );
        assert!(c.link_nodes(owner, Node::Osc(0), Node::Noise, 1.0).is_err());
        assert_eq!(c.undo().unwrap(), "Voice route");
        c.undo().unwrap();
        c.undo().unwrap();
        assert!(c.route(owner).unwrap().is_empty());
        assert!(c.route(ModOwner::Chain(track, 0)).is_err());
    }

    #[test]
    fn presets_set_the_routing_parameter_and_the_inserts() {
        let mut c = offline_controller();
        let track = synth_track(&mut c);
        let owner = ModOwner::Track(track);
        c.route_preset(owner, RoutePreset::Parallel).unwrap();
        assert!(c.route(owner).unwrap().links.is_empty());
        assert_eq!(params(&c, track)[FILTER_ROUTING], 1.0);
        assert_eq!(
            c.route_links(owner).unwrap(),
            RoutePatch::classic_links(true)
        );
        c.route_preset(owner, RoutePreset::FilterIntoFx).unwrap();
        assert_eq!(
            c.route(owner).unwrap().links,
            RoutePatch::filter_into_fx_links()
        );
        assert_eq!(params(&c, track)[insert_param(0, INSERT_TYPE)], 1.0);
        assert_eq!(params(&c, track)[insert_param(1, INSERT_TYPE)], 9.0);
        c.route_preset(owner, RoutePreset::Serial).unwrap();
        assert!(c.route(owner).unwrap().is_empty());
        assert_eq!(params(&c, track)[FILTER_ROUTING], 0.0);
        for preset in [
            RoutePreset::Serial,
            RoutePreset::Parallel,
            RoutePreset::FilterIntoFx,
        ] {
            assert_eq!(
                RoutePreset::parse(preset.name().split(' ').next_back().unwrap()),
                Some(preset)
            );
        }
    }

    #[test]
    fn presets_and_project_files_keep_the_route() {
        let mut c = offline_controller();
        let track = synth_track(&mut c);
        let owner = ModOwner::Track(track);
        c.route_preset(owner, RoutePreset::FilterIntoFx).unwrap();
        c.set_filter_response(owner, 1, vec![[1.0, 0.2], [0.0, 0.8]])
            .unwrap();
        assert_eq!(
            c.route(owner).unwrap().responses[1],
            [[0.0, 0.8], [1.0, 0.2]]
        );
        assert!(c.set_filter_response(owner, 2, Vec::new()).is_err());
        let state = c
            .preset_state(sounder_plugin::Owner::Instrument(track))
            .unwrap();
        let text = String::from_utf8(state).unwrap();
        assert!(text.contains("\nroute 1 ("), "{text}");
        assert_eq!(presets::decode_route(&text), *c.route(owner).unwrap());
        let values = presets::decode_values(&sounder_dsp::synth2::PARAMS, text.as_bytes()).unwrap();
        assert_eq!(values[insert_param(1, INSERT_TYPE)], 9.0);
        assert_eq!(values[FILTER2], 0.0);
        let (file, _) = sounder_model::ProjectFile::new(
            c.project(),
            super::super::project::transport_file(&c.settings),
            None,
        );
        let text = file.to_text().unwrap();
        assert!(text.contains("route:"));
        let back = sounder_model::ProjectFile::from_text(&text)
            .unwrap()
            .into_project(None)
            .project;
        let instrument = back.track(track).unwrap().instrument.as_ref().unwrap();
        assert_eq!(instrument.route, *c.route(owner).unwrap());
    }

    #[test]
    fn an_older_synth_keeps_a_new_parameter_and_a_state_swaps_back() {
        use sounder_dsp::synth2::{COMP_ON, PARAM_COUNT};
        use sounder_plugin::Owner;
        let mut c = offline_controller();
        let track = synth_track(&mut c);
        // A synth of an older project has fewer parameters.
        if let Some(instrument) = c
            .project
            .track_mut(track)
            .and_then(|t| t.instrument.as_mut())
        {
            instrument.params.truncate(196);
        }
        c.set_instrument_param(track, COMP_ON, 1.0).unwrap();
        assert_eq!(params(&c, track).len(), PARAM_COUNT);
        assert_eq!(params(&c, track)[COMP_ON], 1.0);
        // A state with the route, the kit and the values goes back in one step.
        let owner = Owner::Instrument(track);
        let before = c.builtin_state(owner).unwrap();
        c.link_nodes(
            ModOwner::Track(track),
            Node::Filter(1),
            Node::Insert(0),
            1.0,
        )
        .unwrap();
        c.set_instrument_param(track, COMP_ON, 0.0).unwrap();
        c.apply_builtin_state(owner, before.clone(), "A/B compare: A")
            .unwrap();
        assert!(c.route(ModOwner::Track(track)).unwrap().is_empty());
        assert_eq!(params(&c, track)[COMP_ON], 1.0);
        assert_eq!(c.builtin_state(owner).unwrap(), before);
        assert_eq!(c.undo().unwrap(), "A/B compare: A");
        assert_eq!(c.route(ModOwner::Track(track)).unwrap().links.len(), 9);
    }
}
