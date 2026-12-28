//! The next frame of a voice.

use sounder_core::route::Node;

use super::filters::fixed_filters;
use super::frame::Frame;
use super::noise::noise_loop;
use super::osc_run::{
    CopyMod, FM_DEPTH, NOISE_INCREMENT, WarpFrame, next_sub, run_plain, run_warped,
};
use super::params::{AMP_ENV, CURVE, MAX_UNISON, NOISE_TYPE, OSCILLATORS};
use super::route::VoiceState;
use super::voice::{Scratch, SynthVoice, VoiceMore};
use super::voice_control::curve;
use super::warp::TableRef;
use super::warp_over::OverInput;
use super::{noise, warp};

impl SynthVoice {
    /// Give the next stereo frame of the voice. `lines` has the comb lines of
    /// the filters of this voice, `more` its phase 106 filter and insert
    /// state, `route` its route state (`None` for the fixed flow).
    #[inline]
    pub(super) fn render(
        &mut self,
        frame: &Frame<'_>,
        scratch: &mut Scratch,
        lines: &mut [f32],
        more: &mut VoiceMore,
        route: Option<VoiceState<'_>>,
    ) -> (f32, f32) {
        match route {
            Some(state) => self.render_with::<true>(frame, scratch, lines, more, Some(state)),
            None => self.render_with::<false>(frame, scratch, lines, more, None),
        }
    }

