//! The groups of the cheat sheet and the order of their lines.
//!
//! The lines name functions of the tables in [`crate::gui::shortcuts`]. The tests check that
//! each function is here one time.

use crate::gui::shortcuts::{self, KeyCommand as Do, Shortcut as Key};

/// One function of a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Entry {
    /// A shortcut of the full window.
    Global(Key),
    /// A function of the views with a name.
    View(Do),
    /// A line of the views without a name: its label.
    Label(&'static str),
}

use Entry::{Global as G, Label as L, View as V};

/// A group of functions for one task.
#[derive(Debug)]
pub(super) struct Group {
    /// The heading.
    pub(super) name: &'static str,
    /// The place of the view in the tables that has this group first, or an empty text.
    place: &'static str,
    /// The functions in their order.
    pub(super) entries: &'static [Entry],
}

/// A line of the sheet with the texts of the tables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Line {
    /// The short label.
    pub(super) label: &'static str,
    /// The keys. A function with two keys has both.
    pub(super) keys: String,
    /// The long text.
    pub(super) text: &'static str,
}

const fn group(name: &'static str, place: &'static str, entries: &'static [Entry]) -> Group {
    Group {
        name,
        place,
        entries,
    }
}

/// The groups. The first ones are those that a user needs most.
pub(super) const GROUPS: &[Group] = &[
    group(
        "Play and record",
        "",
        &[
            G(Key::PlayStop),
            G(Key::JumpBack),
            G(Key::ToStart),
            G(Key::Record),
            G(Key::CaptureMidi),
            G(Key::AutomationWrite),
            G(Key::Metronome),
            G(Key::Loop),
            G(Key::LoopThis),
            G(Key::BackToArrangement),
            G(Key::Dim),
            G(Key::Mono),
            G(Key::Reference),
        ],
    ),
    group(
        "Edit",
        "",
        &[
            G(Key::Undo),
            G(Key::Redo),
            V(Do::Copy),
            V(Do::Cut),
            V(Do::Paste),
            V(Do::Duplicate),
            V(Do::Delete),
            V(Do::SelectAll),
            L("Clear the selection"),
            V(Do::Rename),
            G(Key::Again),
            G(Key::AgainNext),
        ],
    ),
    group(
        "Arrangement",
        "Arrangement",
        &[
            L("Split at the play head"),
            V(Do::Consolidate),
            L("Move by a grid step"),
            L("Stretch at the right edge"),
            L("Copy a clip"),
            L("Add to the selection"),
            L("Select a time range"),
            V(Do::DeleteTime),
            L("Insert a clip, silence"),
            V(Do::Warp),
            G(Key::NextClip),
            G(Key::PreviousClip),
            G(Key::AddLocator),
            G(Key::NextLocator),
            G(Key::PreviousLocator),
            V(Do::LoopSection),
            V(Do::CopySection),
            L("Scrub on the ruler"),
            G(Key::ZoomIn),
            G(Key::ZoomOut),
            G(Key::ZoomToSelection),
            G(Key::ZoomToFit),
            L("Zoom the timeline"),
            L("Height of all tracks"),
        ],
    ),
    group(
        "Session",
        "Session",
        &[
            V(Do::Launch),
            G(Key::StopAllClips),
            V(Do::RecordSlot),
            V(Do::NewClip),
            G(Key::AddScene),
            L("Move the selection"),
            L("Select more slots"),
            L("Select up to this slot"),
        ],
    ),
    group(
        "Notes in the clip editor",
        "Clip editor",
        &[
            V(Do::OpenClip),
            L("Draw a note"),
            L("Draw mode"),
            L("Select in a box"),
            L("Move up or down"),
            V(Do::OctaveUp),
            V(Do::OctaveDown),
            L("Move in time"),
            L("Shorter, longer"),
            L("Next, previous note"),
            V(Do::Quantize),
            V(Do::QuantizeSettings),
            V(Do::SplitNotes),
            V(Do::MuteNotes),
            L("Velocity of the notes"),
            L("Change the velocity"),
            V(Do::LoopNotes),
            L("Step input"),
            L("Zoom time, rows"),
        ],
    ),
    group(
        "Tracks and mixer",
        "Mixer",
        &[
            G(Key::AddInstrument),
            G(Key::AddAudioTrack),
            G(Key::AddSynthTrack),
            G(Key::AddReturn),
            L("Solo only this track"),
            L("Select a channel"),
            L("Volume, 1 dB"),
            L("Width of the strips"),
        ],
    ),
    group(
        "Devices and knobs",
        "Device panel",
        &[
            V(Do::ResetControl),
            L("Fine steps, only marks"),
            L("Depth of the modulation"),
            V(Do::PanelSwitch),
            V(Do::AddPoint),
            V(Do::AddStep),
            V(Do::GroupDevice),
        ],
    ),
    group(
        "Automation",
        "",
        &[
            G(Key::AddAutomation),
            L("Select points"),
            L("Bend the line"),
            V(Do::RemovePoint),
        ],
    ),
    group(
        "Project",
        "",
        &[
            G(Key::Save),
            G(Key::SaveAs),
            G(Key::Open),
            G(Key::New),
            G(Key::LoadFiles),
            G(Key::Export),
        ],
    ),
    group(
        "Browser",
        "",
        &[
            G(Key::Browser),
            G(Key::Search),
            L("Next, previous sound"),
            L("Next sound not heard yet"),
            V(Do::PreviewItem),
            V(Do::UseItem),
            V(Do::AddCandidate),
            V(Do::RemoveCandidate),
            L("Compare the candidates"),
        ],
    ),
    group(
        "Views and windows",
        "Global",
        &[
            G(Key::NextView),
            G(Key::NextDetailTab),
            G(Key::DetailArea),
            G(Key::ClipEditor),
            G(Key::ClipSettings),
            G(Key::DevicesTab),
            G(Key::NextTab),
            G(Key::PreviousTab),
            G(Key::Tab(1)),
            G(Key::Tab(2)),
            G(Key::Tab(3)),
            G(Key::Tab(4)),
            G(Key::Tab(9)),
            G(Key::CloseTab),
            G(Key::Palette),
            G(Key::Settings),
            G(Key::History),
            G(Key::Mappings),
            G(Key::AgentPanel),
            G(Key::InfoView),
            G(Key::Help),
            G(Key::FullScreen),
            G(Key::InterfaceLarger),
            G(Key::InterfaceSmaller),
            G(Key::InterfaceReset),
        ],
    ),
    group(
        "Computer keyboard piano",
        "",
        &[
            G(Key::KeyboardPiano),
            G(Key::KeysInScale),
            L("Play the notes"),
            L("Octave down, up"),
            L("Velocity down, up"),
        ],
    ),
    group(
        "Notes of the project",
        "",
        &[
            G(Key::ParkNote),
            G(Key::Notes),
            V(Do::NoteDone),
            V(Do::EditNote),
        ],
    ),
];

impl Group {
    /// Tell if this is the group of the view at `place`.
    pub(super) fn is_for(&self, place: &str) -> bool {
        !self.place.is_empty() && self.place == place
    }

    /// Give the lines with the texts of the tables.
    pub(super) fn lines(&self) -> impl Iterator<Item = Line> + '_ {
        self.entries.iter().filter_map(|entry| entry.line())
    }
}

impl Entry {
    /// Give the line of the function, or `None` if the tables do not have it.
    pub(super) fn line(self) -> Option<Line> {
        if let Self::Global(action) = self {
            let mut bindings = shortcuts::listed().filter(|binding| binding.action == action);
            let first = bindings.next()?;
            let mut keys = first.keys.to_owned();
            for binding in bindings {
                keys = format!("{keys}, {}", binding.keys);
            }
            return Some(Line {
                label: first.label,
                keys,
                text: first.text,
            });
        }
        let line = shortcuts::local().find(|line| match self {
            Self::View(command) => line.command == Some(command),
            Self::Label(label) => line.command.is_none() && line.label == label,
            Self::Global(_) => false,
        })?;
        Some(Line {
            label: line.label,
            keys: line.keys.to_owned(),
            text: line.text,
        })
    }
}
