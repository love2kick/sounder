//! Session view data: scenes, clip slots, launch modes and launch quantization.
//!
//! The Session view is a grid: the tracks are the columns, the scenes are the
//! rows. Each cell is a clip slot. A slot can hold a clip that the user
//! launches and stops in real time.
//!
//! A clip and a scene can have a follow action: after a time, the next clip or
//! scene starts by itself (see [`FollowAction`]).

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sounder_core::time::{TICKS_PER_QUARTER, TempoTimeline, TimeSignature};

use crate::automation::AutomationLane;
use crate::line_repeat::LineRepeat;
use crate::midi::MidiClip;
use crate::timeline::AudioTimelineClip;

/// The grid for clip launches and clip stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Quantization {
    /// Launch at once.
    None,
    /// The next sixteenth note.
    Sixteenth,
    /// The next eighth note.
    Eighth,
    /// The next quarter note.
    Quarter,
    /// The next bar.
    #[default]
    Bar,
    /// The next start of a group of two bars.
    TwoBars,
    /// The next start of a group of four bars.
    FourBars,
}

impl Quantization {
    /// All values, in the order of the menu.
    pub const ALL: [Self; 7] = [
        Self::None,
        Self::Sixteenth,
        Self::Eighth,
        Self::Quarter,
        Self::Bar,
        Self::TwoBars,
        Self::FourBars,
    ];

    /// Give the grid step in ticks, or `None` for no quantization.
    pub fn ticks(self, signature: TimeSignature) -> Option<f64> {
        let quarter = f64::from(TICKS_PER_QUARTER);
        let bar = f64::from(signature.ticks_per_bar());
        match self {
            Self::None => None,
            Self::Sixteenth => Some(quarter / 4.0),
            Self::Eighth => Some(quarter / 2.0),
            Self::Quarter => Some(quarter),
            Self::Bar => Some(bar),
            Self::TwoBars => Some(bar * 2.0),
            Self::FourBars => Some(bar * 4.0),
        }
    }

    /// Give the grid line nearest to `tick`, or `tick` for no grid.
    ///
    /// The grid follows the time signature changes of `timeline`: it counts
    /// from the bar line where the time signature at `tick` starts. The next
    /// change is a grid line too (a bar line), and no line goes past it.
    pub fn snap(self, timeline: &TempoTimeline, tick: f64) -> f64 {
        let state = timeline.state_at(tick.max(0.0));
        let Some(step) = self.ticks(state.signature) else {
            return tick;
        };
        let line = state.bar_origin + ((tick - state.bar_origin) / step).round() * step;
        let next = timeline
            .changes()
            .iter()
            .find(|c| c.tick > tick)
            .map(|c| c.tick);
        let line = match next {
            Some(next) if line > next || next - tick < (tick - line).abs() => next,
            _ => line,
        };
        line.max(0.0)
    }

    /// The short name: `none`, `1/16`, `1/8`, `1/4`, `1`, `2`, `4`.
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Sixteenth => "1/16",
            Self::Eighth => "1/8",
            Self::Quarter => "1/4",
            Self::Bar => "1",
            Self::TwoBars => "2",
            Self::FourBars => "4",
        }
    }

    /// Read a short name (see [`Quantization::label`]). `1 bar`, `2 bars` and `4 bars` also work.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text
            .trim()
            .trim_end_matches(" bars")
            .trim_end_matches(" bar");
        Self::ALL.into_iter().find(|q| q.label() == text)
    }
}

impl fmt::Display for Quantization {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => write!(f, "None"),
            Self::Bar => write!(f, "1 bar"),
            Self::TwoBars => write!(f, "2 bars"),
            Self::FourBars => write!(f, "4 bars"),
            other => write!(f, "{}", other.label()),
        }
    }
}

/// What a press and a release of a clip slot do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum LaunchMode {
    /// A press launches the clip. A second press launches it again from the start.
    #[default]
    Trigger,
    /// A press launches the clip. The release stops it.
    Gate,
    /// A press launches the clip. The next press stops it.
    Toggle,
    /// While the slot is pressed, the clip launches again at each grid step. The release stops it.
    Repeat,
}

impl LaunchMode {
    /// All values, in the order of the menu.
    pub const ALL: [Self; 4] = [Self::Trigger, Self::Gate, Self::Toggle, Self::Repeat];

