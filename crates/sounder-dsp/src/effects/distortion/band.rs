//! One band: its fades, its gains, and the gate, the dynamics and the feedback.

use sounder_core::level::db_to_gain;

use super::chain::{Chain, Tone, Voicing};
use super::curve::{Curve, Kind};
use super::dynamics::{Dynamics, Feedback, Gate};
use super::fourfold::Fourfold;
use super::params::{
    BAND, BandParams, FilterKind, OVERSAMPLING, PARAM_COUNT, STATE_BYPASS, STATE_MUTE,
};
use super::{Changes, Stereo, dynamics};
use crate::effects::tone::DC_CUTOFF;
use crate::effects::{OnePole, Ramps};
use crate::filter::SvfCoefficients;
use crate::oversample::{FrameDelay, PART};
use crate::pan::constant_power_pan;
use crate::smoothed::{Glide, Switch};

/// One band.
#[derive(Debug, Clone)]
pub(super) struct Band {
    index: BandParams,
    pub(super) delays: [FrameDelay; 2],
    pub(super) chains: [Chain; 2],
    pub(super) tone: Tone,
    /// The fade of a change of the type or of the filter.
    voice: Switch,
    /// The fades of the states: not bypassed, not muted, and not silent for a solo.
    engaged: Switch,
    sounding: Switch,
    heard: Switch,
    /// The gain of each channel of the distorted signal, with level, pan and mix.
    wet: [Glide; 2],
    /// The gain of the band input in the output.
    dry: Glide,
    /// The gain of the band input in the dry signal of the device.
    through: Glide,
    pub(super) gate: Gate,
    dynamics: Dynamics,
    pub(super) feedback: Feedback,
    /// The gain of the difference of the channels.
    width: Glide,
    /// Tells if the gate, the dynamics or the feedback run.
    pub(super) shaping: bool,
    /// The peak of the last part before the drive, if the band is shaping and
    /// the window shows its level.
    pub(super) peak: f32,
    pub(super) watched: bool,
}

impl Band {
    pub(super) fn new(n: usize, rate: f32) -> Self {
        let on = Switch::new(true, rate);
        let running = Voicing {
            kind: Kind::Clean,
            filter: FilterKind::Off,
        };
        Self {
            index: BAND[n],
            delays: [FrameDelay::new(); 2],
            chains: [Chain::default(); 2],
            tone: Tone {
                running,
                curves: [Curve::new(running.kind, 0.0, 0.0); 2],
                slew: None,
                drive: Glide::at(1.0),
                compensation: Glide::at(1.0),
                filter: SvfCoefficients::default(),
                dc: OnePole::coefficient(DC_CUTOFF, rate),
                voiced: Glide::at(1.0),
                fourfold: Fourfold::new(),
            },
            voice: on,
            engaged: on,
            sounding: on,
            heard: on,
            wet: [Glide::at(1.0); 2],
            dry: Glide::at(0.0),
            through: Glide::at(1.0),
            gate: Gate::new(rate),
            dynamics: Dynamics::new(rate),
            feedback: Feedback::new(rate, &BAND[n]),
            width: Glide::at(1.0),
            shaping: false,
            peak: 0.0,
            watched: false,
        }
    }

    /// Give what the parameters want the band to run.
    fn wanted(&self, ramps: &Ramps<PARAM_COUNT>) -> Voicing {
        Voicing {
            kind: Kind::from_value(ramps.get(self.index.kind)),
            filter: FilterKind::from_value(ramps.get(self.index.filter)),
        }
    }

    /// Tell if the distorted signal is a part of the output: its chain runs.
    pub(super) fn is_active(&self) -> bool {
        ![self.engaged, self.sounding, self.heard]
            .iter()
            .any(Switch::is_off)
    }

