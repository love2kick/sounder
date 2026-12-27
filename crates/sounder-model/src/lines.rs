//! The lines of the grid (scenes) as parts of a song: names, times and the
//! way of a slot clip onto the timeline.
//!
//! In the song, a line plays its length times its repeats. At each repeat, a
//! loop that fits into the line goes on. Each other clip starts again: a clip
//! that plays one time, and a loop that the end of the line cuts. The engine
//! ("Play the lines in order") and [`SlotModel::timeline_clips`] use the same rule.

use std::sync::Arc;

use sounder_core::time::TimeSignature;

use crate::automation::{AutomationLane, AutomationTarget};
use crate::clip::ClipParams;
use crate::line_repeat::{LineGrid, Round};
use crate::midi::MidiArrangementClip;
use crate::project::Project;
use crate::session::{SceneModel, SlotClip, SlotModel};
use crate::timeline::{ClipId, MIN_CLIP_TICKS, TimelineClip, TimelineContent};

/// The usual names of the parts of a song, for the name menu of a line.
pub const LINE_NAMES: [&str; 7] = [
    "Intro", "Verse", "Build", "Chorus", "Drop", "Break", "Outro",
];

/// The part of a tick that a loop can be away from the end of its line and
/// still fits: the frames of a sample are rarely exact ticks.
const FIT_TOLERANCE: f64 = 1.0;

/// Give a name for a line or a track that `names` does not have: `name`, or `name`
/// with the next free number ("Verse" gives "Verse 2", "Verse 2" gives "Verse 3").
pub fn free_name<'a>(name: &str, names: impl Iterator<Item = &'a str> + Clone) -> String {
    let taken = |name: &str| names.clone().any(|n| n.eq_ignore_ascii_case(name));
    if !taken(name) {
        return name.to_owned();
    }
    let (base, number) = name
        .rsplit_once(' ')
        .and_then(|(base, number)| Some((base, number.parse::<u16>().ok()?)))
        .map_or((name, 1), |(base, number)| (base, u32::from(number)));
    let mut number = number + 1;
    while taken(&format!("{base} {number}")) {
        number += 1;
    }
    format!("{base} {number}")
}

/// The place of a line on the timeline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LinePlace {
    /// The start in ticks.
    pub start: f64,
    /// The length of one pass of the line in ticks.
    pub length: f64,
    /// The number of passes.
    pub repeats: u32,
    /// The tempo of the line in BPM.
    pub tempo: f64,
    /// The grid of the clips in the line. A copy of one clip, and of a play in the grid, has
    /// another `length` than the line.
    pub grid: LineGrid,
}

impl LinePlace {
    /// The end in ticks, after all passes.
    pub fn end(&self) -> f64 {
        self.start + self.length * f64::from(self.repeats)
    }
}

impl SlotClip {
    /// The length of one pass of the content in ticks at `tempo` (BPM). Only a
    /// sample without warp depends on the tempo.
    pub fn length_ticks(&self, tempo: f64) -> f64 {
        match self {
            Self::Midi(clip) => clip.length(),
            Self::Audio(clip) => clip.content_ticks(tempo),
        }
    }

    /// Tell if the clip repeats.
    pub fn is_looped(&self) -> bool {
        match self {
            Self::Midi(clip) => clip.looped,
            Self::Audio(clip) => clip.clip.params.looped,
        }
    }

    /// Tell if the clip is a loop that is at its start again after `length`
    /// ticks at `tempo` (BPM): then it plays on at the next pass of its line.
    pub fn loops_into(&self, length: f64, tempo: f64) -> bool {
        let from_start = match self {
            Self::Midi(clip) => clip.loop_start() == 0.0,
            Self::Audio(_) => true,
        };
        let pass = self.length_ticks(tempo);
        if !(self.is_looped() && from_start && pass > 0.0) {
            return false;
        }
        let rest = length % pass;
        rest < FIT_TOLERANCE || pass - rest < FIT_TOLERANCE
    }
}