    /// The lower-case name.
    pub fn label(self) -> &'static str {
        match self {
            Self::Trigger => "trigger",
            Self::Gate => "gate",
            Self::Toggle => "toggle",
            Self::Repeat => "repeat",
        }
    }

    /// Read a lower-case name (see [`LaunchMode::label`]).
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.label() == text)
    }
}

/// What a follow action does after its time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum FollowKind {
    /// Nothing: the clip or the scene plays on.
    #[default]
    None,
    /// Stop the clip, or all clips for a scene.
    Stop,
    /// Launch the same clip or scene again from its start.
    Again,
    /// Launch the clip or scene above. The top one goes to the bottom one.
    Previous,
    /// Launch the clip or scene below. The bottom one goes to the top one.
    Next,
    /// Launch the top clip or scene.
    First,
    /// Launch the bottom clip or scene.
    Last,
    /// Launch a random clip or scene. It can be the same one.
    Any,
    /// Launch a random clip or scene that is not the same one.
    Other,
}

impl FollowKind {
    /// All values, in the order of the menu.
    pub const ALL: [Self; 9] = [
        Self::None,
        Self::Stop,
        Self::Again,
        Self::Previous,
        Self::Next,
        Self::First,
        Self::Last,
        Self::Any,
        Self::Other,
    ];

    /// The lower-case name.
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Stop => "stop",
            Self::Again => "again",
            Self::Previous => "previous",
            Self::Next => "next",
            Self::First => "first",
            Self::Last => "last",
            Self::Any => "any",
            Self::Other => "other",
        }
    }

    /// Read a lower-case name (see [`FollowKind::label`]).
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.label() == text)
    }

    /// Give the index of the target in a group of `count` neighbors, or `None`
    /// for no launch. `current` is the index of the clip or scene that plays,
    /// `random` is a value in `0.0..1.0`.
    ///
    /// [`FollowKind::Stop`] and [`FollowKind::None`] give `None`.
    pub fn target(self, current: usize, count: usize, random: f32) -> Option<usize> {
        if count == 0 || current >= count {
            return None;
        }
        let pick = |n: usize| ((random * n as f32) as usize).min(n - 1);
        match self {
            Self::None | Self::Stop => None,
            Self::Again => Some(current),
            Self::Previous => Some(if current == 0 { count - 1 } else { current - 1 }),
            Self::Next => Some((current + 1) % count),
            Self::First => Some(0),
            Self::Last => Some(count - 1),
            Self::Any => Some(pick(count)),
            Self::Other if count == 1 => Some(current),
            Self::Other => {
                let other = pick(count - 1);
                Some(if other >= current { other + 1 } else { other })
            }
        }
    }
}

/// A follow action: after a time, action A or action B acts.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FollowAction {
    /// The first action.
    pub a: FollowKind,
    /// The second action.
    pub b: FollowKind,
    /// The chance of action A, from 0 to 1. Action B has the rest.
    pub chance_a: f32,
    /// The time from the launch in ticks. Not used if `linked` is on.
    pub time: f64,
    /// Tells if the time is the length of the clip. For a scene, the time is
    /// the length of the longest clip of the scene.
    pub linked: bool,
}

impl Default for FollowAction {
    fn default() -> Self {
        Self {
            a: FollowKind::Next,
            b: FollowKind::None,
            chance_a: 1.0,
            time: f64::from(TimeSignature::default().ticks_per_bar()),
            linked: false,
        }
    }
}

impl FollowAction {
    /// Give the action for a random value in `0.0..1.0`: A below the chance of A, else B.
    pub fn choose(&self, random: f32) -> FollowKind {
        if random < self.chance_a {
            self.a
        } else {
            self.b
        }
    }
}

/// The launch settings of a clip slot, in addition to the launch mode.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipLaunch {
    /// The launch grid of this clip, or `None` for the global launch grid.
    /// A scene launch always uses the global launch grid.
    pub quantization: Option<Quantization>,
    /// Tells if the clip starts at the play position of the clip that it
    /// replaces on the track, not at its own start.
    pub legato: bool,
    /// How much the launch velocity changes the clip volume, from 0 (not at
    /// all) to 1 (velocity 0 is silence).
    pub velocity: f32,
    /// The follow action, or `None`.
    pub follow: Option<FollowAction>,
}