    /// Tell if a fade runs or waits.
    pub(super) fn is_fading(&self, ramps: &Ramps<PARAM_COUNT>) -> bool {
        [self.voice, self.engaged, self.sounding, self.heard]
            .iter()
            .any(Switch::is_fading)
            || self.is_active()
                && (self.wanted(ramps) != self.tone.running
                    || self.tone.fourfold.is_changing(ramps.get(OVERSAMPLING))
                    || self.gate.is_leaving()
                    || self.feedback.is_gliding())
    }

    /// Set the values for the end of the next part. `changed` has a bit for
    /// each parameter that moved. `solo` tells if a solo of another band
    /// silences this one. With `fresh` nobody hears the band now: it starts
    /// again without fades.
    pub(super) fn plan(
        &mut self,
        ramps: &Ramps<PARAM_COUNT>,
        (changed, solo, fresh): (Changes, bool, bool),
        rate: f32,
    ) {
        let was_active = self.is_active() && !fresh;
        self.set_switches(ramps.get(self.index.state), solo, fresh, rate);
        let starts = self.start_sound(self.wanted(ramps), was_active, rate);
        self.tone.plan(ramps, self.index, (changed, starts), rate);
        if self.tone.fourfold.plan(ramps.get(OVERSAMPLING), starts) {
            (self.chains.iter_mut()).for_each(|chain| chain.quarters.reset());
        }
        if self.is_active() {
            self.shape(ramps, (changed, starts, !was_active, fresh), rate);
        }
        self.set_gains(ramps);
        if fresh {
            self.settle();
        }
    }

    /// Set the fades of the state of the band and of a solo of another band.
    fn set_switches(&mut self, state: f32, solo: bool, fresh: bool, rate: f32) {
        for (switch, on) in [
            (&mut self.engaged, state != STATE_BYPASS),
            (&mut self.sounding, state != STATE_MUTE),
            (&mut self.heard, !solo),
        ] {
            if fresh {
                *switch = Switch::new(on, rate);
            }
            switch.set(on);
        }
    }

    /// Start the sound `wanted` if nobody hears the old one now, or fade the old
    /// one out. Tell if the chains start again.
    fn start_sound(&mut self, wanted: Voicing, was_active: bool, rate: f32) -> bool {
        if !self.is_active() {
            return false;
        }
        if !was_active {
            self.voice = Switch::new(true, rate);
        } else if self.voice.is_off() {
            self.voice.set(true);
        } else {
            self.voice.set(wanted == self.tone.running);
            return false;
        }
        self.tone.running = wanted;
        self.chains = [Chain::default(); 2];
        true
    }

    /// Set the gains and the width for the end of the next part.
    fn set_gains(&mut self, ramps: &Ramps<PARAM_COUNT>) {
        let index = self.index;
        self.width.to = ramps.get(index.width);
        self.tone.voiced.to = self.voice.skip(PART);
        let sound = self.sounding.skip(PART) * self.heard.skip(PART);
        let mix = ramps.get(index.mix) * self.engaged.skip(PART);
        let level = db_to_gain(ramps.get(index.level)) * mix * sound;
        self.dry.to = (1.0 - mix) * sound;
        self.through.to = self.heard.skip(0);
        let (left, right) = constant_power_pan(ramps.get(index.pan));
        for (glide, pan) in self.wet.iter_mut().zip([left, right]) {
            glide.to = level * pan;
        }
    }

    /// Tell if the gate, the dynamics or the feedback have something to do.
    fn is_shaping(&self) -> bool {
        self.gate.running || self.dynamics.is_on() || self.feedback.is_on()
    }

    /// Set the values of the gate, the dynamics and the feedback for the end
    /// of the next part. `cleared` tells that the chains are new, `starts` that the band
    /// did not run before, `fresh` that the sound starts from silence.
    fn shape(
        &mut self,
        ramps: &Ramps<PARAM_COUNT>,
        (changed, cleared, starts, fresh): (Changes, bool, bool, bool),
        rate: f32,
    ) {
        let index = &self.index;
        let gate = [index.gate, index.gate_amount, index.gate_release];
        let gate_moved = starts || gate.iter().any(|n| changed & 1 << n != 0);
        self.gate.plan(ramps, index, (gate_moved, fresh), rate);
        self.dynamics.plan(ramps.get(index.dynamics), starts);
        if fresh {
            self.dynamics.rest();
        }
        self.feedback.plan(ramps, index, starts);
        let shaping = self.is_shaping();
        if shaping && (cleared || !self.shaping) {
            // A clean band goes on with the frames that wait in the dry path.
            for (chain, delay) in self.chains.iter_mut().zip(&self.delays) {
                chain.clean = *delay;
            }
        }
        self.shaping = shaping;
    }

