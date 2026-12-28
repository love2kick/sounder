//! The hints of the knobs of the multiband compressor.

use sounder_dsp::effects::multiband::{self, BAND, band_of};

use super::Panel;

impl Panel<'_> {
    /// Tell what a knob does.
    pub(super) fn knob_hint(&self, index: usize) -> String {
        let text = match index {
            multiband::LOW_SPLIT => "Low split: the frequency between the low and the mid band",
            multiband::HIGH_SPLIT => "High split: the frequency between the mid and the high band",
            multiband::ATTACK => {
                "Attack all: the time in which the gain goes down. Each band takes its part of it"
            }
            multiband::RELEASE => {
                "Release all: the time in which the gain comes back. Each band takes its part of it"
            }
            multiband::UP_LIMIT => "Up limit: the most gain that quiet sound gets",
            multiband::UP_FLOOR => {
                "Up floor: sound under this level gets no gain, so noise and silence stay quiet"
            }
            multiband::AMOUNT => {
                "Amount: the part of all gain changes. 0 % leaves only the gains of the bands"
            }
            multiband::OUTPUT => "Output: the gain after the bands",
            _ => return self.band_hint(index),
        };
        text.to_owned()
    }

    /// Tell what a knob of a band does.
    fn band_hint(&self, index: usize) -> String {
        let Some(place) = band_of(index).map(|band| &BAND[band]) else {
            return String::new();
        };
        let time = |name: &str, all: usize| {
            let seconds = self.parts.values[all] * self.parts.values[index];
            let text = self.parts.infos[all].format(seconds);
            let all = self.parts.infos[all].name;
            format!("{name}: a part of \"{all} all\". The band has {text} now")
        };
        let text = match index {
            _ if index == place.attack => return time("Attack", multiband::ATTACK),
            _ if index == place.release => return time("Release", multiband::RELEASE),
            _ if index == place.threshold => {
                "Threshold: sound of the band over this level gets quieter"
            }
            _ if index == place.ratio => {
                "Ratio: 4 lets 1 dB of each 4 dB over the threshold through. 1 is off"
            }
            _ if index == place.up_threshold => {
                "Up threshold: sound of the band under this level gets louder. It is never over \
                 the threshold"
            }
            _ if index == place.up_ratio => {
                "Up ratio: 4 leaves 1 dB of each 4 dB under the up threshold. 1 is off"
            }
            _ => "Gain: the gain of the band after its compression",
        };
        text.to_owned()
    }
}
