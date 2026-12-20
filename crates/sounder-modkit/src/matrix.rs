//! The compiled routes of a synth, for the audio thread.
//!
//! [`Matrix::build`] compiles the routes once after each change (no
//! allocation). [`Matrix::run`] then runs for each voice and control block:
//! it adds the value of each route to the modulation of its target.
//!
//! Order: the routes that modulate the amount of another route run first,
//! the longest chains first. Then the routes to parameters run in list order,
//! so the sums keep the order of the list.
//!
//! The host tells which targets are audio-rate targets. The routes to them
//! write into a second array: the host moves these values to the target
//! sample by sample with a [`Ramp`] over the control block.

use crate::route::{Route, Target, finite_or_zero};
use crate::source::{Source, SourceValues};

/// The highest number of routes that a synth runs.
pub const MAX_ROUTES: usize = 256;

/// The highest parameter index + 1 that a route can modulate.
pub const MAX_TARGETS: usize = 512;

/// The highest number of routes whose amount other routes modulate.
const MAX_META: usize = 32;

/// The longest chain of routes that modulate routes. A longer chain (or a loop) does not play.
const MAX_DEPTH: u8 = 4;

/// The `amount_param` of a route with its own amount.
const NO_PARAM: u16 = u16::MAX;

/// The `meta` slot of a route whose amount no route modulates.
const NO_META: u8 = u8::MAX;

/// What a compiled route writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// The modulation of a parameter, once for each control block.
    Control,
    /// The modulation of an audio-rate parameter.
    Audio,
    /// The amount of another route (its meta slot).
    Meta,
}

/// A route ready to run.
#[derive(Debug, Clone, Copy)]
struct Compiled {
    source: u8,
    /// The index of the aux source, 0 for none.
    aux: u8,
    /// Tells if the source moves from 0..1 to -1..1.
    shift: bool,
    curve: f32,
    amount: f32,
    /// The parameter that gives the amount, or [`NO_PARAM`].
    amount_param: u16,
    /// The meta slot that adds to the amount, or [`NO_META`].
    meta: u8,
    kind: Kind,
    /// The parameter index, or the meta slot of a [`Kind::Meta`] route.
    target: u16,
}

const EMPTY: Compiled = Compiled {
    source: 0,
    aux: 0,
    shift: false,
    curve: 0.0,
    amount: 0.0,
    amount_param: NO_PARAM,
    meta: NO_META,
    kind: Kind::Control,
    target: 0,
};

impl Compiled {
    /// Give the amount without the modulation of other routes.
    #[inline]
    fn amount_of(&self, params: &[f32]) -> f32 {
        if self.amount_param == NO_PARAM {
            self.amount
        } else {
            params[usize::from(self.amount_param)]
        }
    }

    /// Add `value` to the target of a parameter route. Set `moved` for a
    /// control-rate value that is not 0.
    #[inline]
    fn add(&self, value: f32, mods: &mut [f32], audio: &mut [f32], moved: &mut bool) {
        let target = usize::from(self.target);
        if self.kind == Kind::Audio {
            audio[target] += value;
        } else {
            mods[target] += value;
            *moved |= value != 0.0;
        }
    }

    /// Give the value of the route before the amount.
    #[inline]
    fn value(&self, sources: &SourceValues) -> f32 {
        let mut value = sources[usize::from(self.source)];
        if self.shift {
            value = 2.0 * value - 1.0;
        }
        if self.curve != 0.0 {
            value = crate::curve::shape(value, self.curve);
        }
        if self.aux != 0 {
            value *= sources[usize::from(self.aux)];
        }
        value
    }
}

/// A set of parameter indices below [`MAX_TARGETS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ParamSet([u64; MAX_TARGETS / 64]);

impl ParamSet {
    const EMPTY: Self = Self([0; MAX_TARGETS / 64]);

    fn insert(&mut self, index: usize) {
        self.0[index / 64] |= 1 << (index % 64);
    }

    fn contains(&self, index: usize) -> bool {
        index < MAX_TARGETS && self.0[index / 64] & (1 << (index % 64)) != 0
    }
}

/// The compiled routes. See the module documentation.
#[derive(Debug, Clone)]
pub struct Matrix {
    routes: [Compiled; MAX_ROUTES],
    count: usize,
    /// The sources that a route reads (also as an aux source), one bit each.
    used: u64,
    /// The parameters with a route.
    modulated: ParamSet,
    /// The parameters with a route of [`Kind::Audio`].
    audio: ParamSet,
    /// Tells if a route modulates the amount of a route.
    meta: bool,
}

impl Default for Matrix {
    fn default() -> Self {
        Self::new()
    }
}

