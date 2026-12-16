//! The routing plan of a render graph: play levels and latencies of tracks
//! with groups, track outputs, audio inputs and side-chains.
//!
//! The latencies are in frames. Each track has these points:
//!
//! - entry: the latency of the signal at the input of the device chain. The
//!   outputs of the member tracks arrive there at the same time. A track
//!   without members has entry 0. Its own clips and instrument wait for the
//!   members (source delay).
//! - target: the latency at which the output must arrive: the entry of the
//!   receiving track, or the master latency for the master.
//! - compensation: the delay after the device chain that brings the track to
//!   its target. A track delay moves the track from its target: a positive
//!   delay plays later, a negative delay earlier (then the others wait).
//!
//! The sends of all tracks arrive at the return tracks at the master latency:
//! a track inside a group delays its sends by the difference. The audio
//! input of a track is not aligned: it is a live input, like a recording
//! input. A side-chain input is delayed to the time of its device if it is
//! early. A late side-chain cannot be aligned and stays late.

use sounder_model::{Project, Tap};

/// The routing of one track in the render graph.
#[derive(Debug, Clone, Default)]
pub(crate) struct TrackRoute {
    /// The play level: the track needs only tracks of lower levels.
    pub level: usize,
    /// The graph index of the track that gets the output, or `None` for the master.
    pub output: Option<usize>,
    /// The graph indices of the tracks that send their output into this track, in track order.
    pub members: Vec<usize>,
    /// The audio input: the graph index of the source track and the tap.
    pub audio_input: Option<(usize, Tap)>,
    /// The latency at the input of the device chain.
    pub entry: u32,
    /// The delay after the device chain.
    pub compensation: u32,
    /// The delay of the own clips and instrument.
    pub source_delay: u32,
    /// The delay of the sends to the time of the master.
    pub send_delay: u32,
    /// The latency of the signal after the mixer channel.
    pub out: u32,
}

/// The routing plan of all tracks.
#[derive(Debug, Clone, Default)]
pub(crate) struct Routing {
    /// One entry for each track, in track order.
    pub tracks: Vec<TrackRoute>,
    /// The latency at which all outputs to the master arrive.
    pub master: u32,
    /// The taps that other tracks or devices read: one flag for each tap of each track.
    taps: Vec<[bool; 3]>,
}

impl Routing {
    /// Make the plan for `project` with the latency of each track
    /// (instrument and device chain) in `latencies` at a sample rate in Hz.
    ///
    /// A routing with a cycle (a broken file) plays all tracks into the master
    /// without connections.
    pub(crate) fn new(project: &Project, latencies: &[u32], sample_rate: u32) -> Self {
        let tracks = project.tracks();
        let count = tracks.len();
        let levels = project.routing_levels().ok();
        let index_of = |id| project.track_index(id);
        let mut routes: Vec<TrackRoute> = (0..count).map(|_| TrackRoute::default()).collect();
        let mut taps = vec![[false; 3]; count];
        if let Some(levels) = &levels {
            for (index, track) in tracks.iter().enumerate() {
                let route = &mut routes[index];
                route.level = levels[index] as usize;
                route.output = track.routing.output.and_then(index_of);
                route.audio_input = track
                    .routing
                    .audio_input
                    .filter(|_| !track.is_midi())
                    .and_then(|input| Some((index_of(input.track)?, input.tap)));
                if let Some((source, tap)) = route.audio_input {
                    taps[source][tap_slot(tap)] = true;
                }
            }
            for index in 0..count {
                if let Some(output) = routes[index].output {
                    routes[output].members.push(index);
                }
            }
            // Also the devices in the chains of audio racks.
            let sidechains = tracks
                .iter()
                .map(|t| t.devices.as_slice())
                .chain(project.returns().iter().map(|r| r.devices.as_slice()))
                .chain(std::iter::once(
                    project
                        .devices(sounder_model::ChannelTarget::Master)
                        .unwrap_or_default(),
                ))
                .flat_map(sounder_model::rack::sidechains);
            for sidechain in sidechains {
                if let Some(source) = index_of(sidechain.track) {
                    taps[source][tap_slot(sidechain.tap)] = true;
                }
            }
        }

        // The latency of each track without the track delay: a positive delay
        // looks like less latency, so the track arrives later.
        let effective: Vec<i64> = tracks
            .iter()
            .zip(latencies)
            .map(|(track, &latency)| i64::from(latency) - delay_frames(track, sample_rate))
            .collect();
        let mut order: Vec<usize> = (0..count).collect();
        order.sort_by_key(|&index| routes[index].level);
        let mut entry = vec![0_i64; count];
        for &index in &order {
            entry[index] = routes[index]
                .members
                .iter()
                .map(|&m| entry[m] + effective[m])
                .max()
                .unwrap_or(0)
                .max(0);
        }
        let master = (0..count)
            .filter(|&index| routes[index].output.is_none())
            .map(|index| entry[index] + effective[index])
            .max()
            .unwrap_or(0)
            .max(0);
        for (index, track) in tracks.iter().enumerate() {
            let target = routes[index].output.map_or(master, |output| entry[output]);
            let route = &mut routes[index];
            route.entry = entry[index] as u32;
            route.compensation = (target - entry[index] - effective[index]).max(0) as u32;
            route.source_delay = if track.routing.group {
                0
            } else {
                entry[index] as u32
            };
            route.send_delay = (master - target).max(0) as u32;
            route.out = (target + delay_frames(track, sample_rate)).max(0) as u32;
        }
        Self {
            tracks: routes,
            master: master as u32,
            taps,
        }
    }