impl ClipLaunch {
    /// Give the clip gain for a launch velocity from 1 to 127.
    pub fn velocity_gain(&self, velocity: u8) -> f32 {
        let amount = self.velocity.clamp(0.0, 1.0);
        1.0 - amount * (1.0 - f32::from(velocity.min(127)) / 127.0)
    }
}

/// The state of a clip slot for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SlotState {
    /// The slot has no clip.
    Empty,
    /// The clip does not play.
    Stopped,
    /// The clip starts at the next grid step.
    Queued,
    /// The clip plays.
    Playing,
    /// The clip plays and stops at the next grid step.
    Stopping,
    /// The slot records MIDI notes.
    Recording,
}

/// The content of a clip slot: an audio clip or a MIDI clip.
#[derive(Debug, Clone)]
pub enum SlotClip {
    /// An audio clip with its warp settings. Its `clip.params.start` is not
    /// used: a launch sets the start.
    Audio(AudioTimelineClip),
    /// A MIDI clip.
    Midi(Arc<MidiClip>),
}

impl SlotClip {
    /// Tell if the content repeats until a stop.
    pub fn looped(&self) -> bool {
        match self {
            Self::Audio(clip) => clip.clip.params.looped,
            Self::Midi(clip) => clip.looped,
        }
    }

    /// Set if the content repeats until a stop.
    pub fn set_looped(&mut self, looped: bool) {
        match self {
            Self::Audio(clip) => clip.clip.params.looped = looped,
            Self::Midi(clip) => Arc::make_mut(clip).looped = looped,
        }
    }

    /// The audio clip, or `None` for a MIDI clip.
    pub fn audio(&self) -> Option<&AudioTimelineClip> {
        match self {
            Self::Audio(clip) => Some(clip),
            Self::Midi(_) => None,
        }
    }

    /// The MIDI clip, or `None` for an audio clip.
    pub fn midi(&self) -> Option<&Arc<MidiClip>> {
        match self {
            Self::Audio(_) => None,
            Self::Midi(clip) => Some(clip),
        }
    }
}

/// A clip in a clip slot.
#[derive(Debug, Clone)]
pub struct SlotModel {
    /// The name for people.
    pub name: String,
    /// The source audio file, or `None`.
    pub file: Option<PathBuf>,
    /// The clip. If it is looped, the content repeats until a stop.
    pub clip: SlotClip,
    /// What a press and a release do.
    pub mode: LaunchMode,
    /// The clip envelopes. The point positions are ticks from the clip launch.
    /// While the clip plays, they replace the arrangement automation of the track.
    pub envelopes: Vec<AutomationLane>,
    /// The launch grid, legato, velocity and follow action.
    pub launch: ClipLaunch,
    /// The repeats of the clip on the grid of its line. With `None`, the clip plays one time or in
    /// a loop of its own length. See [`SlotModel::repeat`].
    pub line: Option<LineRepeat>,
    /// The color index of the clip, or `None` for the color of the track.
    pub color: Option<u8>,
}

impl SlotModel {
    /// Make a slot with a new clip and no clip envelopes. A new clip has the
    /// launch mode [`LaunchMode::Toggle`]: a second press stops it.
    pub fn new(name: impl Into<String>, file: Option<PathBuf>, clip: SlotClip) -> Self {
        Self {
            name: name.into(),
            file,
            clip,
            mode: LaunchMode::Toggle,
            envelopes: Vec::new(),
            launch: ClipLaunch::default(),
            line: None,
            color: None,
        }
    }
}

/// A row of the Session view.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneModel {
    /// The name for people.
    pub name: String,
    /// The color index, or `None` for no color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<u8>,
    /// The tempo in BPM that a launch of the scene sets, or `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tempo: Option<f64>,
    /// The time signature (numerator, denominator) that a launch of the scene sets, or `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<(u8, u8)>,
    /// The follow action, or `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follow: Option<FollowAction>,
    /// The length in bars that the user set, or `None`: the length of the
    /// longest clip. See [`SceneModel::fixed_bars`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bars: Option<u32>,
    /// How many times the line plays in the song. See [`SceneModel::repeat_count`].
    #[serde(default = "one_repeat", skip_serializing_if = "is_one_repeat")]
    pub repeats: u32,
}

/// The repeats of a scene of an older file.
fn one_repeat() -> u32 {
    1
}

/// Tell if the repeats have the default value, which the file does not keep.
#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde gives a reference")]
fn is_one_repeat(repeats: &u32) -> bool {
    *repeats == 1
}

