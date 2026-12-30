//! The keyboard shortcuts of the window, the list for the Help window and the keys in the menus.
//!
//! The global shortcuts use a modifier key, a function key or a key that the
//! computer keyboard piano does not use. Thus they do not conflict with the
//! piano. A text field with the focus gets all keys first.

mod command;
mod global;
mod local;

use eframe::egui::{Event, InputState, Key, KeyboardShortcut, Modifiers};

pub use self::command::{KeyCommand, keys_of, menu_button, menu_check, system_keys};
pub use self::global::GLOBAL;
pub use self::local::local;

/// An action of a global shortcut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shortcut {
    /// Play, or stop if the transport plays.
    PlayStop,
    /// Go to the start of the section, or to the start of the song.
    JumpBack,
    /// Go to the start of the timeline.
    ToStart,
    /// Start or stop the arrangement recording.
    Record,
    /// Turn the automation recording on or off.
    AutomationWrite,
    /// Open the window "Add automation" for the selected channel.
    AddAutomation,
    /// Open the window "Add instrument" for the selected track.
    AddInstrument,
    /// Turn the metronome on or off.
    Metronome,
    /// Turn the loop on or off.
    Loop,
    /// Set the loop to the time selection, the selected clips or the
    /// selected slot clip, and turn it on.
    LoopThis,
    /// Show the next main view: Session, Arrangement, Mixer.
    NextView,
    /// Go to the next tab of the view tab bar.
    NextTab,
    /// Go to the previous tab of the view tab bar.
    PreviousTab,
    /// Go to the tab with this number (from 1). 9 is the last tab.
    Tab(u8),
    /// Close the active tab if it is a clip, device or agent tab.
    CloseTab,
    /// Show the "Clip" tab of the detail area.
    ClipEditor,
    /// Show the "Devices" tab of the detail area.
    DevicesTab,
    /// Show the settings of the selected clip in the "Clip" tab.
    ClipSettings,
    /// Switch the tab of the detail area.
    NextDetailTab,
    /// Hide or show the detail area.
    DetailArea,
    /// Turn the computer keyboard piano on or off.
    KeyboardPiano,
    /// Let the computer keys play the notes of the project scale, or a piano.
    KeysInScale,
    /// Undo the last edit.
    Undo,
    /// Redo the last undone edit.
    Redo,
    /// Make a new project.
    New,
    /// Open a project.
    Open,
    /// Save the project.
    Save,
    /// Save the project with a new name.
    SaveAs,
    /// Load audio files into new tracks.
    LoadFiles,
    /// Open the Export window.
    Export,
    /// Add an audio track after the selected track.
    AddAudioTrack,
    /// Add a MIDI track with the synth after the selected track.
    AddSynthTrack,
    /// Add a return track.
    AddReturn,
    /// Add a scene.
    AddScene,
    /// Stop all session clips.
    StopAllClips,
    /// Give all tracks back to the arrangement.
    BackToArrangement,
    /// Zoom in on the timeline.
    ZoomIn,
    /// Zoom out on the timeline.
    ZoomOut,
    /// Zoom to the full arrangement.
    ZoomToFit,
    /// Zoom to the selected clips.
    ZoomToSelection,
    /// Make clips of the notes that the keys and the armed tracks played with no recording.
    CaptureMidi,
    /// Add a locator at the play position.
    AddLocator,
    /// Go to the next locator.
    NextLocator,
    /// Go to the locator before the play position.
    PreviousLocator,
    /// Select the next clip of the track in the Arrangement view.
    NextClip,
    /// Select the clip before in the Arrangement view.
    PreviousClip,
    /// Run the last command again for the selected object.
    Again,
    /// Select the next object and run the last command there.
    AgainNext,
    /// Open or close the browser.
    Browser,
    /// Open the browser and put the focus into its search field.
    Search,
    /// Open or close the Settings window.
    Settings,
    /// Open or close the Help window with this list.
    Help,
    /// Open or close the cheat sheet with all keys on one page.
    Sheet,
    /// Show or hide the info view.
    InfoView,
    /// Open or close the window of the MIDI connections and key mappings.
    Mappings,
    /// Open or close the undo history.
    History,
    /// Open the field that writes a note, at the place of the work.
    ParkNote,
    /// Open or close the window "Notes".
    Notes,
    /// Make the output quieter, or not.
    Dim,
    /// Play the sum of left and right on both sides, or not.
    Mono,
    /// Play the reference in place of the mix, or the mix.
    Reference,
    /// Open the command palette.
    Palette,
    /// Show or hide the agent panel.
    AgentPanel,
    /// Turn the full screen of the window on or off.
    FullScreen,
    /// Turn the lines that move with the music on or off.
    LineLight,
    /// Make the interface larger by one step.
    InterfaceLarger,
    /// Make the interface smaller by one step.
    InterfaceSmaller,
    /// Set the interface size to 100 %.
    InterfaceReset,
}

/// One global shortcut: the key, the modifiers, the action and the texts.
pub struct Binding {
    /// The modifiers. `COMMAND` is Ctrl, or Cmd on macOS.
    pub modifiers: Modifiers,
    /// The key.
    pub key: Key,
    /// The action.
    pub action: Shortcut,
    /// The short label.
    pub label: &'static str,
    /// The keys for people, for example `Ctrl+S`.
    pub keys: &'static str,
    /// What the shortcut does.
    pub text: &'static str,
}

const fn bind(
    modifiers: Modifiers,
    key: Key,
    action: Shortcut,
    label: &'static str,
    keys: &'static str,
    text: &'static str,
) -> Binding {
    Binding {
        modifiers,
        key,
        action,
        label,
        keys,
        text,
    }
}

const NONE: Modifiers = Modifiers::NONE;

const CMD: Modifiers = Modifiers::COMMAND;

const CMD_SHIFT: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);

const CMD_ALT: Modifiers = Modifiers::COMMAND.plus(Modifiers::ALT);

const SHIFT: Modifiers = Modifiers::SHIFT;

const ALT: Modifiers = Modifiers::ALT;

/// Ctrl+Shift+N. It also works while a text field has the keys.
pub const PARK_NOTE: KeyboardShortcut = KeyboardShortcut::new(CMD_SHIFT, Key::N);

/// The global shortcuts for the Help list: a binding with empty keys shares
/// the line of the binding before it (Ctrl+4 to Ctrl+8).
pub fn listed() -> impl Iterator<Item = &'static Binding> {
    GLOBAL.iter().filter(|binding| !binding.keys.is_empty())
}

/// Give the actions of the shortcuts that the user pressed in this frame.
///
/// The keys of each pressed shortcut are consumed, so a view does not use them
/// again. The shortcuts with the keys in `skip` stay for a view.
/// A held key of "Again" or of the monitor (Ctrl+Alt+Q, M and R) works once.
pub fn pressed(input: &mut InputState, skip: &[(Modifiers, Key)]) -> Vec<Shortcut> {
    input.events.retain(|event| {
        let again = matches!(event, Event::Key { key: Key::F4, repeat: true, modifiers, .. }
            if !modifiers.any() || modifiers.shift_only());
        let monitor = matches!(event, Event::Key { key: Key::Q | Key::M | Key::R, repeat: true, modifiers, .. }
            if modifiers.command && modifiers.alt);
        !(again || monitor)
    });
    GLOBAL
        .iter()
        .filter(|binding| !skip.contains(&(binding.modifiers, binding.key)))
        .filter(|binding| {
            input.consume_shortcut(&KeyboardShortcut::new(binding.modifiers, binding.key))
        })
        .map(|binding| binding.action)
        .collect()
}

#[cfg(test)]
mod tests;
