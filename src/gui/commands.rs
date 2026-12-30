//! The table of commands for the command palette and the Help window.
//!
//! One list holds the global shortcuts, the commands of the selected clip,
//! track and device, the commands of the clip editor and the console
//! commands. The palette filters the list with the words that the user types.

use sounder_engine::{ChannelTarget, DeviceId, EngineSettings, InstrumentKind, TrackId};
use sounder_model::{ClipId, TimelineClip};

use super::actions::{
    Action, AskNameAction, BrowserAction, ClipAction, DeviceAction, DialogAction, EditAction,
    InstrumentAction, MidiClipAction, RackAction, RoutingAction, ShowAction, SlotAction,
    TrackAction, WindowAction,
};
use super::clip_editor::EditorCommand;
use super::shortcuts::{self, KeyCommand, Shortcut, keys_of};
use super::sound_chooser::SoundGoal;
use crate::browser::sort::SortOrder;
use crate::controller::{ClipRef, Controller, RenderMode};
use crate::settings::ViewTab;

/// What a command does when the user runs it.
#[derive(Debug, Clone, PartialEq)]
pub enum Run {
    /// The action of a global shortcut.
    Shortcut(Shortcut),
    /// An action for the controller.
    Action(Action),
    /// A command of the clip editor. The "Clip" tab opens.
    Editor(EditorCommand),
    /// A console command: the palette asks for its arguments.
    Console(&'static str),
}

/// One command of the palette.
#[derive(Debug, Clone, PartialEq)]
pub struct Command {
    /// The group for people, for example "Clip" or "Console · Transport".
    pub group: String,
    /// The name for people, for example "Consolidate".
    pub name: String,
    /// The keys for people, or an empty text.
    pub keys: &'static str,
    /// What the command does.
    pub run: Run,
}

impl Command {
    fn new(group: &str, name: impl Into<String>, keys: &'static str, run: Run) -> Self {
        Self {
            group: group.to_owned(),
            name: name.into(),
            keys,
            run,
        }
    }
}

/// The selected objects of the window: the targets of the context commands.
#[derive(Debug, Clone, Copy, Default)]
pub struct Selection {
    /// The clip in the clip editor.
    pub clip: Option<ClipRef>,
    /// The selected clip on the timeline.
    pub timeline_clip: Option<ClipId>,
    /// The selected track.
    pub track: Option<TrackId>,
    /// The selected device and its channel.
    pub device: Option<(ChannelTarget, DeviceId)>,
}

/// Give all commands: the commands of the selection first, then the editor
/// commands, the global shortcuts and the console commands.
pub fn all(controller: &Controller, selection: Selection) -> Vec<Command> {
    let mut list = Vec::new();
    clip_commands(controller, selection, &mut list);
    track_commands(controller, selection.track, &mut list);
    device_commands(selection.device, &mut list);
    list.push(Command::new(
        "Project",
        "Freeze all MIDI tracks",
        "",
        Run::Action(Action::Track(TrackAction::FreezeAllMidi)),
    ));
    list.push(Command::new(
        "Browser",
        "Clear the heard marks",
        "",
        Run::Action(Action::Window(WindowAction::Browser(
            BrowserAction::ClearHeardMarks,
        ))),
    ));
    for order in SortOrder::ALL {
        let name = format!("Sort the browser: {}", order.label());
        let run = Run::Action(Action::Window(WindowAction::Browser(BrowserAction::Sort(
            order,
        ))));
        list.push(Command::new("Browser", name, "", run));
    }
    list.push(Command::new(
        "Browser",
        "Reset the use counts",
        "",
        Run::Action(Action::Window(WindowAction::Browser(
            BrowserAction::ResetUses,
        ))),
    ));
    list.extend(global_commands());
    list.extend(console_commands());
    list
}

/// Add the commands of the clip in the editor and of the selected timeline clip.
fn clip_commands(controller: &Controller, selection: Selection, list: &mut Vec<Command>) {
    let project = controller.project();
    let clip = selection
        .clip
        .or(selection.timeline_clip.map(ClipRef::Timeline));
    if let Some(clip) = clip {
        open_commands(clip, list);
    }
    if let Some(clip) = clip
        && controller.midi_clip(clip).is_some()
    {
        midi_clip_commands(clip, list);
    }
    if let Some(ClipRef::Slot(track, scene)) = selection.clip {
        slot_commands(track, scene, list);
    }
    let timeline = selection.timeline_clip.or(match selection.clip {
        Some(ClipRef::Timeline(id)) => Some(id),
        _ => None,
    });
    if let Some(id) = timeline
        && let Some((track, model)) = project.clip(id)
    {
        timeline_commands(id, track, model, controller.settings(), list);
    }
}

/// Add the commands that open `clip` in an editor.
fn open_commands(clip: ClipRef, list: &mut Vec<Command>) {
    list.push(Command::new(
        "Clip",
        "Open the clip in the editor",
        "",
        Run::Action(Action::Window(WindowAction::Show(ShowAction::Editor(clip)))),
    ));
    list.push(Command::new(
        "Clip",
        "Open the clip editor as a tab",
        "",
        Run::Action(Action::Window(WindowAction::Show(ShowAction::Tab(
            super::tabs::clip_tab(clip),
        )))),
    ));
}

/// Add the commands of the MIDI clip `clip`, for the note editor too.
fn midi_clip_commands(clip: ClipRef, list: &mut Vec<Command>) {
    let editor = [
        (
            "Quantize",
            keys_of(KeyCommand::Quantize),
            EditorCommand::Quantize,
        ),
        (
            "Quantize settings",
            keys_of(KeyCommand::QuantizeSettings),
            EditorCommand::QuantizeSettings,
        ),
        (
            "Step input on or off",
            "Ctrl+Shift+E",
            EditorCommand::StepInput,
        ),
        ("Draw mode on or off", "B", EditorCommand::Draw),
        ("Generate notes…", "", EditorCommand::Generate),
    ];
    for (name, keys, command) in editor {
        list.push(Command::new(
            "Clip editor",
            name,
            keys,
            Run::Editor(command),
        ));
    }
    list.extend([
        Command::new(
            "Clip",
            "Export MIDI…",
            "",
            Run::Action(Action::Window(WindowAction::Dialog(
                DialogAction::MidiExport(clip),
            ))),
        ),
        Command::new(
            "Clip",
            "Crop to the loop",
            "",
            Run::Action(Action::MidiClip(MidiClipAction::Crop(clip))),
        ),
        Command::new(
            "Clip",
            "Duplicate the loop",
            "",
            Run::Action(Action::MidiClip(MidiClipAction::DuplicateLoop(clip))),
        ),
    ]);
}

/// Add the commands of the clip in the slot of `track` and `scene`.
fn slot_commands(track: TrackId, scene: usize, list: &mut Vec<Command>) {
    list.extend([
        Command::new(
            "Clip",
            "Put on the timeline",
            "",
            Run::Action(Action::Slot(SlotAction::PutOnTimeline(track, scene))),
        ),
        Command::new(
            "Clip",
            "Duplicate the slot clip",
            keys_of(KeyCommand::Duplicate),
            Run::Action(Action::Slot(SlotAction::Duplicate(track, scene))),
        ),
        Command::new(
            "Clip",
            "Delete the slot clip",
            keys_of(KeyCommand::Delete),
            Run::Action(Action::Slot(SlotAction::Clear(track, scene))),
        ),
    ]);
}

/// Add the commands of the timeline clip `id` (`model`) of `track`.
fn timeline_commands(
    id: ClipId,
    track: TrackId,
    model: &TimelineClip,
    settings: &EngineSettings,
    list: &mut Vec<Command>,
) {
    list.extend([
        Command::new(
            "Clip",
            "Consolidate",
            keys_of(KeyCommand::Consolidate),
            Run::Action(Action::Edit(EditAction::Consolidate(
                track,
                model.start(),
                model.end(settings.tempo),
            ))),
        ),
        Command::new(
            "Clip",
            "Split at the play position",
            "Ctrl+E",
            Run::Action(Action::Clip(ClipAction::Split(id, settings.position))),
        ),
        Command::new(
            "Clip",
            "Duplicate the clip",
            keys_of(KeyCommand::Duplicate),
            Run::Action(Action::Clip(ClipAction::Duplicate(id))),
        ),
        Command::new(
            "Clip",
            "Delete the clip",
            keys_of(KeyCommand::Delete),
            Run::Action(Action::Clip(ClipAction::Delete(id))),
        ),
    ]);
    if let sounder_model::TimelineContent::Audio(audio) = &model.content {
        audio_commands(id, audio.warp.is_none(), list);
    }
}

/// Add the commands of the audio clip `id` of the timeline. `on` tells if the warp
/// switch turns the warp on.
fn audio_commands(id: ClipId, on: bool, list: &mut Vec<Command>) {
    let quarter = f64::from(sounder_core::time::TICKS_PER_QUARTER);
    list.extend([
        Command::new(
            "Clip",
            if on { "Warp on" } else { "Warp off" },
            keys_of(KeyCommand::Warp),
            Run::Action(super::audio_panel::warp_action(ClipRef::Timeline(id), on)),
        ),
        Command::new(
            "Clip",
            "Open the clip settings in the Clip tab",
            keys_of(Shortcut::ClipSettings.into()),
            Run::Action(Action::Window(WindowAction::Show(ShowAction::Editor(
                ClipRef::Timeline(id),
            )))),
        ),
        Command::new(
            "Clip",
            "Quantize audio to 1/16",
            "",
            Run::Action(Action::Edit(EditAction::QuantizeAudio(
                id,
                quarter / 4.0,
                1.0,
            ))),
        ),
    ]);
}

/// Add the commands of the selected track.
fn track_commands(controller: &Controller, track: Option<TrackId>, list: &mut Vec<Command>) {
    let Some(model) = track.and_then(|id| controller.project().track(id)) else {
        return;
    };
    let id = model.id;
    list.extend([
        Command::new(
            "Track",
            format!("Arm {}", model.name),
            "",
            Run::Action(Action::Track(TrackAction::Arm(id, !model.armed))),
        ),
        Command::new(
            "Track",
            "Rename the track…",
            "",
            Run::Action(Action::Window(WindowAction::AskName(AskNameAction::Track(
                id,
            )))),
        ),
        Command::new(
            "Track",
            "Open the devices as a tab",
            "",
            Run::Action(Action::Window(WindowAction::Show(ShowAction::Tab(
                ViewTab::Devices(ChannelTarget::Track(id)),
            )))),
        ),
        Command::new(
            "Track",
            "Duplicate the track",
            "",
            Run::Action(Action::Track(TrackAction::Duplicate(id))),
        ),
        Command::new(
            "Track",
            "Delete the track",
            keys_of(KeyCommand::Delete),
            Run::Action(Action::Track(TrackAction::Remove(id))),
        ),
    ]);
    if model.is_midi() {
        list.push(Command::new(
            "Track",
            "Replace the instrument of the selected track…",
            "",
            Run::Action(Action::Window(WindowAction::Show(ShowAction::ChooseSound(
                SoundGoal::Replace(id),
            )))),
        ));
    }
    if controller.is_frozen(id) {
        list.push(Command::new(
            "Track",
            "Back to MIDI (unfreeze the track, the audio edits go away)",
            "",
            Run::Action(Action::Routing(RoutingAction::Unfreeze(id))),
        ));
    } else if model.is_midi() {
        list.push(Command::new(
            "Track",
            "Freeze the track to audio",
            "",
            Run::Action(Action::Routing(RoutingAction::Render(
                id,
                RenderMode::Freeze,
            ))),
        ));
    }
    if model
        .instrument
        .as_ref()
        .is_some_and(|i| i.kind == InstrumentKind::Synth)
    {
        list.push(Command::new(
            "Track",
            "Convert to the new synth",
            "",
            Run::Action(Action::Instrument(InstrumentAction::ConvertSynth(id))),
        ));
    }
}

/// Add the commands of the selected device.
fn device_commands(device: Option<(ChannelTarget, DeviceId)>, list: &mut Vec<Command>) {
    let Some((_, device)) = device else {
        return;
    };
    list.extend([
        Command::new(
            "Device",
            "Duplicate the device",
            keys_of(KeyCommand::Duplicate),
            Run::Action(Action::Device(DeviceAction::Duplicate(device))),
        ),
        Command::new(
            "Device",
            "Group the device into a rack",
            keys_of(KeyCommand::GroupDevice),
            Run::Action(Action::Rack(RackAction::Group(device))),
        ),
        Command::new(
            "Device",
            "Delete the device",
            keys_of(KeyCommand::Delete),
            Run::Action(Action::Device(DeviceAction::Remove(device))),
        ),
    ]);
}

/// Give the commands of the global shortcuts and of the main views. An
/// action with two key combinations shows once. The tab numbers give the
/// main views by name instead: the order of the tabs can change.
fn global_commands() -> Vec<Command> {
    let mut list: Vec<Command> = Vec::new();
    for (name, tab) in [
        ("Session view", ViewTab::Session),
        ("Arrangement view", ViewTab::Arrangement),
        ("Mixer view", ViewTab::Mixer),
    ] {
        list.push(Command::new(
            "Global",
            name,
            "",
            Run::Action(Action::Window(WindowAction::Show(ShowAction::Tab(tab)))),
        ));
    }
    for binding in shortcuts::GLOBAL {
        if list.iter().any(|c| c.run == Run::Shortcut(binding.action))
            || matches!(binding.action, Shortcut::Tab(_))
        {
            continue;
        }
        list.push(Command::new(
            "Global",
            binding.text,
            binding.keys,
            Run::Shortcut(binding.action),
        ));
    }
    list.push(Command::new(
        "Global",
        "Moving lines: on or off",
        "",
        Run::Shortcut(Shortcut::LineLight),
    ));
    list.push(Command::new(
        "Global",
        "Keyboard shortcuts: all keys on one page",
        "",
        Run::Shortcut(Shortcut::Sheet),
    ));
    list
}

/// The start of the group of the console commands, in lower case.
const CONSOLE_GROUP: &str = "console · ";

/// Give the console commands of [`crate::console::HELP`], grouped by its sections.
fn console_commands() -> Vec<Command> {
    console_entries(crate::console::HELP)
        .into_iter()
        .map(|entry| {
            Command::new(
                &format!("Console · {}", entry.section),
                format!("{} — {}", entry.syntax, entry.text),
                "",
                Run::Console(entry.name),
            )
        })
        .collect()
}

/// One command of the console help text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleEntry {
    /// The section, for example "Transport".
    pub section: &'static str,
    /// The command word, for example `goto`.
    pub name: &'static str,
    /// The command with its arguments, for example `goto <BAR>`.
    pub syntax: &'static str,
    /// What the command does.
    pub text: String,
}

