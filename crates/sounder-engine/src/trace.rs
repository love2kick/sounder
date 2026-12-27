//! The history of the levels of dynamics devices for the pictures of the window.
//!
//! While the engine traces a device ([`crate::Command::SetTraced`]), its node
//! collects one point for each 5 ms. The engine sends the points with the meters
//! as [`crate::Status::Trace`]. A device that is not traced has no cost.

use sounder_dsp::{Device, TracePoint};
use sounder_model::DeviceId;

/// The most devices that the engine traces at the same time.
pub const MAX_TRACED: usize = 8;

/// The devices to trace: the free places are `None`.
pub type TracedDevices = [Option<DeviceId>; MAX_TRACED];

/// The time of one point in seconds. A point ends with a block, so it can be longer.
const POINT_SECONDS: f32 = 0.005;

/// The most points between two meter reports. More time goes into the last point.
const POINTS: usize = 32;

/// The points of one device since the last meter report.
#[derive(Debug, Clone)]
pub(crate) struct Trace {
    /// The time of one frame in seconds.
    frame_seconds: f32,
    points: [TracePoint; POINTS],
    count: usize,
}

impl Trace {
    /// Make a trace without points for a sample rate in Hz. Does not allocate.
    pub(crate) fn new(rate: f32) -> Self {
        Self {
            frame_seconds: 1.0 / rate,
            points: [TracePoint::SILENCE; POINTS],
            count: 0,
        }
    }

    /// Add the last `frames` frames of a device.
    pub(crate) fn add(&mut self, frames: usize, device: &mut dyn Device) {
        let seconds = frames as f32 * self.frame_seconds;
        let Some(point) = device.take_trace(seconds) else {
            return;
        };
        let last = self.points[..self.count].last();
        let is_open = last.is_some_and(|last| last.seconds < POINT_SECONDS);
        if !is_open && self.count < POINTS {
            self.points[self.count] = point;
            self.count += 1;
        } else {
            self.points[self.count - 1].join(point);
        }
    }

    /// Give the points to `report`, the oldest first, and start again.
    pub(crate) fn take(&mut self, mut report: impl FnMut(TracePoint)) {
        for point in &self.points[..self.count] {
            report(*point);
        }
        self.count = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A device whose level goes up by 1 dB with each point.
    struct Rising(f32);

    impl Device for Rising {
        fn set_param(&mut self, _index: usize, _value: f32) {}

        fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
            (left, right)
        }

        fn take_trace(&mut self, seconds: f32) -> Option<TracePoint> {
            self.0 += 1.0;
            Some(TracePoint {
                seconds,
                level: self.0,
                reduction: -self.0,
                ..TracePoint::SILENCE
            })
        }
    }

    fn points(blocks: &[usize]) -> Vec<TracePoint> {
        let (mut trace, mut device) = (Trace::new(48_000.0), Rising(0.0));
        for frames in blocks {
            trace.add(*frames, &mut device);
        }
        let mut points = Vec::new();
        trace.take(|point| points.push(point));
        trace.take(|_| panic!("the points come only one time"));
        points
    }

    #[test]
    fn small_blocks_join_until_a_point_has_its_time() {
        let points = points(&[100, 100, 100, 256, 50]);
        let frames: Vec<_> = (points.iter())
            .map(|point| (point.seconds * 48_000.0).round() as usize)
            .collect();
        assert_eq!(frames, [300, 256, 50]);
        assert_eq!((points[0].level, points[0].reduction), (3.0, -3.0));
    }

    /// A long time between two reports loses no time and no peak.
    #[test]
    fn a_full_trace_joins_the_rest_into_its_last_point() {
        let points = points(&[256; 100]);
        assert_eq!(points.len(), POINTS);
        let seconds: f32 = points.iter().map(|point| point.seconds).sum();
        assert!((seconds - 25_600.0 / 48_000.0).abs() < 1e-4);
        assert_eq!(points[POINTS - 1].level, 100.0);
    }
}