impl SlotModel {
    /// Give the timeline clips that sound like this slot clip in the line at
    /// `place`, each with the clip ID 0.
    ///
    /// A loop that fits into the line (see [`SlotClip::loops_into`]) gives one
    /// clip for all passes. Each other clip gives one clip for each pass, and
    /// the end of the line cuts it. A clip with repeats on the grid of the line
    /// gives one clip for each [`Round`]. The clip envelopes repeat with the loop.
    /// `holds` tells which targets hold their values between the points.
    ///
    /// The launch settings stay in the slot: a timeline clip has none. A looped
    /// audio clip has at most the short default fade at its end, because the
    /// grid never plays the end of a loop.
    pub fn timeline_clips(
        &self,
        place: &LinePlace,
        holds: &dyn Fn(AutomationTarget) -> bool,
    ) -> Vec<TimelineClip> {
        let plan = self.repeat_plan(place.tempo, &place.grid);
        if let Some(plan) = plan.filter(|plan| !plan.is_endless()) {
            return (0..place.repeats)
                .flat_map(|pass| {
                    let start = place.start + f64::from(pass) * place.length;
                    plan.rounds(place.length)
                        .map(move |round| (start + round.start, round))
                })
                .map(|(start, round)| self.round_clip(start, &round, place.tempo, holds))
                .collect();
        }
        let one = self.clip.loops_into(place.length, place.tempo);
        let (count, length) = if one {
            (1, place.end() - place.start)
        } else {
            (place.repeats, place.length)
        };
        (0..count)
            .map(|pass| {
                let start = place.start + f64::from(pass) * length;
                self.timeline_clip(start, length, place.tempo, holds)
            })
            .collect()
    }

    /// Give the clip of one round at `start`: it is a loop only if its content repeats there.
    fn round_clip(
        &self,
        start: f64,
        round: &Round,
        tempo: f64,
        holds: &dyn Fn(AutomationTarget) -> bool,
    ) -> TimelineClip {
        if self.clip.looped() == round.looped {
            return self.timeline_clip(start, round.length, tempo, holds);
        }
        let mut slot = self.clone();
        slot.clip.set_looped(round.looped);
        slot.timeline_clip(start, round.length, tempo, holds)
    }

    /// Give the clip from its start at `start` for at most `length` ticks.
    fn timeline_clip(
        &self,
        start: f64,
        length: f64,
        tempo: f64,
        holds: &dyn Fn(AutomationTarget) -> bool,
    ) -> TimelineClip {
        let length = length.max(MIN_CLIP_TICKS);
        let content = match &self.clip {
            SlotClip::Audio(clip) => {
                let mut audio = clip.clone();
                audio.clip.params.start = start;
                if audio.clip.params.looped {
                    let fade = ClipParams::default_fade(audio.clip.sample_rate as f32);
                    audio.clip.params.loop_length = length;
                    audio.clip.params.fade_out = audio.clip.params.fade_out.min(fade);
                }
                TimelineContent::Audio(audio)
            }
            SlotClip::Midi(clip) => TimelineContent::Midi(MidiArrangementClip {
                clip: Arc::clone(clip),
                start,
                length: if clip.looped {
                    length
                } else {
                    length.min(clip.length())
                },
                offset: 0.0,
            }),
        };
        let mut clip = TimelineClip {
            id: ClipId(0),
            name: self.name.clone(),
            file: self.file.clone(),
            content,
            color: self.color,
            envelopes: Vec::new(),
        };
        if clip.end(tempo) > start + length + FIT_TOLERANCE {
            clip.trim_end(start + length, tempo);
            if let TimelineContent::Audio(audio) = &mut clip.content {
                let fade = ClipParams::default_fade(audio.clip.sample_rate as f32);
                audio.clip.params.fade_out = audio.clip.params.fade_out.min(fade);
            }
        }
        clip.envelopes = self.played_envelopes(clip.length(tempo), tempo, holds);
        clip
    }

    /// Give the clip envelopes over `length` ticks from the launch: they repeat
    /// with the loop of the clip.
    fn played_envelopes(
        &self,
        length: f64,
        tempo: f64,
        holds: &dyn Fn(AutomationTarget) -> bool,
    ) -> Vec<AutomationLane> {
        let pass = self.clip.length_ticks(tempo);
        let loop_start = match &self.clip {
            SlotClip::Midi(clip) => clip.loop_start(),
            SlotClip::Audio(_) => 0.0,
        };
        let mut parts = Vec::new();
        if self.clip.is_looped() && pass - loop_start >= FIT_TOLERANCE {
            let (mut from, mut left) = (0.0, length);
            while left >= FIT_TOLERANCE {
                let part = left.min(pass - from);
                parts.push((from, from + part));
                left -= part;
                from = loop_start;
            }
        }
        let filled = |lane: &&AutomationLane| !lane.envelope.is_empty();
        let mut lanes: Vec<AutomationLane> =
            self.envelopes.iter().filter(filled).cloned().collect();
        // One pass has all points as they are: no cut makes a new point at its end.
        if parts.len() > 1 {
            for lane in &mut lanes {
                lane.envelope.arrange(&parts, holds(lane.target));
            }
        }
        lanes
    }
}

impl Project {
    /// The tempo and the time signature of a line in the song: its own, or
    /// those of the song (`tempo` and `signature`).
    pub fn line_time(
        &self,
        scene: usize,
        tempo: f64,
        signature: TimeSignature,
    ) -> (f64, TimeSignature) {
        let line = self.scenes().get(scene);
        (
            line.and_then(|s| s.tempo).unwrap_or(tempo),
            line.and_then(SceneModel::time_signature)
                .unwrap_or(signature),
        )
    }

