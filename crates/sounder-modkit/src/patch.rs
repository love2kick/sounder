//! The saved form of the modulation of a synth ([`ModPatch`]), the edits
//! that the audio thread applies ([`ModEdit`]) and the fixed-size copy that
//! a synth keeps in the audio thread ([`Kit`]).
//!
//! A change in the user interface makes a new [`ModPatch`].
//! [`ModPatch::diff`] gives the edits from the old patch to the new one. The
//! engine gives them to the synth one by one: an edit is small and has no
//! heap memory, so the audio thread applies it without an allocation.

use serde::{Deserialize, Serialize};

use crate::envelope::EnvDef;
use crate::follower::FollowerSettings;
use crate::lfo::{LfoDef, LfoSettings, MAX_POINTS, Point, Shape};
use crate::matrix::MAX_ROUTES;
use crate::performer::{Lane, LaneDef, LaneSettings, MAX_STEPS, Step};
use crate::route::{Route, Target};
use crate::source::{MAX_ENVELOPES, MAX_LANES, MAX_LFOS};

/// The modulation of a synth as the project and the presets keep it.
///
/// The LFOs and the envelopes of the patch come after the ones that the
/// synth has without the kit: the synth tells the number of its first kit
/// LFO and envelope (for Synth v2, `lfos[0]` is LFO 3 and `envelopes[0]` is
/// Env 4).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModPatch {
    /// The routes, in the order in which they add up.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub routes: Vec<Route>,
    /// The LFOs of the kit.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lfos: Vec<LfoDef>,
    /// The DAHDSR envelopes of the kit.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub envelopes: Vec<EnvDef>,
    /// The performer lanes.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lanes: Vec<LaneDef>,
    /// The settings of the audio follower.
    pub follower: FollowerSettings,
}

impl ModPatch {
    /// Tell if the patch has no routes and no modulators: the synth sounds
    /// as without the kit.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Give the patch with all values in their ranges and in the limits of
    /// the kit: [`MAX_ROUTES`] routes, [`MAX_LFOS`] LFOs, [`MAX_ENVELOPES`]
    /// envelopes and [`MAX_LANES`] lanes.
    pub fn normalized(mut self) -> Self {
        self.routes.truncate(MAX_ROUTES);
        for route in &mut self.routes {
            *route = route.clamped();
        }
        self.lfos.truncate(MAX_LFOS);
        self.lfos = self.lfos.into_iter().map(LfoDef::normalized).collect();
        self.envelopes.truncate(MAX_ENVELOPES);
        for envelope in &mut self.envelopes {
            *envelope = envelope.clamped();
        }
        self.lanes.truncate(MAX_LANES);
        self.lanes = self.lanes.into_iter().map(LaneDef::normalized).collect();
        self.follower = self.follower.clamped();
        self
    }

    /// Add a route at the end. Give its index, or `None` if the list has
    /// [`MAX_ROUTES`] routes.
    pub fn add_route(&mut self, route: Route) -> Option<usize> {
        if self.routes.len() >= MAX_ROUTES {
            return None;
        }
        self.routes.push(route.clamped());
        Some(self.routes.len() - 1)
    }

    /// Remove route `index` and the routes that modulate it. The targets of
    /// the other routes follow the new indices. An index out of range does nothing.
    pub fn remove_route(&mut self, index: usize) {
        if index >= self.routes.len() {
            return;
        }
        // The removed routes: `index` and all routes that end in it.
        let mut gone = vec![false; self.routes.len()];
        gone[index] = true;
        loop {
            let mut more = false;
            for (i, route) in self.routes.iter().enumerate() {
                if let Target::Route(target) = route.target
                    && !gone[i]
                    && gone.get(usize::from(target)) == Some(&true)
                {
                    gone[i] = true;
                    more = true;
                }
            }
            if !more {
                break;
            }
        }
        // The new index of each kept route.
        let mut new_index = Vec::with_capacity(gone.len());
        let mut next = 0_u16;
        for removed in &gone {
            new_index.push(next);
            if !removed {
                next += 1;
            }
        }
        let mut kept = Vec::with_capacity(self.routes.len());
        for (i, route) in self.routes.iter().enumerate() {
            if gone[i] {
                continue;
            }
            let mut route = *route;
            if let Target::Route(target) = route.target {
                route.target = Target::Route(new_index[usize::from(target)]);
            }
            kept.push(route);
        }
        self.routes = kept;
    }

