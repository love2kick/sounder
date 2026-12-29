//! Text commands from the console.
//!
//! Each subject has a module with its help lines, its commands and what they do
//! (see [`Subject`]). The table at [`subjects`] joins them into [`ConsoleCommand`].

mod args;
mod automation;
mod browser;
mod devices;
mod drums;
mod edit;
mod export;
mod follow;
mod frame_table;
mod help;
mod history;
mod instruments;
mod learn;
mod listening;
mod midi;
mod mixer;
mod modulation;
mod note_tools;
mod notes;
mod patch;
mod patch_run;
mod plugins;
mod program;
mod project;
mod racks;
mod recording;
mod route;
mod routing;
mod scenes;
mod session;
mod slots;
mod song;
mod synth;
mod synth_fx;
mod text_notes;
mod timeline;
mod tracks;
mod transport;
mod wavetable;

use std::path::PathBuf;

use crate::controller::Controller;

pub(crate) use args::{parse_automation_value, parse_instrument, parse_owner, parse_signature};
pub use browser::BrowserFolders;
pub(crate) use export::DEFAULT_EXPORT_TAIL;
pub use help::HELP;
pub(crate) use note_tools::parse_scale;
pub(crate) use program::print_devices;
pub use project::ProjectCommand;
pub(crate) use synth_fx::parse_synth_fx;

/// A console line that has at least one word.
struct Line<'a> {
    /// The full line, for the commands that keep the spaces of a path or a text.
    text: &'a str,
    /// The first word: the name of the command.
    name: &'a str,
    /// The words after the name.
    args: Vec<&'a str>,
}

impl<'a> Line<'a> {
    /// Split a line into words. Give `None` for an empty line.
    fn read(text: &'a str) -> Option<Self> {
        let mut words = text.split_whitespace();
        let name = words.next()?;
        Some(Self {
            text,
            name,
            args: words.collect(),
        })
    }

    /// Give the text after the name, without the spaces before it.
    fn rest(&self) -> &'a str {
        let text = self.text.trim_start();
        text[self.name.len()..].trim_start()
    }

    /// Give the text after the command `name` and one space, or `None` if the
    /// line does not start so.
    fn after(&self, name: &str) -> Option<&'a str> {
        let rest = self.text.trim_start().strip_prefix(name)?;
        rest.strip_prefix(' ')
    }

    /// The error text of a command that does not exist.
    fn unknown(&self) -> String {
        format!(
            "Unknown command `{}`. Type `help` to see the commands.",
            self.name
        )
    }

    /// The error text of a command with wrong arguments.
    fn wrong_arguments(&self) -> String {
        format!(
            "Incorrect arguments for `{}`. Type `help` to see the commands.",
            self.name
        )
    }
}