    /// The length of a line in bars (see [`SceneModel::length_bars`]). `tempo`
    /// and `signature` are those of the song. A row without a scene has the
    /// length of an empty line.
    pub fn line_bars(&self, scene: usize, tempo: f64, signature: TimeSignature) -> u32 {
        let (tempo, signature) = self.line_time(scene, tempo, signature);
        let bar = f64::from(signature.ticks_per_bar());
        let lengths = (self.tracks().iter())
            .filter_map(|track| track.slots.get(scene)?.as_ref())
            .map(|slot| slot.clip.length_ticks(tempo) / bar);
        match self.scenes().get(scene) {
            Some(line) => line.length_bars(lengths),
            None => crate::session::EMPTY_LINE_BARS,
        }
    }

    /// The place of a line in the song when it starts at `start` ticks.
    /// `tempo` and `signature` are those of the song.
    pub fn line_place(
        &self,
        scene: usize,
        start: f64,
        tempo: f64,
        signature: TimeSignature,
    ) -> LinePlace {
        let bars = self.line_bars(scene, tempo, signature);
        let (tempo, signature) = self.line_time(scene, tempo, signature);
        let grid = LineGrid::new(bars, signature);
        LinePlace {
            start,
            length: grid.length,
            grid,
            repeats: (self.scenes().get(scene)).map_or(1, SceneModel::repeat_count),
            tempo,
        }
    }

    /// Tell if a line is a part of the song: it has a clip, or a length that
    /// the user set (a pause). A line without both is skipped.
    pub fn line_plays(&self, scene: usize) -> bool {
        let Some(line) = self.scenes().get(scene) else {
            return false;
        };
        let mut slots = (self.tracks().iter()).filter_map(|track| track.slots.get(scene));
        line.bars.is_some() || slots.any(Option::is_some)
    }
}

#[cfg(test)]
mod tests {
    use sounder_core::buffer::AudioBuffer;
    use sounder_core::time::TICKS_PER_QUARTER;

    use super::*;
    use crate::automation::{AutomationPoint, Envelope};
    use crate::clip::{ClipModel, ClipSource};
    use crate::midi::{MidiClip, Note};
    use crate::timeline::AudioTimelineClip;

    const BAR: f64 = 4.0 * TICKS_PER_QUARTER as f64;

    fn place(length: f64, repeats: u32) -> LinePlace {
        LinePlace {
            start: 2.0 * BAR,
            length,
            repeats,
            tempo: 120.0,
            grid: LineGrid {
                length,
                bar: BAR,
                beat: BAR / 4.0,
            },
        }
    }

    fn midi(length: f64, looped: bool) -> SlotModel {
        let clip = MidiClip::new(vec![Note::new(0.0, 480.0, 60, 100)], length, looped);
        SlotModel::new("riff", None, SlotClip::Midi(Arc::new(clip)))
    }

    /// An audio clip of `seconds` at 48 kHz: 120 BPM has 2 s in one bar.
    fn audio(seconds: f64, looped: bool) -> SlotModel {
        let frames = (seconds * 48_000.0) as usize;
        let clip = AudioTimelineClip::new(ClipModel {
            source: ClipSource::Memory(Arc::new(AudioBuffer::new(48_000, vec![vec![0.5; frames]]))),
            sample_rate: 48_000,
            params: ClipParams {
                looped,
                fade_out: 4_800,
                ..ClipParams::full(frames as u64, 0.0, 48_000.0)
            },
        });
        SlotModel::new("take", None, SlotClip::Audio(clip))
    }

    fn spans(slot: &SlotModel, place: &LinePlace) -> Vec<(f64, f64)> {
        let clips = slot.timeline_clips(place, &|_| false);
        clips
            .iter()
            .map(|c| (c.start() / BAR, c.length(120.0) / BAR))
            .collect()
    }

    #[test]
    fn a_used_name_gets_the_next_free_number() {
        let names = ["Verse", "verse 2", "Drop 7", "Scene 3"];
        let free = |name: &str| free_name(name, names.iter().copied());
        assert_eq!(free("Intro"), "Intro");
        assert_eq!(free("Verse"), "Verse 3");
        assert_eq!(free("Verse 2"), "Verse 3");
        assert_eq!(free("Drop"), "Drop");
        assert_eq!(free("Drop 7"), "Drop 8");
        assert_eq!(free("Scene 3"), "Scene 4");
        let big = "Take 4294967295";
        assert_eq!(free_name(big, [big].into_iter()), format!("{big} 2"));
    }