    /// Give the edits that change `old` into this patch.
    pub fn diff(&self, old: &Self) -> Vec<ModEdit> {
        let mut edits = Vec::new();
        let new = self;
        for (index, route) in new.routes.iter().take(MAX_ROUTES).enumerate() {
            if old.routes.get(index) != Some(route) {
                edits.push(ModEdit::Route(index as u16, *route));
            }
        }
        if new.routes.len() != old.routes.len() {
            edits.push(ModEdit::RouteCount(new.routes.len().min(MAX_ROUTES) as u16));
        }
        for (index, lfo) in new.lfos.iter().take(MAX_LFOS).enumerate() {
            let before = old.lfos.get(index);
            let i = index as u8;
            if before.map(|b| &b.settings) != Some(&lfo.settings) {
                edits.push(ModEdit::Lfo(i, lfo.settings));
            }
            for (n, point) in lfo.points.iter().take(MAX_POINTS).enumerate() {
                if before.and_then(|b| b.points.get(n)) != Some(point) {
                    edits.push(ModEdit::LfoPoint(i, n as u8, *point));
                }
            }
            if before.map(|b| b.points.len()) != Some(lfo.points.len()) {
                edits.push(ModEdit::LfoPointCount(
                    i,
                    lfo.points.len().min(MAX_POINTS) as u8,
                ));
            }
        }
        if new.lfos.len() != old.lfos.len() {
            edits.push(ModEdit::LfoCount(new.lfos.len().min(MAX_LFOS) as u8));
        }
        for (index, envelope) in new.envelopes.iter().take(MAX_ENVELOPES).enumerate() {
            if old.envelopes.get(index) != Some(envelope) {
                edits.push(ModEdit::Envelope(index as u8, *envelope));
            }
        }
        if new.envelopes.len() != old.envelopes.len() {
            edits.push(ModEdit::EnvelopeCount(
                new.envelopes.len().min(MAX_ENVELOPES) as u8,
            ));
        }
        for (index, lane) in new.lanes.iter().take(MAX_LANES).enumerate() {
            let before = old.lanes.get(index);
            let i = index as u8;
            if before.map(|b| &b.settings) != Some(&lane.settings) {
                edits.push(ModEdit::Lane(i, lane.settings));
            }
            // A new lane sends all steps: the audio thread can keep old steps in the slot.
            let step = |def: Option<&LaneDef>, n: usize| {
                def.map(|d| d.steps.get(n).copied().unwrap_or_default())
            };
            for n in 0..MAX_STEPS {
                let now = step(Some(lane), n);
                if step(before, n) != now {
                    edits.push(ModEdit::LaneStep(i, n as u8, now.unwrap_or_default()));
                }
            }
        }
        if new.lanes.len() != old.lanes.len() {
            edits.push(ModEdit::LaneCount(new.lanes.len().min(MAX_LANES) as u8));
        }
        if new.follower != old.follower {
            edits.push(ModEdit::Follower(new.follower));
        }
        edits
    }
}

/// One change of a [`Kit`]. It has no heap memory: the engine sends it to the audio thread.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ModEdit {
    /// Set route `index`. The route count grows to include it.
    Route(u16, Route),
    /// Set the number of routes.
    RouteCount(u16),
    /// Set the settings of LFO `index` of the kit.
    Lfo(u8, LfoSettings),
    /// Set point `point` of LFO `lfo` of the kit.
    LfoPoint(u8, u8, Point),
    /// Set the number of points of an LFO of the kit.
    LfoPointCount(u8, u8),
    /// Set the number of LFOs of the kit.
    LfoCount(u8),
    /// Set envelope `index` of the kit.
    Envelope(u8, EnvDef),
    /// Set the number of envelopes of the kit.
    EnvelopeCount(u8),
    /// Set the settings of performer lane `index`.
    Lane(u8, LaneSettings),
    /// Set step `step` of lane `lane`.
    LaneStep(u8, u8, Step),
    /// Set the number of lanes.
    LaneCount(u8),
    /// Set the settings of the audio follower.
    Follower(FollowerSettings),
}