/// What a command needs from an AI agent before it can run.
#[derive(Debug, PartialEq)]
pub enum Access<'a> {
    /// Nothing.
    Free,
    /// The transport: a person who plays keeps it.
    Transport,
    /// The files and folders that the command reads or writes: the MCP server
    /// checks each path and puts the full path in its place.
    Paths(Vec<&'a mut PathBuf>),
    /// The files of the browser: the MCP server puts the folders that the agent can use
    /// in the place of the browser folders of the person.
    Browser(&'a mut BrowserFolders),
    /// Agents cannot use the command. The text tells why.
    Refused(&'static str),
}

/// The commands of one subject.
trait Subject: Sized {
    /// The names of the commands. Two subjects can share a name.
    const WORDS: &'static [&'static str];

    /// Read a line with a name of [`Self::WORDS`]. Give `None` if the arguments
    /// fit no command of this subject.
    ///
    /// # Errors
    ///
    /// Gives a message for a value that is not correct.
    fn parse(line: &Line) -> Result<Option<Self>, String>;

    /// Run the command and print its answer.
    ///
    /// # Errors
    ///
    /// Gives the message of a command that failed.
    fn run(self, controller: &mut Controller) -> Result<(), String>;

    /// Tell what the command needs from an agent. The `match` names each command,
    /// so a new command cannot miss the question.
    fn access(&mut self) -> Access<'_>;
}

/// Make [`ConsoleCommand`] from the table of the subjects. The order is the order
/// of the search for subjects that share a name.
macro_rules! subjects {
    ($($(#[$doc:meta])* $subject:ident($command:ty),)+) => {
        /// A console command: its subject and the command of the subject.
        #[derive(Debug, Clone, PartialEq)]
        pub enum ConsoleCommand {
            $($(#[$doc])* $subject($command),)+
        }

        impl ConsoleCommand {
            /// Read the command of a line that is not empty.
            fn read(line: &Line) -> Result<Self, String> {
                let mut known = false;
                $(if <$command as Subject>::WORDS.contains(&line.name) {
                    if let Some(command) = <$command as Subject>::parse(line)? {
                        return Ok(Self::$subject(command));
                    }
                    known = true;
                })+
                Err(if known { line.wrong_arguments() } else { line.unknown() })
            }

            /// Run the command and print its answer. The caller handles `quit`.
            ///
            /// # Errors
            ///
            /// Gives the message of a command that failed.
            pub fn run(self, controller: &mut Controller) -> Result<(), String> {
                match self {
                    $(Self::$subject(command) => command.run(controller),)+
                }
            }

            /// Tell what the command needs from an AI agent before it can run.
            pub fn access(&mut self) -> Access<'_> {
                match self {
                    $(Self::$subject(command) => command.access(),)+
                }
            }

            /// The names of the commands of each subject.
            #[cfg(test)]
            const WORDS: &'static [(&'static str, &'static [&'static str])] = &[
                $((stringify!($subject), <$command as Subject>::WORDS),)+
            ];
        }
    };
}

subjects! {
    /// A command of the transport.
    Transport(transport::TransportCommand),
    /// A command of the tracks.
    Tracks(tracks::TrackCommand),
    /// A command of the routing.
    Routing(routing::RoutingCommand),
    /// A command of the timeline clips.
    Timeline(timeline::TimelineCommand),
    /// An audio edit, a take or a recording setting.
    Edit(edit::EditCommand),
    /// A song edit: locators, the tempo map, grooves, curves and clip selections.
    Song(song::SongCommand),
    /// A command of the undo history.
    History(history::HistoryCommand),
    /// A command of the recordings.
    Recording(recording::RecordingCommand),
    /// A command of the text notes.
    TextNotes(text_notes::TextNoteCommand),
    /// A command of the notes in MIDI clips.
    Notes(notes::NotesCommand),
    /// A command of the drum machine and the step view.
    Drums(drums::DrumCommand),
    /// A command of the automation.
    Automation(automation::AutomationCommand),
    /// A command of the Session view.
    Session(session::SessionCommand),
    /// A command of the scenes.
    Scenes(scenes::SceneCommand),
    /// A command of the clip slots.
    Slots(slots::SlotCommand),
    /// A command of the mixer.
    Mixer(mixer::MixerCommand),
    /// A command of the device chains.
    Devices(devices::DeviceCommand),
    /// A command of the racks.
    Racks(racks::RackCommand),
    /// A command of the listening tools.
    Listening(listening::ListeningCommand),
    /// A command of the browser and the candidates.
    Browser(browser::BrowserCommand),
    /// A command of the plugins.
    Plugins(plugins::PluginCommand),
    /// A command of the MIDI ports and the keys.
    Midi(midi::MidiCommand),
    /// A command of the built-in instruments.
    Instruments(instruments::InstrumentCommand),
    /// A command of a part of a synth.
    Synth(synth::SynthCommand),
    /// A command of MIDI learn and the key map.
    Learn(learn::LearnCommand),
    /// A command of the project file.
    Project(project::ProjectCommand),
    /// A command of the program itself.
    Program(program::ProgramCommand),
}

impl ConsoleCommand {
    /// Tell if the command stops Sounder.
    pub fn is_quit(&self) -> bool {
        matches!(self, Self::Program(program::ProgramCommand::Quit))
    }
}

/// Parse one line from the console.
///
/// An empty line gives `Ok(None)`.
///
/// # Errors
///
/// Gives an error message if the command or its arguments are not correct.
pub fn parse(line: &str) -> Result<Option<ConsoleCommand>, String> {
    Line::read(line)
        .map(|line| ConsoleCommand::read(&line))
        .transpose()
}

#[cfg(test)]
mod tests;