    #[test]
    fn a_loop_that_fits_gives_one_clip_and_each_other_clip_starts_again() {
        let four = place(4.0 * BAR, 2);
        assert_eq!(spans(&midi(2.0 * BAR, true), &four), [(2.0, 8.0)]);
        assert_eq!(spans(&audio(4.0, true), &four), [(2.0, 8.0)]);
        // 3 bars do not divide 4 bars: the line end cuts the second pass.
        assert_eq!(
            spans(&midi(3.0 * BAR, true), &four),
            [(2.0, 4.0), (6.0, 4.0)]
        );
        // A clip that plays one time starts again and keeps its length.
        assert_eq!(spans(&midi(BAR, false), &four), [(2.0, 1.0), (6.0, 1.0)]);
        assert_eq!(spans(&audio(2.0, false), &four), [(2.0, 1.0), (6.0, 1.0)]);
        // The end of the line cuts a longer clip.
        assert_eq!(spans(&midi(8.0 * BAR, false), &place(BAR, 1)), [(2.0, 1.0)]);
        assert_eq!(spans(&audio(6.0, false), &place(BAR, 1)), [(2.0, 1.0)]);
        // A loop with an intro part before its loop start begins with it in each pass.
        let mut intro = midi(2.0 * BAR, true);
        if let SlotClip::Midi(clip) = &mut intro.clip {
            *clip = Arc::new(clip.with_loop(BAR, 2.0 * BAR));
        }
        assert_eq!(spans(&intro, &four), [(2.0, 4.0), (6.0, 4.0)]);
    }

    #[test]
    fn a_cut_or_looped_audio_clip_ends_with_the_short_fade() {
        let short = ClipParams::default_fade(48_000.0);
        let fade = |slot: &SlotModel, length: f64| {
            let clips = slot.timeline_clips(&place(length, 1), &|_| false);
            let TimelineContent::Audio(audio) = &clips[0].content else {
                panic!("an audio clip");
            };
            audio.clip.params.fade_out
        };
        assert_eq!(fade(&audio(4.0, true), 2.0 * BAR), short);
        assert_eq!(fade(&audio(4.0, false), BAR), short, "cut");
        assert_eq!(fade(&audio(4.0, false), 2.0 * BAR), 4_800, "not cut");
    }

    #[test]
    fn the_clip_envelopes_repeat_with_the_loop() {
        let mut slot = midi(BAR, true);
        let mut lane = AutomationLane::new(AutomationTarget::Pan);
        lane.envelope = Envelope::new(vec![
            AutomationPoint::new(0.0, -1.0),
            AutomationPoint::new(BAR / 2.0, 1.0),
        ]);
        slot.envelopes = vec![lane, AutomationLane::new(AutomationTarget::Volume)];
        let one = slot.timeline_clips(&place(BAR, 1), &|_| false);
        assert_eq!(
            one[0].envelopes[..],
            slot.envelopes[..1],
            "one pass, no copy of an empty lane"
        );
        let clips = slot.timeline_clips(&place(2.0 * BAR, 2), &|_| false);
        assert_eq!(clips.len(), 1);
        for pass in 0..4 {
            for (tick, value) in [
                (0.0, -1.0),
                (BAR / 4.0, 0.0),
                (BAR / 2.0, 1.0),
                (BAR - 2.0, 1.0),
            ] {
                let at = f64::from(pass) * BAR + tick;
                let got = clips[0].envelopes[0].envelope.value_at(at, false);
                assert_eq!(got, Some(value), "pass {pass}, tick {tick}");
            }
        }
    }

    #[test]
    fn a_line_has_its_own_time_and_an_empty_line_is_skipped() {
        let mut project = Project::new();
        let track = project.add_midi_track("bass", None);
        project.add_scene("Intro");
        project.add_scene("Verse");
        project.add_scene("Pause");
        project
            .set_slot(track, 1, Some(midi(6.0 * 960.0, true)))
            .unwrap();
        let line = project.scene_mut(1).unwrap();
        line.tempo = Some(90.0);
        line.signature = Some((3, 4));
        line.repeats = 3;
        project.scene_mut(2).unwrap().bars = Some(2);
        let four = TimeSignature::default();
        let plays: Vec<bool> = (0..4).map(|scene| project.line_plays(scene)).collect();
        assert_eq!(plays, [false, true, true, false]);
        let place = project.line_place(1, 100.0, 120.0, four);
        assert_eq!(
            (place.length, place.repeats, place.tempo),
            (2.0 * 2_880.0, 3, 90.0)
        );
        assert_eq!(place.end(), 100.0 + 6.0 * 2_880.0);
        assert_eq!(project.line_place(2, 0.0, 120.0, four).length, 2.0 * BAR);
        assert_eq!(project.line_bars(9, 120.0, four), 4);
    }
}