    /// Give the next stereo frame like [`SynthVoice::render`]. `ROUTE` tells
    /// if `route` is a drawn route: the fixed flow keeps a loop without its steps.
    ///
    /// The function stays in one piece: with parts of it as functions of their own,
    /// some sounds were more than 20 % slower.
    #[inline(always)]
    fn render_with<const ROUTE: bool>(
        &mut self,
        frame: &Frame<'_>,
        scratch: &mut Scratch,
        lines: &mut [f32],
        more: &mut VoiceMore,
        mut route: Option<VoiceState<'_>>,
    ) -> (f32, f32) {
        let reset = self.fresh_route;
        if reset {
            self.fresh_route = false;
            more.filters = Default::default();
            if frame.plans.comb_filters {
                lines.fill(0.0);
            }
            if let Some(route) = &mut route {
                route.clear();
            }
        }
        // The phase modulation of the links into the oscillators: the outputs of the frame before.
        let phase_in: [f32; OSCILLATORS] = match &route {
            Some(state) if ROUTE => std::array::from_fn(|osc| state.phase_input(&frame.route, osc)),
            _ => [0.0; OSCILLATORS],
        };
        if self.countdown == 0 {
            self.control(frame, scratch, more);
            self.countdown = frame.control_frames;
        }
        self.countdown -= 1;
        self.age = self.age.saturating_add(1);
        let base = frame.base;
        let amp = curve(self.state.amp.next_level(), base[AMP_ENV + CURVE]);
        if self.block.pitch_ramp != 1.0 {
            self.ramp_pitch();
        }
        let ctl = &self.block;
        // The audio-rate targets: amp level, FM and ring.
        let (level_mod, fm, ring) = if ctl.audio_rate {
            let [level, fm, ring] = &mut self.ramps;
            (
                level.next_value(),
                (ctl.fm + fm.next_value()).clamp(0.0, 1.0),
                (ctl.ring + ring.next_value()).clamp(0.0, 1.0),
            )
        } else {
            (0.0, ctl.fm, ctl.ring)
        };

        // The oscillators.
        let (mut left, mut right) = (0.0, 0.0);
        let mut osc1_mono = 0.0;
        let mut osc2_mono = 0.0;
        let mut monos = [0.0; OSCILLATORS];
        let mut sides_out = [[0.0; 2]; OSCILLATORS];
        let mut noise_source = None;
        let wrapped = &mut scratch.wrapped;
        if ctl.sync {
            *wrapped = [None; MAX_UNISON];
        }
        let over = self.over || self.over_next;
        let mut over_sub = 0.0;
        let over = over && {
            let links = route.as_ref().filter(|_| ROUTE);
            let input = OverInput { frame, links, fm };
            let out = self.next_over(&input, &mut more.warp_over, wrapped, reset);
            if let Some(out) = &out {
                (left, right) = (out.left, out.right);
                (osc1_mono, osc2_mono) = (out.monos[0], out.monos[1]);
                sides_out = out.sides;
                over_sub = out.sub;
            }
            out.is_some()
        };
        let ctl = &self.block;
        for (osc, o) in ctl.oscs.iter().enumerate().filter(|_| !over) {
            if !o.needed {
                continue;
            }
            let phase_shift = if osc == 1 {
                fm * FM_DEPTH * osc1_mono
            } else {
                0.0
            };
            let phase_shift = if ROUTE {
                phase_shift + phase_in[osc] * FM_DEPTH
            } else {
                phase_shift
            };
            let modulation = CopyMod {
                osc,
                shift: phase_shift,
                sync: ctl.sync,
            };
            let (mono, l, r) = if o.warp.on {
                // The source of this frame for an oscillator before this one, else of the last frame.
                let (source, source_increment) = match o.warp.source {
                    warp::NOISE_SOURCE => (
                        *noise_source.get_or_insert_with(|| self.warp_noise.white()),
                        NOISE_INCREMENT,
                    ),
                    j if j < osc => (monos[j], self.increments[j][0]),
                    j => (self.last_mono[j], self.increments[j][0]),
                };
                let (table, position) =
                    o.wave.warp_table(frame.tables.table(osc, o.table), o.shape);
                let settings = WarpFrame {
                    position,
                    modes: o.warp.modes,
                    remap: &frame.tables.remaps[osc],
                    source,
                    source_increment,
                    amounts: o.warp.amounts,
                    spread: ctl.warp_spread,
                };
                let (phases, increments) = (&mut self.phases[osc], &self.increments[osc]);
                let copies = &o.copies;
                // One loop for each kind of table: the reads need no switch.
                match table {
                    TableRef::User(bank) => run_warped(
                        bank, &settings, modulation, phases, increments, copies, wrapped,
                    ),
                    TableRef::Builtin(table) => run_warped(
                        table, &settings, modulation, phases, increments, copies, wrapped,
                    ),
                    TableRef::Raw(table) => run_warped(
                        table, &settings, modulation, phases, increments, copies, wrapped,
                    ),
                }
            } else {
                run_plain(
                    frame,
                    osc,
                    o,
                    modulation,
                    &mut self.phases[osc],
                    &self.increments[osc],
                    wrapped,
                )
            };
            left += l;
            right += r;
            if ROUTE {
                sides_out[osc] = [l, r];
            }
            monos[osc] = mono;
            if osc == 0 {
                osc1_mono = mono;
            } else if osc == 1 {
                osc2_mono = mono;
            }
        }
        if !over {
            self.last_mono = monos;
        }
        let ctl = &self.block;
        let ring_out = ring * osc1_mono * osc2_mono;
        let mut center = ring_out;
        let (mut sub_out, mut noise_out) = (0.0, 0.0);
        if ctl.sub > 0.0 {
            sub_out = if over {
                over_sub
            } else {
                next_sub(&mut self.sub_phase, ctl, frame)
            };
            center += sub_out;
        }
        if ctl.noise > 0.0 {
            let value = match base[NOISE_TYPE] as usize {
                0 => self.noise.white(),
                1 => self.noise.pink(),
                kind => noise_loop(
                    &mut self.noise_place,
                    &frame.tables.noise[kind - noise::GENERATED],
                    ctl.noise_step,
                ),
            };
            noise_out = value * ctl.noise;
            center += noise_out;
        }
        let sides = if frame.plans.stereo { 2 } else { 1 };
        let out = if let (true, Some(state)) = (ROUTE, &mut route) {
            let outs = &mut state.voice.outs;
            outs[..OSCILLATORS].copy_from_slice(&sides_out);
            outs[Node::Sub.index()] = [sub_out; 2];
            outs[Node::Noise.index()] = [noise_out; 2];
            outs[Node::Ring.index()] = [ring_out; 2];
            state.run(
                &frame.route,
                &self.block,
                &mut self.filters,
                lines,
                more,
                sides,
            )
        } else {
            left += center;
            right += center;
            let filters = &mut self.filters;
            fixed_filters(
                filters,
                ctl,
                frame.parallel,
                [left, right],
                sides,
                lines,
                more,
            )
        };

        // The amplifier.
        let gain = if ctl.audio_rate {
            amp * ctl.amp_velocity * (ctl.amp_level + level_mod).clamp(0.0, 1.0)
        } else {
            amp * ctl.amp_scale
        };
        (out[0] * gain, out[1] * gain)
    }

    /// Move the phase increments of the oscillators one frame along the pitch ramp.
    fn ramp_pitch(&mut self) {
        let ramp = self.block.pitch_ramp;
        for (osc, control) in self.block.oscs.iter().enumerate() {
            if control.needed {
                let count = control.copies.count.min(MAX_UNISON);
                for increment in &mut self.increments[osc][..count] {
                    *increment = (*increment * ramp).min(0.45);
                }
            }
        }
        self.block.osc1_increment *= ramp;
    }
}