/// Read the console help text: section lines start in the first column,
/// command lines start with two spaces, and deeper lines continue the text.
/// A section line with an open parenthesis continues on the next lines.
pub fn console_entries(help: &'static str) -> Vec<ConsoleEntry> {
    let mut entries: Vec<ConsoleEntry> = Vec::new();
    let mut section = "";
    let mut open_parens = 0i32;
    for line in help.lines() {
        let indent = line.len() - line.trim_start().len();
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if indent == 0 {
            if open_parens == 0 {
                section = trimmed.split([':', '(']).next().unwrap_or(trimmed).trim();
            }
            open_parens += paren_balance(trimmed);
            continue;
        }
        if indent > 2 {
            if let Some(last) = entries.last_mut() {
                last.text.push(' ');
                last.text.push_str(trimmed);
            }
            continue;
        }
        let (syntax, text) = trimmed.split_once("  ").unwrap_or((trimmed, ""));
        let name = syntax.split_whitespace().next().unwrap_or(syntax);
        entries.push(ConsoleEntry {
            section,
            name,
            syntax: syntax.trim(),
            text: text.trim().to_owned(),
        });
    }
    entries
}

/// Give the number of `(` minus the number of `)` in a line.
fn paren_balance(line: &str) -> i32 {
    line.chars()
        .map(|c| match c {
            '(' => 1,
            ')' => -1,
            _ => 0,
        })
        .sum()
}