    /// End the lines of all values.
    pub(super) fn settle(&mut self) {
        let Tone {
            curves,
            drive,
            compensation,
            voiced,
            fourfold,
            ..
        } = &mut self.tone;
        curves[0] = curves[1];
        for glide in [drive, compensation, voiced, &mut fourfold.share] {
            glide.settle();
        }
        let others = [
            &mut self.dry,
            &mut self.through,
            &mut self.width,
            &mut self.dynamics.amount,
            &mut self.feedback.amount,
            &mut self.feedback.spread,
            &mut self.feedback.delay,
        ];
        for glide in self.wet.iter_mut().chain(others) {
            glide.settle();
        }
        // The parts that end here keep no sound: else the band never gets silent.
        if self.shaping && self.tone.running.kind == Kind::Clean && !self.feedback.is_on() {
            self.chains
                .iter_mut()
                .for_each(|c| c.dc = OnePole::default());
        }
        if self.shaping && !self.is_shaping() {
            self.shaping = false;
            self.chains.iter_mut().for_each(|c| c.clean.reset());
        }
    }

    /// Process a part. `input` is the band of the crossover for each channel
    /// in use, `peaks` the levels of the input of the device, `out` the sum of
    /// the bands, `through` the dry signal of the device.
    pub(super) fn process(
        &mut self,
        (input, peaks, start, frames): (&Stereo, &[f32; PART], usize, usize),
        mono: bool,
        out: &mut Stereo,
        through: Option<&mut Stereo>,
    ) {
        let used = if mono { 1 } else { 2 };
        let mut dry: Stereo = [[0.0; PART]; 2];
        for ((delay, input), dry) in self.delays.iter_mut().zip(input).zip(&mut dry).take(used) {
            delay.process(&input[..frames], &mut dry[..frames]);
        }
        let mut wet = dry;
        let active = self.is_active() || self.wet.iter().any(|glide| !glide.is_zero());
        if active && self.shaping {
            self.shaped((input, &peaks[..frames], start), &mut wet[..used]);
        } else if active {
            let channels = self.chains.iter_mut().zip(input).zip(&mut wet);
            for ((chain, input), wet) in channels.take(used) {
                let wet = &mut wet[..frames];
                self.tone.process(chain, &input[..frames], start, wet);
            }
        }
        if mono {
            dry[1] = dry[0];
            wet[1] = wet[0];
        } else if active && (self.width.from != 1.0 || self.width.to != 1.0) {
            dynamics::widen(&mut wet, &self.width.line(start));
        }
        for (channel, out) in out.iter_mut().enumerate() {
            let out = &mut out[..frames];
            self.dry.add(start, &dry[channel], out);
            self.wet[channel].add(start, &wet[channel], out);
        }
        if let Some(through) = through {
            for (dry, through) in dry.iter().zip(through) {
                self.through.add(start, dry, &mut through[..frames]);
            }
        }
    }

