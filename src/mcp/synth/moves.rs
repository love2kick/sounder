//! The values that move a synth nearer to a reference sound, for `timbre_compare`.

use serde_json::{Value, json};
use sounder_dsp::param::ParamInfo;
use sounder_dsp::synth2::Fx;
use sounder_engine::TrackId;
use sounder_modkit::{EnvDef, MAX_ROUTES, ModPatch, Route, Source};

use super::read::{route_value, to_json};
use super::synth_of;
use crate::controller::Controller;
use crate::controller::mods::SynthKit;
use crate::controller::synth_edit::SynthOwner;

/// The state of the synth of a track that the moves of `timbre_compare` change.
pub struct MoveBase {
    /// The track.
    pub track: u32,
    /// The parameters and their values.
    pub infos: &'static [ParamInfo],
    values: Vec<f32>,
    /// Tells if the synth is a Synth v2 (it has the effect chain).
    synth2: bool,
    /// The Mod kit and its patch, or `None`.
    kit: Option<(&'static SynthKit, ModPatch)>,
}

/// Give the base of the moves for the synth of `track`, or `None` if the
/// track has no synth of Sounder.
pub fn move_base(c: &Controller, track: TrackId) -> Option<MoveBase> {
    let synth = synth_of(c, SynthOwner::Track(track)).ok()?;
    Some(MoveBase {
        track: track.0,
        infos: synth.infos,
        synth2: synth.is_synth2(),
        values: synth.values.clone(),
        kit: synth.kit.clone(),
    })
}

impl MoveBase {
    /// Give the value of parameter `index`.
    pub fn value(&self, index: usize) -> f32 {
        self.values.get(index).copied().unwrap_or_default()
    }

    /// Give a move that sets parameter `index` to `value`.
    pub fn param_move(&self, index: usize, value: f32, reason: &str) -> Value {
        let info = &self.infos[index];
        let what = format!(
            "{} {} (now {})",
            info.name,
            info.format(value),
            info.format(self.value(index))
        );
        let patch = json!({ "params": { info.name: value } });
        self.synth_move(&what, reason, patch)
    }

    /// Give a move that turns effect `fx` of the chain of a Synth v2 on or
    /// off, or `None` for another synth or an effect in that state.
    pub fn fx_move(&self, fx: Fx, on: bool, reason: &str) -> Option<Value> {
        let now = self.value(fx.on_param()) > 0.5;
        (self.synth2 && now != on).then(|| {
            let what = format!(
                "{} of the effect chain {}",
                fx.name(),
                if on { "on" } else { "off" }
            );
            let patch = json!({ "fx_chain": [{ "fx": fx.name(), "on": on }] });
            self.synth_move(&what, reason, patch)
        })
    }

    /// Give a move that adds a route from a new kit envelope with the
    /// settings `env` to parameter `index`, or `None` without the kit, a
    /// free envelope or a free route.
    pub fn envelope_move(
        &self,
        index: usize,
        amount: f32,
        env: EnvDef,
        reason: &str,
    ) -> Option<Value> {
        let (kit, mods) = self.kit.as_ref()?;
        let number = kit.first_envelope + mods.envelopes.len();
        if !kit.is_target(index)
            || number >= sounder_modkit::source::MAX_ENVELOPES
            || mods.routes.len() >= MAX_ROUTES
        {
            return None;
        }
        let source = Source::Env(number as u8);
        let route = Route::new(source, index as u16, amount);
        let mut routes: Vec<Value> = mods
            .routes
            .iter()
            .map(|r| route_value(kit, self.infos, r, None))
            .collect();
        routes.push(route_value(kit, self.infos, &route, None));
        let mut envelopes: Vec<Value> = mods.envelopes.iter().map(to_json).collect();
        envelopes.push(to_json(&env));
        let target = self.infos[index].name;
        let source_name = kit.source_name(source);
        let what = format!(
            "{source_name} → {target} {:+.0} % (attack {} s, decay {} s)",
            amount * 100.0,
            env.attack,
            env.decay
        );
        let patch = json!({ "label": what, "mods": { "routes": routes, "envelopes": envelopes } });
        let settings = json!({
            "attack": env.attack, "decay": env.decay, "sustain": env.sustain, "release": env.release,
        });
        Some(json!({
            "what": what,
            "reason": reason,
            "tool": "mod_route",
            "args": {
                "track": self.track, "action": "add", "source": source_name, "target": target,
                "amount": amount, "settings": settings,
            },
            "patch": patch,
        }))
    }

    /// Give a move of `synth_patch_write` with the patch `patch`.
    fn synth_move(&self, what: &str, reason: &str, mut patch: Value) -> Value {
        let args = json!({ "track": self.track, "patch": patch.clone() });
        patch["label"] = json!(what);
        json!({ "what": what, "reason": reason, "tool": "synth_patch_write", "args": args, "patch": patch })
    }
}
