//! The notice about a project with a high engine load.

use std::time::{Duration, Instant};

use sounder_engine::TrackId;

use crate::controller::load::whole;
use crate::controller::{Controller, NoticeKind};

/// The engine load from which the project is heavy.
const HEAVY_LOAD: f32 = 0.7;
/// The time over [`HEAVY_LOAD`] before the notice.
const HEAVY_TIME: Duration = Duration::from_secs(5);
/// The shortest time between two "heavy project" notices.
const HEAVY_REPEAT: Duration = Duration::from_secs(120);

/// How long the engine load is high, and when the user got the notice.
#[derive(Default)]
pub(super) struct HeavyWatch {
    /// The time since the load is over [`HEAVY_LOAD`], or `None`.
    since: Option<Instant>,
    /// The time of the last notice, or `None`.
    told: Option<Instant>,
}

impl HeavyWatch {
    /// Follow the load at the time `now`: `heavy` tells if it is over [`HEAVY_LOAD`]. Tell if
    /// the user gets the notice now.
    fn is_due(&mut self, heavy: bool, now: Instant) -> bool {
        if !heavy {
            self.since = None;
            return false;
        }
        let since = *self.since.get_or_insert(now);
        let told_lately = self
            .told
            .is_some_and(|told| now.duration_since(told) < HEAVY_REPEAT);
        if now.duration_since(since) < HEAVY_TIME || told_lately {
            return false;
        }
        self.told = Some(now);
        true
    }
}

impl Controller {
    /// Give a notice when the engine load stays over [`HEAVY_LOAD`] for
    /// [`HEAVY_TIME`] while the transport plays: it names the three tracks
    /// with the highest load and the way to freeze them.
    pub(in crate::controller) fn check_heavy(&mut self, now: Instant) {
        let load = &self.load;
        let heavy = load.playing && load.average >= HEAVY_LOAD;
        if !self.renders.heavy.is_due(heavy, now) {
            return;
        }
        let names: Vec<String> = self
            .heaviest_tracks(3)
            .into_iter()
            .filter_map(|id| {
                let name = &self.project.track(id)?.name;
                Some(format!("{name} {}", whole(load.track(id))))
            })
            .collect();
        let costly = if names.is_empty() {
            String::new()
        } else {
            format!(" The costly tracks: {}.", names.join(", "))
        };
        let text = format!(
            "The project is heavy: CPU {:.0} %.{costly} Freeze them in the track menu, \
             or use Edit → Freeze all MIDI tracks.",
            load.average * 100.0
        );
        self.notice(NoticeKind::Info, text);
    }

    /// Give at most `count` tracks that use the most CPU, the heaviest first.
    /// Frozen tracks and tracks without a load are not in the list.
    pub fn heaviest_tracks(&self, count: usize) -> Vec<TrackId> {
        let mut tracks: Vec<(f32, TrackId)> = self
            .project
            .tracks()
            .iter()
            .filter(|track| !self.is_frozen(track.id))
            .map(|track| (self.load.track(track.id), track.id))
            .filter(|(load, _)| *load > 0.0)
            .collect();
        tracks.sort_by(|a, b| b.0.total_cmp(&a.0));
        tracks.into_iter().take(count).map(|(_, id)| id).collect()
    }
}