impl Matrix {
    /// Make a matrix without routes.
    pub const fn new() -> Self {
        Self {
            routes: [EMPTY; MAX_ROUTES],
            count: 0,
            used: 0,
            modulated: ParamSet::EMPTY,
            audio: ParamSet::EMPTY,
            meta: false,
        }
    }

    /// Compile the routes. It runs in the audio thread: it does not allocate.
    ///
    /// - `fixed` are routes whose amount is the value of a parameter (the
    ///   index after each route), for example the slots of an older matrix.
    ///   They run first of the parameter routes, at the control rate, and no
    ///   route can modulate them.
    /// - `routes` is the route list of the [`crate::ModPatch`]. A route can
    ///   modulate the amount of another route of this list.
    /// - `param_count` is the number of parameters of the synth: a target
    ///   at this index or above does not play.
    /// - `audio_target` tells if a parameter is an audio-rate target.
    pub fn build(
        &mut self,
        fixed: impl IntoIterator<Item = (Route, u16)>,
        routes: &[Route],
        param_count: usize,
        audio_target: impl Fn(u16) -> bool,
    ) {
        let param_count = param_count.min(MAX_TARGETS);
        let routes = &routes[..routes.len().min(MAX_ROUTES)];
        self.count = 0;
        self.used = 0;
        self.modulated = ParamSet::EMPTY;
        self.audio = ParamSet::EMPTY;
        self.meta = false;
        let plays = |route: &Route| {
            route.on
                && route.source != Source::Off
                && match route.target {
                    Target::Param(param) => usize::from(param) < param_count,
                    Target::Route(index) => usize::from(index) < routes.len(),
                }
        };

        // The depth of each route: 0 for a parameter target, 1 + the depth of its target route.
        let mut depth = [0_u8; MAX_ROUTES];
        let mut meta = [NO_META; MAX_ROUTES];
        let mut slots = 0;
        for (index, route) in routes.iter().enumerate() {
            depth[index] = if plays(route) {
                chain_depth(routes, index, &plays)
            } else {
                u8::MAX
            };
            if let (Target::Route(target), 1..=MAX_DEPTH) = (route.target, depth[index]) {
                let target = usize::from(target);
                if meta[target] == NO_META && slots < MAX_META {
                    meta[target] = slots as u8;
                    slots += 1;
                }
            }
        }

        // The routes to routes, the longest chains first.
        for level in (1..=MAX_DEPTH).rev() {
            for (index, route) in routes.iter().enumerate() {
                if depth[index] != level {
                    continue;
                }
                let Target::Route(target) = route.target else {
                    continue;
                };
                let slot = meta[usize::from(target)];
                if slot != NO_META {
                    self.push(route, NO_PARAM, meta[index], Kind::Meta, u16::from(slot));
                }
            }
        }
        // The routes to parameters: the fixed routes, then the list.
        for (route, amount_param) in fixed {
            if let Target::Param(param) = route.target
                && plays(&route)
            {
                self.push(&route, amount_param, NO_META, Kind::Control, param);
            }
        }
        for (index, route) in routes.iter().enumerate() {
            if let (Target::Param(param), 0) = (route.target, depth[index]) {
                let kind = if audio_target(param) {
                    Kind::Audio
                } else {
                    Kind::Control
                };
                self.push(route, NO_PARAM, meta[index], kind, param);
            }
        }
    }

    /// Add one compiled route, if there is space.
    fn push(&mut self, route: &Route, amount_param: u16, meta: u8, kind: Kind, target: u16) {
        if self.count == MAX_ROUTES {
            return;
        }
        let route = route.clamped();
        self.routes[self.count] = Compiled {
            source: route.source.index() as u8,
            aux: route.aux.index() as u8,
            shift: route.bipolar && !route.source.is_bipolar(),
            curve: route.curve,
            amount: route.amount,
            amount_param,
            meta,
            kind,
            target,
        };
        self.count += 1;
        self.used |= route.source.bit();
        if route.aux != Source::Off {
            self.used |= route.aux.bit();
        }
        if kind == Kind::Meta {
            self.meta = true;
        } else {
            self.modulated.insert(usize::from(target));
        }
        if kind == Kind::Audio {
            self.audio.insert(usize::from(target));
        }
    }

    /// Tell if no route plays.
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Tell if a route reads `source`.
    pub fn uses(&self, source: Source) -> bool {
        self.used & source.bit() != 0
    }

    /// Tell if a route modulates parameter `index`.
    pub fn modulates(&self, index: usize) -> bool {
        self.modulated.contains(index)
    }

    /// Tell if an audio-rate route modulates parameter `index`.
    pub fn modulates_audio(&self, index: usize) -> bool {
        self.audio.contains(index)
    }