    /// Tell if another track or a device reads tap `tap` of track `index`.
    pub(crate) fn tap_used(&self, index: usize, tap: Tap) -> bool {
        self.taps.get(index).is_some_and(|t| t[tap_slot(tap)])
    }

    /// Give the latency of tap `tap` of track `index`. `instrument` is the
    /// latency of the instrument of the track and `chain` the latency of its
    /// device chain.
    pub(crate) fn tap_latency(&self, index: usize, tap: Tap, instrument: u32, chain: u32) -> u32 {
        let route = &self.tracks[index];
        match tap {
            Tap::PreFx => route.entry + instrument,
            Tap::PostFx => route.entry + instrument + chain,
            Tap::PostMixer => route.out,
        }
    }
}

/// The index of a tap in a flag array: the order of [`Tap::ALL`].
pub(crate) fn tap_slot(tap: Tap) -> usize {
    match tap {
        Tap::PreFx => 0,
        Tap::PostFx => 1,
        Tap::PostMixer => 2,
    }
}

/// Give the track delay of a track in frames.
fn delay_frames(track: &sounder_model::TrackModel, sample_rate: u32) -> i64 {
    let ms = track.routing.delay_ms.clamp(
        -sounder_model::MAX_TRACK_DELAY_MS,
        sounder_model::MAX_TRACK_DELAY_MS,
    );
    (f64::from(ms) * f64::from(sample_rate) / 1000.0).round() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_members_arrive_at_group_entry_and_sends_wait_for_the_master() {
        let mut project = Project::new();
        let a = project.add_track("A");
        let b = project.add_track("B");
        let plain = project.add_track("Plain");
        let group = project.add_group("Group", 0, &[a, b]);
        let index = |id| project.track_index(id).unwrap();
        let mut latencies = vec![0; 4];
        latencies[index(a)] = 10;
        latencies[index(group)] = 5;
        let routing = Routing::new(&project, &latencies, 48_000);
        let route = |id| &routing.tracks[index(id)];
        assert_eq!(route(group).entry, 10);
        assert_eq!(route(a).compensation, 0);
        assert_eq!(route(b).compensation, 10);
        assert_eq!(routing.master, 15);
        assert_eq!(route(plain).compensation, 15);
        assert_eq!(route(group).compensation, 0);
        // The sends of the members wait 5 frames for the group chain.
        assert_eq!(route(a).send_delay, 5);
        assert_eq!(route(plain).send_delay, 0);
        assert_eq!(route(group).level, 1);
        assert_eq!(route(plain).level, 0);
    }

    #[test]
    fn track_delay_moves_the_track() {
        let mut project = Project::new();
        let early = project.add_track("Early");
        let late = project.add_track("Late");
        project.track_mut(early).unwrap().routing.delay_ms = -1.0;
        project.track_mut(late).unwrap().routing.delay_ms = 1.0;
        let routing = Routing::new(&project, &[0, 0], 48_000);
        // The early track plays 48 frames before the others: they wait 48 frames.
        assert_eq!(routing.master, 48);
        assert_eq!(routing.tracks[0].compensation, 0);
        assert_eq!(routing.tracks[1].compensation, 96);
    }
}
