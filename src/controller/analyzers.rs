//! What the window shows of the analyzer devices: the curves and the spectrogram of the spectrum
//! analyzer, the pitch of the tuner with its history, and the history of the loudness meters.
//!
//! The spectrum analyzer and the tuner read the frames of the scope queue, which has one device at
//! a time ([`Controller::set_scope`]). They work only while a panel shows them. The loudness
//! meters measure in the engine all the time, and each report brings one point of the history.

use sounder_dsp::effects::tools;
use sounder_engine::{DeviceId, DeviceKind};
use sounder_model::DeviceModel;
use sounder_ui::analyzer::{Analyzer, Curve, Setup, Signals};

use super::Controller;

pub mod loudness_history;
pub mod tuner;

use loudness_history::{LoudnessHistories, LoudnessHistory};
use tuner::Tuner;

/// A curve that the user kept to compare another sound with it.
#[derive(Debug, Clone)]
pub struct KeptCurve {
    /// The name of the place where it comes from.
    pub name: String,
    /// The first curve of the analyzer at that time.
    pub curve: Curve,
}

/// The state of the analyzers. See the module documentation.
#[derive(Default)]
pub(super) struct Analyzers {
    /// The analyzer of the scope device while it is a spectrum analyzer.
    spectrum: Option<Analyzer>,
    /// The tuner of the scope device while it is a tuner.
    tuner: Option<Tuner>,
    /// The device of `spectrum` or `tuner`.
    device: Option<DeviceId>,
    kept: Option<KeptCurve>,
    pub(super) loudness: LoudnessHistories,
}

/// Give the value of parameter `index` of a device, or its default.
fn value(device: &DeviceModel, infos: &[sounder_dsp::ParamInfo], index: usize) -> f32 {
    let value = device.params.get(index).copied();
    infos[index].clamp(value.unwrap_or(infos[index].default))
}

/// Give the values of the analysis of a spectrum analyzer.
fn setup_of(device: &DeviceModel, rate: f32) -> Setup {
    let step = |index| value(device, &tools::SPECTRUM_PARAMS, index) as usize;
    Setup {
        rate,
        size: tools::RESOLUTION_SIZES[step(tools::RESOLUTION)],
        signals: match step(tools::CHANNELS) {
            0 => Signals::Sum,
            1 => Signals::Sides,
            _ => Signals::MidSide,
        },
        average: tools::AVERAGE_SECONDS[step(tools::AVERAGE)],
    }
}

impl Analyzers {
    /// Take a new scope device. A device that comes back a short time after its panel went away
    /// goes on with its picture.
    pub(super) fn choose(&mut self, device: Option<DeviceId>) {
        if device.is_some() && device != self.device {
            (self.spectrum, self.tuner, self.device) = (None, None, device);
        }
    }

    /// Forget all sounds before another project comes: its devices can have the same IDs. The kept
    /// curve stays: a person can compare two projects.
    pub(super) fn forget(&mut self) {
        let kept = self.kept.take();
        *self = Self {
            kept,
            ..Self::default()
        };
    }

    /// Take new frames of the scope device. Give `false` for a device that is no analyzer: the
    /// spectrum of the device pictures shows it.
    pub(super) fn push(&mut self, device: &DeviceModel, frames: &[[f32; 2]], rate: f32) -> bool {
        match device.kind {
            DeviceKind::Spectrum => {
                let setup = setup_of(device, rate);
                let analyzer = self.spectrum.get_or_insert_with(|| Analyzer::new(setup));
                if analyzer.setup() != setup {
                    analyzer.set_up(setup);
                }
                analyzer.push(frames);
                true
            }
            DeviceKind::Tuner => {
                let tuner = self.tuner.get_or_insert_with(|| Tuner::new(rate));
                tuner.push(frames, rate);
                true
            }
            _ => false,
        }
    }
}

impl Controller {
    /// The analysis of a spectrum analyzer, if the scope has this device and its first frames came.
    pub fn analyzer(&self, device: DeviceId) -> Option<&Analyzer> {
        let analyzer = self.analyzers.spectrum.as_ref();
        analyzer.filter(|_| self.scope() == Some(device))
    }

    /// The pitch and the history of a tuner, if the scope has this device and its first frames
    /// came.
    pub fn tuner(&self, device: DeviceId) -> Option<&Tuner> {
        let tuner = self.analyzers.tuner.as_ref();
        tuner.filter(|_| self.scope() == Some(device))
    }

    /// Stop the picture of the spectrum analyzer of the scope, or let it run again.
    pub fn freeze_analyzer(&mut self, is_frozen: bool) {
        if let Some(analyzer) = &mut self.analyzers.spectrum {
            analyzer.is_frozen = is_frozen;
        }
    }

    /// Start the highest levels of the spectrum analyzer of the scope again.
    pub fn clear_held_levels(&mut self) {
        if let Some(analyzer) = &mut self.analyzers.spectrum {
            analyzer.clear_held();
        }
    }

    /// Keep the first curve of the spectrum analyzer of the scope under a name, to compare other
    /// sounds with it. `None` forgets the kept curve. The project does not have it.
    pub fn keep_curve(&mut self, name: Option<String>) {
        self.analyzers.kept = name.and_then(|name| {
            let curve = self.analyzers.spectrum.as_ref()?.curves()[0].clone();
            Some(KeptCurve { name, curve })
        });
    }

    /// The curve that the user kept.
    pub fn kept_curve(&self) -> Option<&KeptCurve> {
        self.analyzers.kept.as_ref()
    }

    /// The history of a loudness meter, or `None` before its first report.
    pub fn loudness_history(&self, device: DeviceId) -> Option<&LoudnessHistory> {
        self.analyzers.loudness.of(device)
    }

    /// Take `frames` as the output of the scope device, for window tests without an audio device.
    #[cfg(test)]
    pub(crate) fn report_scope(&mut self, frames: &[[f32; 2]]) {
        let device = self.scope().and_then(|id| self.project.device(id));
        if let Some(device) = device {
            self.analyzers.push(device, frames, 48_000.0);
        }
    }
}

#[cfg(test)]
mod tests;