    /// Tell if a route modulates a parameter in `range`.
    pub fn modulates_any(&self, range: std::ops::Range<usize>) -> bool {
        range.into_iter().any(|index| self.modulates(index))
    }

    /// Set the modulation of each target to 0: in `mods` for the control-rate
    /// targets, in `audio` for the audio-rate targets.
    pub fn clear(&self, mods: &mut [f32], audio: &mut [f32]) {
        for route in &self.routes[..self.count] {
            let target = usize::from(route.target);
            match route.kind {
                Kind::Control => mods[target] = 0.0,
                Kind::Audio => audio[target] = 0.0,
                Kind::Meta => {}
            }
        }
    }

    /// Run the routes for one voice: add the value of each route to its target.
    ///
    /// `params` are the parameter values (for the routes with a parameter as
    /// the amount). [`Matrix::clear`] must run first. Give `true` if a
    /// control-rate route gives a value that is not 0.
    #[inline]
    pub fn run(
        &self,
        sources: &SourceValues,
        params: &[f32],
        mods: &mut [f32],
        audio: &mut [f32],
    ) -> bool {
        let routes = &self.routes[..self.count];
        let mut moved = false;
        if !self.meta {
            for route in routes {
                let value = route.value(sources) * route.amount_of(params);
                route.add(value, mods, audio, &mut moved);
            }
            return moved;
        }
        let mut extra = [0.0_f32; MAX_META];
        for route in routes {
            let mut amount = route.amount_of(params);
            if route.meta != NO_META {
                amount += extra[usize::from(route.meta)];
            }
            let value = route.value(sources) * amount;
            if route.kind == Kind::Meta {
                extra[usize::from(route.target)] += value;
            } else {
                route.add(value, mods, audio, &mut moved);
            }
        }
        moved
    }
}

/// Give the depth of route `index`: the number of route targets before a
/// parameter target, or `u8::MAX` for a chain that is too long, a loop or a
/// route that does not play.
fn chain_depth(routes: &[Route], index: usize, plays: &impl Fn(&Route) -> bool) -> u8 {
    let mut depth = 0;
    let mut at = index;
    loop {
        let route = &routes[at];
        if !plays(route) {
            return u8::MAX;
        }
        match route.target {
            Target::Param(_) => return depth,
            Target::Route(next) => {
                depth += 1;
                if depth > MAX_DEPTH {
                    return u8::MAX;
                }
                at = usize::from(next);
            }
        }
    }
}

/// A value that moves to a new target in a line over a number of frames:
/// the per-sample form of an audio-rate modulation.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Ramp {
    value: f32,
    target: f32,
    step: f32,
    left: u32,
}

impl Ramp {
    /// Move to `target` in `frames` frames (at once for 0 frames).
    pub fn set(&mut self, target: f32, frames: u32) {
        let target = finite_or_zero(target);
        self.target = target;
        if frames == 0 {
            self.value = target;
            self.left = 0;
        } else {
            self.step = (target - self.value) / frames as f32;
            self.left = frames;
        }
    }

    /// Jump to `value` at once.
    pub fn jump(&mut self, value: f32) {
        self.set(value, 0);
    }

