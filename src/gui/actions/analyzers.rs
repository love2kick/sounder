//! What the device panels show and let the person hear.

use sounder_engine::DeviceId;

use crate::controller::Controller;

/// What a device panel shows or lets the person hear. It is no edit of the project.
#[derive(Debug, Clone, PartialEq)]
pub enum AnalyzerAction {
    /// Listen to a point of an EQ (from 0), or to the full sound.
    ListenEqPoint(Option<(DeviceId, usize)>),
    /// Let a band of a distortion or of a multiband compressor (from 0) sound alone, or all bands.
    SoloBand(Option<(DeviceId, usize)>),
    /// Listen to the side-chain of a compressor or a gate, or to the full sound.
    ListenSideChain(Option<DeviceId>),
    /// Stop the picture of the spectrum analyzer, or let it run again.
    Freeze(bool),
    /// Start the highest levels of the spectrum analyzer again.
    ClearHeldLevels,
    /// Keep the curve of the spectrum analyzer under a name, or forget the kept curve.
    KeepCurve(Option<String>),
    /// Ask for the level history of these devices, and of no other one.
    TraceDevices(Vec<DeviceId>),
    /// Show the level of a band of a distortion (from 0).
    WatchBand(DeviceId, usize),
    /// Set the number of points of a new EQ (3 or 5) in the settings.
    EqStartPoints(usize),
    /// Show the spectrum of the output of a device, or of no device.
    Scope(Option<DeviceId>),
}

impl AnalyzerAction {
    /// Do the action in the controller.
    pub(super) fn apply(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::ListenEqPoint(point) => controller.listen_eq_point(point),
            Self::SoloBand(band) => controller.solo_band(band),
            Self::ListenSideChain(device) => controller.listen_to_side_chain(device),
            Self::Freeze(is_frozen) => controller.freeze_analyzer(is_frozen),
            Self::ClearHeldLevels => controller.clear_held_levels(),
            Self::KeepCurve(name) => controller.keep_curve(name),
            Self::TraceDevices(ids) => controller.trace_devices(&ids),
            Self::WatchBand(id, band) => controller.watch_distortion_band((id, band)),
            Self::EqStartPoints(points) => controller.set_eq_start_points(points),
            Self::Scope(device) => controller.set_scope(device),
        }
        Ok(())
    }
}