/// Give the score of a command for a query, or `None` if a word of the query
/// is not in the name, the group or the keys. A higher score is a better match:
/// a name that starts with the query, then words at the start of a name word.
pub fn score(command: &Command, query: &str) -> Option<u32> {
    let name = command.name.to_lowercase();
    // The word "Console" of the console groups does not match: else each
    // console command matches "consolidate".
    let group = command.group.to_lowercase();
    let group = group.strip_prefix(CONSOLE_GROUP).unwrap_or(&group);
    let all = format!("{name} {group} {}", command.keys.to_lowercase());
    let query = query.trim().to_lowercase();
    let mut score = 0;
    for word in query.split_whitespace() {
        if !all.contains(word) {
            return None;
        }
        if name
            .split(|c: char| !c.is_alphanumeric())
            .any(|w| w.starts_with(word))
        {
            score += 2;
        } else if name.contains(word) {
            score += 1;
        }
    }
    if !query.is_empty() && name.starts_with(&query) {
        score += 10;
    }
    // The console commands come after the window commands with the same score.
    if !matches!(command.run, Run::Console(_)) {
        score += 1;
    }
    Some(score)
}

/// Give the indices of the commands that match the query, best first. With an
/// empty query, all commands in the list order.
pub fn filter(commands: &[Command], query: &str) -> Vec<usize> {
    let mut found: Vec<(u32, usize)> = commands
        .iter()
        .enumerate()
        .filter_map(|(index, c)| score(c, query).map(|s| (s, index)))
        .collect();
    // A stable sort keeps the list order for the same score.
    found.sort_by_key(|a| std::cmp::Reverse(a.0));
    found.into_iter().map(|(_, index)| index).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::actions::HistoryAction;

    fn command(group: &str, name: &str, run: Run) -> Command {
        Command::new(group, name, "", run)
    }

    #[test]
    fn console_help_gives_sections_and_commands() {
        let entries = console_entries(crate::console::HELP);
        let goto = entries.iter().find(|e| e.name == "goto").unwrap();
        assert_eq!(goto.section, "Transport");
        assert_eq!(goto.syntax, "goto <BAR>");
        assert!(goto.text.starts_with("Go to the start of a bar"));
        // A section with an open parenthesis on two lines does not make a section of the second line.
        assert!(entries.iter().all(|e| !e.section.starts_with("POS")));
        assert!(
            entries
                .iter()
                .all(|e| !e.name.is_empty() && !e.section.is_empty())
        );
        assert!(entries.len() > 100);
    }

    #[test]
    fn deeper_lines_continue_the_text() {
        let help = "A:\n  one <X>     First line\n                    second line.\n  two         Other.\n";
        let entries = console_entries(help);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].text, "First line second line.");
        assert_eq!(entries[1].name, "two");
    }

    #[test]
    fn filter_puts_name_starts_first_and_needs_all_words() {
        let list = vec![
            command(
                "Console · Edit",
                "consolidate <CLIP> — x",
                Run::Console("consolidate"),
            ),
            command(
                "Clip",
                "Export MIDI…",
                Run::Action(Action::History(HistoryAction::Undo)),
            ),
            command(
                "Clip",
                "Consolidate",
                Run::Action(Action::History(HistoryAction::Redo)),
            ),
            command(
                "Global",
                "Export the mix or the stems",
                Run::Shortcut(Shortcut::Export),
            ),
        ];
        assert_eq!(filter(&list, "consol"), [2, 0]);
        assert_eq!(filter(&list, "export midi"), [1]);
        assert_eq!(filter(&list, "midi export"), [1]);
        assert_eq!(filter(&list, "export"), [1, 3]);
        assert!(filter(&list, "nothing").is_empty());
        assert_eq!(filter(&list, "").len(), 4);
        let play = command("Console · Transport", "play — Start", Run::Console("play"));
        assert_eq!(score(&play, "consol"), None);
        assert!(score(&play, "transport").is_some());
    }

    #[test]
    fn global_commands_show_each_action_once() {
        let list = global_commands();
        let redo = list
            .iter()
            .filter(|c| c.run == Run::Shortcut(Shortcut::Redo))
            .count();
        assert_eq!(redo, 1);
        assert!(
            list.iter()
                .any(|c| c.run == Run::Shortcut(Shortcut::Palette))
        );
    }

    /// Phase 195: "Again" keeps no command that removes an object and no global command.
    #[test]
    fn again_keeps_the_commands_of_objects_that_remove_nothing() {
        use crate::controller::{DeviceChoice, NewTrack};
        use crate::gui::again::repeat_of;
        use sounder_model::DeviceKind;

        let mut c = crate::controller::offline_controller();
        let track = c.add_track(NewTrack::Midi(None), None).unwrap();
        let timeline_clip = c.insert_timeline_midi_clip(track, 0.0, 3840.0).unwrap();
        c.add_scene("");
        c.insert_midi_clip(track, 0, None).unwrap();
        let channel = ChannelTarget::Track(track);
        let filter = DeviceChoice::Builtin(DeviceKind::Filter);
        let device = c.insert_device(channel, None, &filter).unwrap();
        let selection = Selection {
            clip: Some(ClipRef::Slot(track, 0)),
            timeline_clip: Some(timeline_clip),
            track: Some(track),
            device: Some((channel, device)),
        };
        let mut kept = Vec::new();
        for command in all(&c, selection) {
            let Run::Action(action) = &command.run else {
                continue;
            };
            let Some(repeat) = repeat_of(&c, action) else {
                continue;
            };
            assert_eq!(command.group, repeat.group(), "{}", command.name);
            assert!(!command.name.starts_with("Delete"), "{}", command.name);
            kept.push(repeat.name().to_owned());
        }
        kept.sort_unstable();
        let mut wanted = [
            "Crop to the loop",
            "Duplicate the loop",
            "Put on the timeline",
            "Duplicate the slot clip",
            "Consolidate",
            "Split at the play position",
            "Duplicate the clip",
            "Arm the track",
            "Duplicate the track",
            "Freeze the track to audio",
            "Duplicate the device",
            "Group the device into a rack",
        ];
        wanted.sort_unstable();
        assert_eq!(kept, wanted);
    }
}