    /// Give the next value.
    #[inline]
    pub fn next_value(&mut self) -> f32 {
        if self.left > 0 {
            self.left -= 1;
            self.value = if self.left == 0 {
                self.target
            } else {
                self.value + self.step
            };
        }
        self.value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::SOURCE_COUNT;

    fn sources(values: &[(Source, f32)]) -> SourceValues {
        let mut all = [0.0; SOURCE_COUNT];
        for (source, value) in values {
            all[source.index()] = *value;
        }
        all
    }

    fn run(matrix: &Matrix, sources: &SourceValues, params: &[f32]) -> ([f32; 8], [f32; 8]) {
        let (mut mods, mut audio) = ([9.0; 8], [9.0; 8]);
        matrix.clear(&mut mods, &mut audio);
        matrix.run(sources, params, &mut mods, &mut audio);
        (mods, audio)
    }

    #[test]
    fn fixed_routes_take_the_amount_from_a_parameter() {
        let mut matrix = Matrix::new();
        let fixed = [(Route::new(Source::Velocity, 2, 0.0), 5)];
        matrix.build(fixed, &[], 8, |_| false);
        let mut params = [0.0; 8];
        params[5] = 0.5;
        let (mods, _) = run(&matrix, &sources(&[(Source::Velocity, 0.8)]), &params);
        assert_eq!(mods[2], 0.8 * 0.5);
        assert!(matrix.uses(Source::Velocity));
        assert!(matrix.modulates(2));
        assert!(!matrix.modulates(3));
    }

    #[test]
    fn routes_add_in_order_and_skip_bad_targets() {
        let mut matrix = Matrix::new();
        let routes = [
            Route::new(Source::Lfo(0), 1, 0.5),
            Route::new(Source::Lfo(1), 1, -0.25),
            Route::new(Source::Lfo(1), 99, 1.0),
            Route {
                on: false,
                ..Route::new(Source::Key, 1, 1.0)
            },
        ];
        matrix.build([], &routes, 8, |_| false);
        let (mods, _) = run(
            &matrix,
            &sources(&[
                (Source::Lfo(0), 1.0),
                (Source::Lfo(1), 1.0),
                (Source::Key, 1.0),
            ]),
            &[0.0; 8],
        );
        assert_eq!(mods[1], 0.25);
        assert!(!matrix.uses(Source::Key));
    }

    #[test]
    fn polarity_curve_and_aux() {
        let mut matrix = Matrix::new();
        let route = Route {
            bipolar: true,
            curve: 0.5,
            aux: Source::ModWheel,
            ..Route::new(Source::Velocity, 0, 1.0)
        };
        matrix.build([], &[route], 8, |_| false);
        let values = sources(&[(Source::Velocity, 0.25), (Source::ModWheel, 0.5)]);
        let (mods, _) = run(&matrix, &values, &[0.0; 8]);
        let expected = crate::curve::shape(-0.5, 0.5) * 0.5;
        assert!((mods[0] - expected).abs() < 1e-6);
        assert!(matrix.uses(Source::ModWheel));
    }

    #[test]
    fn a_route_can_modulate_the_amount_of_a_route() {
        let mut matrix = Matrix::new();
        // Route 1 (the mod wheel) adds 0.5 to the amount of route 0, route 2
        // (macro 1) adds to the amount of route 1.
        let routes = [
            Route::new(Source::Lfo(0), 3, 0.0),
            Route {
                target: Target::Route(0),
                ..Route::new(Source::ModWheel, 0, 0.5)
            },
            Route {
                target: Target::Route(1),
                ..Route::new(Source::Macro(0), 0, 0.5)
            },
        ];
        matrix.build([], &routes, 8, |_| false);
        let values = sources(&[
            (Source::Lfo(0), 1.0),
            (Source::ModWheel, 1.0),
            (Source::Macro(0), 1.0),
        ]);
        let (mods, _) = run(&matrix, &values, &[0.0; 8]);
        // Route 1 has the amount 0.5 + 0.5 = 1, so route 0 gets 1.
        assert!((mods[3] - 1.0).abs() < 1e-6);
        assert!(!matrix.modulates(0));
    }

    #[test]
    fn a_loop_of_routes_does_not_play() {
        let mut matrix = Matrix::new();
        let routes = [
            Route {
                target: Target::Route(1),
                ..Route::new(Source::ModWheel, 0, 0.5)
            },
            Route {
                target: Target::Route(0),
                ..Route::new(Source::ModWheel, 0, 0.5)
            },
            Route::new(Source::Key, 2, 1.0),
        ];
        matrix.build([], &routes, 8, |_| false);
        let (mods, _) = run(
            &matrix,
            &sources(&[(Source::ModWheel, 1.0), (Source::Key, 0.5)]),
            &[0.0; 8],
        );
        assert_eq!(mods[2], 0.5);
        assert!(!matrix.uses(Source::ModWheel));
    }

    #[test]
    fn audio_targets_write_the_second_array() {
        let mut matrix = Matrix::new();
        matrix.build([], &[Route::new(Source::Lfo(0), 4, 0.5)], 8, |param| {
            param == 4
        });
        let (mods, audio) = run(&matrix, &sources(&[(Source::Lfo(0), 1.0)]), &[0.0; 8]);
        assert_eq!(mods[4], 9.0);
        assert_eq!(audio[4], 0.5);
        assert!(matrix.modulates_audio(4));
        assert!(matrix.modulates(4));
    }

    #[test]
    fn the_matrix_holds_at_most_max_routes() {
        let mut matrix = Matrix::new();
        let routes = vec![Route::new(Source::Velocity, 0, 0.001); MAX_ROUTES + 10];
        matrix.build([], &routes, 8, |_| false);
        let (mods, _) = run(&matrix, &sources(&[(Source::Velocity, 1.0)]), &[0.0; 8]);
        assert!((mods[0] - 0.001 * MAX_ROUTES as f32).abs() < 1e-4);
    }

    #[test]
    fn a_ramp_reaches_its_target() {
        let mut ramp = Ramp::default();
        ramp.set(1.0, 4);
        let values: Vec<f32> = (0..5).map(|_| ramp.next_value()).collect();
        assert_eq!(values, [0.25, 0.5, 0.75, 1.0, 1.0]);
        ramp.jump(-1.0);
        assert_eq!(ramp.next_value(), -1.0);
    }
}