    /// Process a part with the gate, the dynamics and the feedback. `wet` has
    /// the delayed band input of the channels in use at the start.
    ///
    /// The feedback needs the output from one delay before. A short delay
    /// divides the part: the output is there when the next piece needs it.
    #[inline(never)]
    fn shaped(&mut self, (input, peaks, start): (&Stereo, &[f32], usize), wet: &mut [[f32; PART]]) {
        let (used, frames) = (wet.len(), peaks.len());
        let has_feedback = self.feedback.is_on();
        let mut out: Stereo = [[0.0; PART]; 2];
        let mut opens = [1.0; PART];
        let mut done = 0;
        self.peak = 0.0;
        while done < frames {
            let rest = frames - done;
            let count = if has_feedback {
                self.feedback.room(rest)
            } else {
                rest
            };
            let (at, place) = (start + done, done..done + count);
            let mut buffer: Stereo = [[0.0; PART]; 2];
            let piece = &mut buffer[..used];
            for (piece, input) in piece.iter_mut().zip(input) {
                piece[..count].copy_from_slice(&input[place.clone()]);
            }
            if has_feedback {
                (self.feedback).add(at, piece, &mut opens[place.clone()]);
            }
            if self.gate.running {
                self.gate.apply(&peaks[place.clone()], piece);
            }
            if self.dynamics.is_on() {
                self.dynamics.apply(at, count, piece);
            }
            if self.watched {
                let samples = piece.iter().flat_map(|piece| &piece[..count]);
                self.peak = samples.fold(self.peak, |peak, x| peak.max(x.abs()));
            }

            for ((chain, piece), out) in self.chains.iter_mut().zip(&*piece).zip(&mut out) {
                self.tone
                    .distort(chain, &piece[..count], at, &mut out[place.clone()]);
            }
            if has_feedback {
                self.write_feedback(
                    at,
                    count,
                    piece,
                    &out.each_ref().map(|out| &out[place.clone()]),
                );
            }
            done += count;
        }
        for ((chain, out), wet) in self.chains.iter_mut().zip(&mut out).zip(wet) {
            let (out, wet) = (&mut out[..frames], &mut wet[..frames]);
            chain.filter(&self.tone, out);
            self.tone.fade(start, out, wet);
            wet.copy_from_slice(out);
            if has_feedback {
                // The loop rings at a full level until it ends: the output fades with it.
                wet.iter_mut().zip(&opens).for_each(|(x, open)| *x *= open);
            }
        }
    }

    /// Write the output `out` of `count` frames into the loop of the feedback.
    /// `piece` is a work buffer for the channels in use.
    #[inline]
    fn write_feedback(
        &mut self,
        at: usize,
        count: usize,
        piece: &mut [[f32; PART]],
        out: &[&[f32]; 2],
    ) {
        for (chain, (tap, out)) in self.chains.iter_mut().zip(piece.iter_mut().zip(out)) {
            tap[..count].copy_from_slice(out);
            if self.tone.running.kind == Kind::Clean {
                // The other types have no DC. A loop would make it 20 times as large.
                for x in &mut tap[..count] {
                    *x = chain.dc.high(*x, self.tone.dc);
                }
            }
        }
        let voiced = self.tone.voiced;
        let taps = piece.iter_mut().map(|tap| &mut tap[..count]);
        self.feedback.write(at, voiced, taps);
    }

    /// Tell if the band holds only silence in the channels in use.
    pub(super) fn is_clear(&self, used: usize) -> bool {
        self.delays[..used].iter().all(FrameDelay::is_clear)
            && (!self.is_active()
                || (self.chains[..used].iter()).all(|c| c.is_clear(&self.tone.fourfold))
                    && (!self.feedback.is_on() || self.feedback.is_clear()))
    }

    /// Tell if no state of the band moves on in silence.
    pub(super) fn at_rest(&self) -> bool {
        !self.is_active()
            || self.gate.at_rest() && self.dynamics.at_rest() && self.feedback.at_rest()
    }

    /// Move the parts that run on over frames of silence.
    pub(super) fn idle(&mut self, frames: usize) {
        if self.is_active() {
            self.gate.idle(frames);
            self.dynamics.idle(frames);
            self.feedback.idle(frames);
            self.peak = 0.0;
        }
    }

    pub(super) fn reset(&mut self) {
        self.delays = [FrameDelay::new(); 2];
        self.chains = [Chain::default(); 2];
        self.gate.rest();
        self.dynamics.rest();
        self.feedback.rest();
    }
}