/// An LFO of the kit for the audio thread.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct KitLfo {
    /// The settings.
    pub settings: LfoSettings,
    /// The shape.
    pub shape: Shape,
}

/// The modulation of a synth with a fixed size, for the audio thread.
///
/// Make it with [`Kit::new`] outside the audio thread. [`Kit::apply`] runs
/// in the audio thread.
#[derive(Debug, Clone)]
pub struct Kit {
    routes: [Route; MAX_ROUTES],
    route_count: usize,
    lfos: [KitLfo; MAX_LFOS],
    lfo_count: usize,
    envelopes: [EnvDef; MAX_ENVELOPES],
    envelope_count: usize,
    lanes: [Lane; MAX_LANES],
    lane_count: usize,
    follower: FollowerSettings,
}

impl PartialEq for Kit {
    fn eq(&self, other: &Self) -> bool {
        self.routes() == other.routes()
            && self.lfos() == other.lfos()
            && self.envelopes() == other.envelopes()
            && self.lanes() == other.lanes()
            && self.follower == other.follower
    }
}

impl Default for Kit {
    fn default() -> Self {
        Self {
            routes: [Route::default(); MAX_ROUTES],
            route_count: 0,
            lfos: [KitLfo::default(); MAX_LFOS],
            lfo_count: 0,
            envelopes: [EnvDef::default(); MAX_ENVELOPES],
            envelope_count: 0,
            lanes: [Lane::default(); MAX_LANES],
            lane_count: 0,
            follower: FollowerSettings::default(),
        }
    }
}

impl Kit {
    /// Make the kit of a patch.
    pub fn new(patch: &ModPatch) -> Self {
        let mut kit = Self::default();
        for edit in patch.diff(&ModPatch::default()) {
            kit.apply(&edit);
        }
        kit
    }

    /// Apply one edit. Give `true` if the routes changed: then the synth
    /// compiles its [`crate::Matrix`] again.
    pub fn apply(&mut self, edit: &ModEdit) -> bool {
        match *edit {
            ModEdit::Route(index, route) => {
                let index = usize::from(index);
                if index < MAX_ROUTES {
                    self.routes[index] = route.clamped();
                    self.route_count = self.route_count.max(index + 1);
                }
                return true;
            }
            ModEdit::RouteCount(count) => {
                self.route_count = usize::from(count).min(MAX_ROUTES);
                return true;
            }
            ModEdit::Lfo(index, settings) => {
                if let Some(lfo) = self.lfos.get_mut(usize::from(index)) {
                    lfo.settings = settings.clamped();
                }
            }
            ModEdit::LfoPoint(index, point, value) => {
                if let Some(lfo) = self.lfos.get_mut(usize::from(index)) {
                    lfo.shape.set_point(usize::from(point), value);
                }
            }
            ModEdit::LfoPointCount(index, count) => {
                if let Some(lfo) = self.lfos.get_mut(usize::from(index)) {
                    lfo.shape.set_count(usize::from(count));
                }
            }
            ModEdit::LfoCount(count) => self.lfo_count = usize::from(count).min(MAX_LFOS),
            ModEdit::Envelope(index, def) => {
                if let Some(envelope) = self.envelopes.get_mut(usize::from(index)) {
                    *envelope = def.clamped();
                }
            }
            ModEdit::EnvelopeCount(count) => {
                self.envelope_count = usize::from(count).min(MAX_ENVELOPES);
            }
            ModEdit::Lane(index, settings) => {
                if let Some(lane) = self.lanes.get_mut(usize::from(index)) {
                    lane.settings = settings.clamped();
                }
            }
            ModEdit::LaneStep(index, step, value) => {
                if let Some(lane) = self.lanes.get_mut(usize::from(index)) {
                    lane.set_step(usize::from(step), value);
                }
            }
            ModEdit::LaneCount(count) => self.lane_count = usize::from(count).min(MAX_LANES),
            ModEdit::Follower(settings) => self.follower = settings.clamped(),
        }
        false
    }

    /// The routes.
    pub fn routes(&self) -> &[Route] {
        &self.routes[..self.route_count]
    }

    /// The LFOs.
    pub fn lfos(&self) -> &[KitLfo] {
        &self.lfos[..self.lfo_count]
    }

    /// The envelopes.
    pub fn envelopes(&self) -> &[EnvDef] {
        &self.envelopes[..self.envelope_count]
    }