/// The most repeats of a line that the user can set.
pub const MAX_LINE_REPEATS: u32 = 32;

/// The longest length of a line that the user can set, in bars.
pub const MAX_LINE_BARS: u32 = 128;

/// The length in bars of a line without a clip.
pub const EMPTY_LINE_BARS: u32 = 4;

/// The part of a bar that a clip can be longer than whole bars and still
/// counts as whole bars: the end of a recorded sample is rarely exact.
const BAR_TOLERANCE: f64 = 0.02;

impl SceneModel {
    /// Make a scene with a name and no settings.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            color: None,
            tempo: None,
            signature: None,
            follow: None,
            bars: None,
            repeats: 1,
        }
    }

    /// How many times the line plays in the song: when the lines play in
    /// order, and in the arrangement that they make. A launch of the line
    /// repeats it until a stop. A value out of the limits (an edited file)
    /// goes to the limit.
    pub fn repeat_count(&self) -> u32 {
        self.repeats.clamp(1, MAX_LINE_REPEATS)
    }

    /// The length in bars that the user set, or `None`. A value out of the
    /// limits (an edited file) goes to the limit.
    pub fn fixed_bars(&self) -> Option<u32> {
        self.bars.map(|bars| bars.clamp(1, MAX_LINE_BARS))
    }

    /// The length of the line in bars. `clips` are the lengths of its clips in bars.
    ///
    /// The value of the user counts, also if a clip is longer: the clip plays
    /// its full length. Without a value it is the longest clip in whole bars,
    /// or [`EMPTY_LINE_BARS`] without a clip.
    pub fn length_bars(&self, clips: impl Iterator<Item = f64>) -> u32 {
        self.fixed_bars().unwrap_or_else(|| {
            let longest = clips.fold(0.0, f64::max);
            if longest > 0.0 {
                ((longest - BAR_TOLERANCE).ceil() as u32).clamp(1, MAX_LINE_BARS)
            } else {
                EMPTY_LINE_BARS
            }
        })
    }

    /// The time signature that a launch sets, or `None`. An incorrect value gives `None`.
    pub fn time_signature(&self) -> Option<TimeSignature> {
        self.signature.and_then(|(n, d)| TimeSignature::new(n, d))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_as_long_as_its_longest_clip_or_the_value_of_the_user() {
        let mut line = SceneModel::new("Verse");
        let bars = |line: &SceneModel, clips: &[f64]| line.length_bars(clips.iter().copied());
        assert_eq!(bars(&line, &[]), EMPTY_LINE_BARS);
        assert_eq!(bars(&line, &[1.0, 4.0, 2.0]), 4);
        assert_eq!(bars(&line, &[0.3]), 1, "a short sample");
        assert_eq!(bars(&line, &[2.01]), 2, "the end of a sample is not exact");
        assert_eq!(bars(&line, &[2.5]), 3);
        assert_eq!(bars(&line, &[900.0]), MAX_LINE_BARS);
        line.bars = Some(8);
        assert_eq!(bars(&line, &[4.0]), 8);
        assert_eq!(bars(&line, &[16.0]), 8, "a longer clip changes nothing");
        line.bars = Some(0);
        assert_eq!(bars(&line, &[]), 1);
    }

    #[test]
    fn snap_follows_time_signature_changes() {
        let three_four = TimeSignature::new(3, 4).unwrap();
        // 4/4 for one bar, then 3/4 from tick 3840.
        let map = TempoTimeline::new(
            48_000.0,
            120.0,
            TimeSignature::default(),
            &[],
            &[(3_840.0, three_four)],
        );
        // 3/4 bars are 2880 ticks: lines at 3840, 6720, 9600.
        assert_eq!(Quantization::Bar.snap(&map, 6_500.0), 6_720.0);
        assert_eq!(Quantization::Bar.snap(&map, 9_000.0), 9_600.0);
        // Before the change, a line after it moves back to the change.
        assert_eq!(Quantization::FourBars.snap(&map, 3_000.0), 3_840.0);
        assert_eq!(Quantization::Quarter.snap(&map, 4_400.0), 4_800.0);
        assert_eq!(Quantization::None.snap(&map, 4_100.5), 4_100.5);
    }

    #[test]
    fn quantization_steps_in_four_four() {
        let sig = TimeSignature::default();
        let steps: Vec<Option<f64>> = Quantization::ALL.iter().map(|q| q.ticks(sig)).collect();
        assert_eq!(
            steps,
            [
                None,
                Some(240.0),
                Some(480.0),
                Some(960.0),
                Some(3_840.0),
                Some(7_680.0),
                Some(15_360.0)
            ]
        );
    }

    #[test]
    fn bar_quantization_follows_time_signature() {
        let six_eight = TimeSignature::new(6, 8).unwrap();
        assert_eq!(Quantization::Bar.ticks(six_eight), Some(2_880.0));
    }

    #[test]
    fn quantization_labels_round_trip() {
        for q in Quantization::ALL {
            assert_eq!(Quantization::parse(q.label()), Some(q));
        }
        assert_eq!(Quantization::parse("2 bars"), Some(Quantization::TwoBars));
        assert_eq!(Quantization::parse("1 bar"), Some(Quantization::Bar));
        assert_eq!(Quantization::parse("3"), None);
    }

    #[test]
    fn follow_targets_wrap_in_group() {
        assert_eq!(FollowKind::Next.target(2, 3, 0.0), Some(0));
        assert_eq!(FollowKind::Next.target(0, 3, 0.0), Some(1));
        assert_eq!(FollowKind::Previous.target(0, 3, 0.0), Some(2));
        assert_eq!(FollowKind::First.target(2, 3, 0.0), Some(0));
        assert_eq!(FollowKind::Last.target(0, 3, 0.0), Some(2));
        assert_eq!(FollowKind::Again.target(1, 3, 0.9), Some(1));
        assert_eq!(FollowKind::Stop.target(1, 3, 0.0), None);
        assert_eq!(FollowKind::None.target(1, 3, 0.0), None);
        assert_eq!(FollowKind::Next.target(0, 0, 0.0), None);
    }

    #[test]
    fn random_follow_targets_cover_the_group() {
        let any: Vec<_> = [0.0, 0.34, 0.67, 0.999]
            .iter()
            .map(|&r| FollowKind::Any.target(1, 3, r))
            .collect();
        assert_eq!(any, [Some(0), Some(1), Some(2), Some(2)]);
        // "Other" never gives the current index, if another exists.
        for r in [0.0, 0.49, 0.5, 0.999] {
            assert_ne!(FollowKind::Other.target(1, 3, r), Some(1));
        }
        assert_eq!(FollowKind::Other.target(0, 3, 0.0), Some(1));
        assert_eq!(FollowKind::Other.target(0, 1, 0.5), Some(0));
    }

    #[test]
    fn follow_chance_selects_a_or_b() {
        let follow = FollowAction {
            a: FollowKind::Next,
            b: FollowKind::Stop,
            chance_a: 0.25,
            ..FollowAction::default()
        };
        assert_eq!(follow.choose(0.1), FollowKind::Next);
        assert_eq!(follow.choose(0.3), FollowKind::Stop);
    }

    #[test]
    fn velocity_gain_follows_amount() {
        let none = ClipLaunch::default();
        assert_eq!(none.velocity_gain(1), 1.0);
        let full = ClipLaunch {
            velocity: 1.0,
            ..ClipLaunch::default()
        };
        assert_eq!(full.velocity_gain(127), 1.0);
        assert!((full.velocity_gain(64) - 64.0 / 127.0).abs() < 1e-6);
        let half = ClipLaunch {
            velocity: 0.5,
            ..ClipLaunch::default()
        };
        assert!((half.velocity_gain(0) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn scene_signature_must_be_correct() {
        let mut scene = SceneModel::new("a");
        assert_eq!(scene.time_signature(), None);
        scene.signature = Some((3, 4));
        assert_eq!(scene.time_signature(), TimeSignature::new(3, 4));
        scene.signature = Some((3, 5));
        assert_eq!(scene.time_signature(), None);
    }

    #[test]
    fn follow_kind_labels_round_trip() {
        for kind in FollowKind::ALL {
            assert_eq!(FollowKind::parse(kind.label()), Some(kind));
        }
    }

    #[test]
    fn launch_mode_labels_round_trip() {
        for mode in LaunchMode::ALL {
            assert_eq!(LaunchMode::parse(mode.label()), Some(mode));
        }
        assert_eq!(LaunchMode::parse("hold"), None);
    }
}