    /// The performer lanes.
    pub fn lanes(&self) -> &[Lane] {
        &self.lanes[..self.lane_count]
    }

    /// The settings of the audio follower.
    pub fn follower(&self) -> &FollowerSettings {
        &self.follower
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lfo::LfoMode;
    use crate::source::Source;

    fn patch() -> ModPatch {
        ModPatch {
            routes: vec![
                Route::new(Source::Lfo(2), 36, 0.5),
                Route {
                    target: Target::Route(0),
                    ..Route::new(Source::ModWheel, 0, 0.3)
                },
                Route::new(Source::Env(3), 40, -0.2),
            ],
            lfos: vec![LfoDef::default()],
            envelopes: vec![EnvDef::default()],
            lanes: vec![LaneDef {
                steps: vec![Step::new(0.5), Step::new(-0.5)],
                ..LaneDef::default()
            }],
            follower: FollowerSettings::default(),
        }
    }

    #[test]
    fn a_kit_from_edits_has_the_patch() {
        let patch = patch();
        let kit = Kit::new(&patch);
        assert_eq!(kit.routes(), patch.routes.as_slice());
        assert_eq!(
            kit.lfos()[0].shape.points(),
            patch.lfos[0].points.as_slice()
        );
        assert_eq!(kit.envelopes(), patch.envelopes.as_slice());
        assert_eq!(kit.lanes()[0].value_at(1.0), -0.5);
    }

    #[test]
    fn diff_gives_the_changes_only() {
        let old = patch();
        let mut new = old.clone();
        assert!(new.diff(&old).is_empty());
        new.routes[2].amount = 0.7;
        new.lfos[0].settings.mode = LfoMode::OneShot;
        new.lfos[0].points.pop();
        let edits = new.diff(&old);
        assert_eq!(
            edits,
            [
                ModEdit::Route(2, new.routes[2]),
                ModEdit::Lfo(0, new.lfos[0].settings),
                ModEdit::LfoPointCount(0, 2),
            ]
        );
        // The edits on a kit of the old patch give the kit of the new patch.
        let mut kit = Kit::new(&old);
        for edit in &edits {
            kit.apply(edit);
        }
        assert_eq!(kit, Kit::new(&new));
    }

    #[test]
    fn a_shorter_patch_and_a_new_lane_give_the_same_kit() {
        let full = patch();
        let empty = ModPatch::default();
        let mut kit = Kit::new(&full);
        for edit in empty.diff(&full) {
            kit.apply(&edit);
        }
        assert!(kit.routes().is_empty());
        assert!(kit.lanes().is_empty());
        // A new lane in the old slot must not keep the old steps.
        let mut again = empty.clone();
        again.lanes.push(LaneDef::default());
        for edit in again.diff(&empty) {
            kit.apply(&edit);
        }
        assert_eq!(kit.lanes()[0].value_at(0.0), 0.0);
    }

    #[test]
    fn remove_route_fixes_the_route_targets() {
        let mut patch = patch();
        patch.routes.push(Route {
            target: Target::Route(2),
            ..Route::new(Source::Velocity, 0, 0.1)
        });
        // Route 0 goes, and route 1 (on the amount of route 0) with it.
        patch.remove_route(0);
        assert_eq!(patch.routes.len(), 2);
        assert_eq!(patch.routes[0].source, Source::Env(3));
        assert_eq!(patch.routes[1].target, Target::Route(0));
    }

    #[test]
    fn the_patch_text_reads_back() {
        let patch = patch();
        let text = ron::to_string(&patch).expect("patch text");
        let back: ModPatch = ron::from_str(&text).expect("patch from text");
        assert_eq!(back, patch);
        let empty: ModPatch = ron::from_str("()").expect("empty patch");
        assert!(empty.is_empty());
    }

    #[test]
    fn normalized_keeps_the_limits() {
        let mut patch = ModPatch {
            routes: vec![Route::new(Source::Key, 1, 3.0); MAX_ROUTES + 1],
            ..ModPatch::default()
        };
        assert_eq!(patch.add_route(Route::default()), None);
        patch = patch.normalized();
        assert_eq!(patch.routes.len(), MAX_ROUTES);
        assert_eq!(patch.routes[0].amount, 1.0);
    }
}
