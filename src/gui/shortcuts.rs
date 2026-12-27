//! The keyboard shortcuts of the window and the list for the Help window.
//!
//! The global shortcuts use a modifier key, a function key or a key that the
//! computer keyboard piano does not use. Thus they do not conflict with the
//! piano. A text field with the focus gets all keys first.

use eframe::egui::{Event, InputState, Key, KeyboardShortcut, Modifiers};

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

/// One global shortcut: the key, the modifiers, the action and the text for the list.
pub struct Binding {
    /// The modifiers. `COMMAND` is Ctrl, or Cmd on macOS.
    pub modifiers: Modifiers,
    /// The key.
    pub key: Key,
    /// The action.
    pub action: Shortcut,
    /// The keys for people, for example `Ctrl+S`.
    pub keys: &'static str,
    /// What the shortcut does.
    pub text: &'static str,
}

const fn bind(
    modifiers: Modifiers,
    key: Key,
    action: Shortcut,
    keys: &'static str,
    text: &'static str,
) -> Binding {
    Binding {
        modifiers,
        key,
        action,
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

/// The global shortcuts. The order is the order of the Help list. A
/// shortcut with more modifiers comes first, so it wins over a shorter one.
pub const GLOBAL: &[Binding] = &[
    bind(
        SHIFT,
        Key::Space,
        Shortcut::JumpBack,
        "Shift+Space",
        "Go to the start of the section, a second press: to the start of the song (Session view: the same as Space)",
    ),
    bind(
        NONE,
        Key::Space,
        Shortcut::PlayStop,
        "Space",
        "Pause, or play from the same place or from your click (Session view: the clips that played last, or the selected scene)",
    ),
    bind(
        NONE,
        Key::Home,
        Shortcut::ToStart,
        "Home",
        "Go to the start",
    ),
    bind(
        CMD_ALT,
        Key::R,
        Shortcut::Reference,
        "Ctrl+Alt+R",
        "Reference: hear a known song in place of the mix, or the mix",
    ),
    bind(
        CMD_SHIFT,
        Key::R,
        Shortcut::Export,
        "Ctrl+Shift+R",
        "Export the mix or the stems",
    ),
    bind(
        CMD,
        Key::R,
        Shortcut::Record,
        "Ctrl+R",
        "Session view: record into the selected cell. Other views: start or stop the arrangement recording",
    ),
    bind(
        CMD_SHIFT,
        Key::A,
        Shortcut::AutomationWrite,
        "Ctrl+Shift+A",
        "Automation recording on or off",
    ),
    bind(
        CMD_ALT,
        Key::A,
        Shortcut::AddAutomation,
        "Ctrl+Alt+A",
        "Add automation to the selected track, return track or master (Arrangement)",
    ),
    bind(
        CMD_ALT,
        Key::I,
        Shortcut::AddInstrument,
        "Ctrl+Alt+I",
        "Add instrument: a new track after the selected track, in its group",
    ),
    bind(
        CMD_SHIFT,
        Key::P,
        Shortcut::Palette,
        "Ctrl+Shift+P",
        "Find and run a command (command palette)",
    ),
    bind(
        CMD_SHIFT,
        Key::W,
        Shortcut::ClipSettings,
        "Ctrl+Shift+W",
        "Open the selected clip in the Clip tab (the audio clip panel)",
    ),
    bind(
        CMD_SHIFT,
        Key::K,
        Shortcut::KeyboardPiano,
        "Ctrl+Shift+K",
        "Computer keyboard piano on or off",
    ),
    bind(
        CMD_ALT,
        Key::K,
        Shortcut::KeysInScale,
        "Ctrl+Alt+K",
        "Keys in scale: the computer keys play only the notes of the project scale, or a piano",
    ),
    bind(
        CMD_ALT,
        Key::Q,
        Shortcut::Dim,
        "Ctrl+Alt+Q",
        "Dim: the output is quieter, or not. The export does not change",
    ),
    bind(
        CMD_ALT,
        Key::M,
        Shortcut::Mono,
        "Ctrl+Alt+M",
        "Mono: hear the sum of left and right on both sides, or stereo",
    ),
    bind(
        CMD_SHIFT,
        Key::M,
        Shortcut::Mappings,
        "Ctrl+Shift+M",
        "MIDI and key mappings",
    ),
    bind(
        CMD,
        Key::M,
        Shortcut::Metronome,
        "Ctrl+M",
        "Metronome on or off",
    ),
    // Ctrl+L turns the loop on or off since the first version: "Loop this"
    // takes Ctrl+Shift+L.
    bind(
        CMD_SHIFT,
        Key::L,
        Shortcut::LoopThis,
        "Ctrl+Shift+L",
        "Loop this: the time selection, the selected clips or the selected slot clip",
    ),
    bind(
        CMD_SHIFT,
        Key::D,
        Shortcut::DetailArea,
        "Ctrl+Shift+D",
        "Hide or show the detail area (the devices or the clip editor)",
    ),
    bind(CMD, Key::L, Shortcut::Loop, "Ctrl+L", "Loop on or off"),
    bind(
        CMD_SHIFT,
        Key::Tab,
        Shortcut::PreviousTab,
        "Ctrl+Shift+Tab",
        "Previous tab",
    ),
    bind(CMD, Key::Tab, Shortcut::NextTab, "Ctrl+Tab", "Next tab"),
    bind(
        SHIFT,
        Key::Tab,
        Shortcut::NextDetailTab,
        "Shift+Tab",
        "Switch the bottom area: devices or clip",
    ),
    bind(
        NONE,
        Key::Tab,
        Shortcut::NextView,
        "Tab",
        "Next main view: Session, Arrangement, Mixer",
    ),
    bind(
        CMD,
        Key::Num1,
        Shortcut::Tab(1),
        "Ctrl+1",
        "Tab 1 (Session at the start)",
    ),
    bind(
        CMD,
        Key::Num2,
        Shortcut::Tab(2),
        "Ctrl+2",
        "Tab 2 (Arrangement at the start)",
    ),
    bind(
        CMD,
        Key::Num3,
        Shortcut::Tab(3),
        "Ctrl+3",
        "Tab 3 (Mixer at the start)",
    ),
    bind(
        CMD,
        Key::Num4,
        Shortcut::Tab(4),
        "Ctrl+4 to Ctrl+8",
        "Tab 4 to tab 8",
    ),
    bind(CMD, Key::Num5, Shortcut::Tab(5), "", ""),
    bind(CMD, Key::Num6, Shortcut::Tab(6), "", ""),
    bind(CMD, Key::Num7, Shortcut::Tab(7), "", ""),
    bind(CMD, Key::Num8, Shortcut::Tab(8), "", ""),
    bind(CMD, Key::Num9, Shortcut::Tab(9), "Ctrl+9", "The last tab"),
    bind(
        CMD,
        Key::W,
        Shortcut::CloseTab,
        "Ctrl+W",
        "Close the tab (clip, devices or agent)",
    ),
    bind(
        ALT,
        Key::Num4,
        Shortcut::ClipEditor,
        "Alt+4",
        "Clip editor in the bottom area",
    ),
    bind(
        ALT,
        Key::Num5,
        Shortcut::DevicesTab,
        "Alt+5",
        "Devices in the bottom area",
    ),
    bind(CMD_SHIFT, Key::Z, Shortcut::Redo, "Ctrl+Shift+Z", "Redo"),
    bind(CMD, Key::Z, Shortcut::Undo, "Ctrl+Z", "Undo"),
    bind(CMD, Key::Y, Shortcut::Redo, "Ctrl+Y", "Redo"),
    bind(
        CMD_SHIFT,
        Key::N,
        Shortcut::ParkNote,
        "Ctrl+Shift+N",
        "Park an idea: write a note with the bar and the track, and go on",
    ),
    bind(CMD, Key::N, Shortcut::New, "Ctrl+N", "New project"),
    bind(CMD, Key::O, Shortcut::Open, "Ctrl+O", "Open a project"),
    bind(
        CMD_SHIFT,
        Key::S,
        Shortcut::SaveAs,
        "Ctrl+Shift+S",
        "Save as",
    ),
    bind(CMD, Key::S, Shortcut::Save, "Ctrl+S", "Save"),
    bind(
        CMD_SHIFT,
        Key::I,
        Shortcut::AddScene,
        "Ctrl+Shift+I",
        "Add a scene",
    ),
    bind(
        CMD,
        Key::I,
        Shortcut::LoadFiles,
        "Ctrl+I",
        "Load audio files into new tracks",
    ),
    bind(
        CMD_SHIFT,
        Key::T,
        Shortcut::AddSynthTrack,
        "Ctrl+Shift+T",
        "Add the default MIDI track (after the selected track)",
    ),
    bind(
        CMD_SHIFT,
        Key::B,
        Shortcut::AddReturn,
        "Ctrl+Shift+B",
        "Add a return track",
    ),
    bind(
        CMD,
        Key::T,
        Shortcut::AddAudioTrack,
        "Ctrl+T",
        "Add an audio track (after the selected track)",
    ),
    bind(
        CMD,
        Key::Period,
        Shortcut::StopAllClips,
        "Ctrl+.",
        "Stop all session clips",
    ),
    bind(
        CMD_ALT,
        Key::B,
        Shortcut::Browser,
        "Ctrl+Alt+B",
        "Open or close the browser",
    ),
    bind(
        CMD,
        Key::F,
        Shortcut::Search,
        "Ctrl+F",
        "Search in the browser",
    ),
    bind(
        CMD,
        Key::B,
        Shortcut::BackToArrangement,
        "Ctrl+B",
        "Back to the Arrangement: the clips of the grid stop, the arrangement plays",
    ),
    // The interface size keys come before the timeline zoom keys: Ctrl+=
    // matches Ctrl+Alt+= too.
    bind(
        CMD_ALT,
        Key::Equals,
        Shortcut::InterfaceLarger,
        "Ctrl+Alt+=",
        "Larger interface (all controls and texts)",
    ),
    bind(CMD_ALT, Key::Plus, Shortcut::InterfaceLarger, "", ""),
    bind(
        CMD_ALT,
        Key::Minus,
        Shortcut::InterfaceSmaller,
        "Ctrl+Alt+-",
        "Smaller interface",
    ),
    bind(
        CMD_ALT,
        Key::Num0,
        Shortcut::InterfaceReset,
        "Ctrl+Alt+0",
        "Interface size 100 %",
    ),
    bind(
        CMD,
        Key::Equals,
        Shortcut::ZoomIn,
        "Ctrl+=",
        "Zoom in on the timeline",
    ),
    bind(
        CMD,
        Key::Plus,
        Shortcut::ZoomIn,
        "Ctrl++",
        "Zoom in on the timeline",
    ),
    bind(
        CMD,
        Key::Minus,
        Shortcut::ZoomOut,
        "Ctrl+-",
        "Zoom out on the timeline",
    ),
    bind(
        CMD_SHIFT,
        Key::Num0,
        Shortcut::ZoomToSelection,
        "Ctrl+Shift+0",
        "Zoom to the time selection or the selected clips",
    ),
    bind(
        CMD,
        Key::Num0,
        Shortcut::ZoomToFit,
        "Ctrl+0",
        "Zoom to the full arrangement",
    ),
    bind(
        CMD_SHIFT,
        Key::C,
        Shortcut::CaptureMidi,
        "Ctrl+Shift+C",
        "Capture MIDI: make clips of the notes played with no recording",
    ),
    bind(
        CMD,
        Key::K,
        Shortcut::AddLocator,
        "Ctrl+K",
        "Add a locator at the play position",
    ),
    bind(
        CMD_SHIFT,
        Key::ArrowRight,
        Shortcut::NextClip,
        "Ctrl+Shift+Right",
        "Select the next clip of the track (Arrangement view)",
    ),
    bind(
        CMD_SHIFT,
        Key::ArrowLeft,
        Shortcut::PreviousClip,
        "Ctrl+Shift+Left",
        "Select the clip before on the track (Arrangement view)",
    ),
    bind(
        Modifiers::SHIFT,
        Key::F4,
        Shortcut::AgainNext,
        "Shift+F4",
        "Again on the next: select the next clip or track and run the last command there",
    ),
    bind(
        NONE,
        Key::F4,
        Shortcut::Again,
        "F4",
        "Again: run the last command for the selected clip, track or device",
    ),
    bind(
        CMD,
        Key::ArrowRight,
        Shortcut::NextLocator,
        "Ctrl+Right",
        "Go to the next locator",
    ),
    bind(
        CMD,
        Key::ArrowLeft,
        Shortcut::PreviousLocator,
        "Ctrl+Left",
        "Go to the previous locator",
    ),
    bind(CMD, Key::Comma, Shortcut::Settings, "Ctrl+,", "Settings"),
    bind(CMD, Key::H, Shortcut::History, "Ctrl+H", "Undo history"),
    bind(
        CMD_SHIFT,
        Key::G,
        Shortcut::AgentPanel,
        "Ctrl+Shift+G",
        "Show or hide the agent panel",
    ),
    bind(
        NONE,
        Key::F2,
        Shortcut::InfoView,
        "F2",
        "Show or hide the info view",
    ),
    bind(
        NONE,
        Key::F3,
        Shortcut::Notes,
        "F3",
        "Notes of the project: the open notes and the last work",
    ),
    bind(
        NONE,
        Key::F11,
        Shortcut::FullScreen,
        "F11",
        "Full screen on or off",
    ),
    bind(
        NONE,
        Key::F1,
        Shortcut::Help,
        "F1",
        "Keyboard shortcuts (this list)",
    ),
];

/// The shortcuts of the views, for the Help list only: (place, keys, function).
pub const LOCAL: &[(&str, &str, &str)] = &[
    (
        "Browser list",
        "Up, Down",
        "Select the row before or after. With \"Preview\" on, the row plays",
    ),
    (
        "Browser list",
        "Ctrl+Up, Ctrl+Down",
        "Go to the next row without a ✓: a sound that you did not hear in this run",
    ),
    (
        "Browser list",
        "Enter, Space, Esc",
        "Add the selected item, play it, give the keys back to the views",
    ),
    (
        "Browser list",
        "Right, Left",
        "Add the selected row to the candidates (◆), remove it",
    ),
    (
        "Browser list",
        "Shift+Right",
        "Compare: show only the candidates, or the full list again",
    ),
    (
        "Browser list, compare",
        "Up, Down, Left",
        "Hear the next or the last candidate (the walk goes around), remove the selected one",
    ),
    (
        "Browser list, compare",
        "Enter, Esc",
        "Use the row, end the compare. During a try, the first Esc brings the old sound back",
    ),
    (
        "Browser list, hot-swap of a sample",
        "Enter, Space, Esc",
        "Keep the sample, try it in its place, go back one step: the old sample, then the end of \
         the compare, of the hot-swap, of the keys",
    ),
    (
        "Device panel",
        "Delete",
        "Remove the selected device (click a device box to select it)",
    ),
    (
        "Device panel",
        "Arrows, Page Up, Page Down, Enter, Delete (pointer on an EQ)",
        "Frequency and gain, Q, on or off and remove the selected point (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter, Delete (pointer on a Distortion)",
        "Select a band, then its level, drive, on or bypass, and remove it (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Reverb)",
        "Decay, mix, pre-delay and freeze (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on a Convolution reverb)",
        "Length of the impulse, wet level and pre-delay (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Compressor or a Glue compressor)",
        "Threshold, ratio, makeup and listen to the side-chain (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Gate)",
        "Return, threshold, range and listen to the side-chain (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Up, Down, Page Up, Page Down, Enter (pointer on a Limiter)",
        "Ceiling, gain and start the loudness again (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on a Clipper)",
        "Knee, ceiling and gain (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Saturator)",
        "Curve, output, drive and the DC filter (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on a Redux)",
        "Rate, bits and dither (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Filter or an Auto filter)",
        "Cutoff, resonance, drive and the slope (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Chorus-ensemble)",
        "Delay, amount, rate and the mode (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Phaser-flanger)",
        "Center, feedback, speed and the mode (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter, Delete (pointer on an Auto pan)",
        "Phase, amount, speed, pan or tremolo, and remove the point under the pointer (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Multiband dynamics)",
        "Band, its threshold, its gain and its solo (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Delay)",
        "Note value or time, mix, feedback and freeze (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Grain delay)",
        "Note value or time, pitch, feedback and the number of grains (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Filter delay)",
        "Note value or time, volume and feedback of the selected line, and the next line (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Beat repeat)",
        "Grid, gate and chance, and Hold on or off (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter, Delete (pointer on a Time shaper)",
        "Pattern, mix and gate width, the time or the volume curve, and remove the point under the pointer (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Vocoder)",
        "Formant, gain and width, and Freeze on or off (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Utility)",
        "Pan, width and gain, and mono or stereo (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Spectrum)",
        "Tilt, range and average, and Freeze on or off (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Up, Down, Enter (pointer on a Tuner)",
        "Reference pitch, and Mute on or off (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Loudness)",
        "Time of the history, target and peak limit, and start the measurement again (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter, Delete (pointer on an LFO)",
        "Phase, softening, speed, draw this shape, and remove the point under the pointer (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on an Envelope follower)",
        "Attack, gain and release (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on a Step modulator)",
        "Move the pattern, value of the step under the pointer, speed (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down, Enter (pointer on a Random modulator)",
        "Chance, softening, speed, Hold or Glide (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on an Arpeggiator)",
        "Move the pattern, value of the step under the pointer, rate (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on a Chord)",
        "Interval and velocity of the selected voice, select a voice (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on a Scale)",
        "Root, shift and scale",
    ),
    (
        "Device panel",
        "Left, Right, Page Up, Page Down (pointer on a Note length)",
        "Gate or time, and note value (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on a Velocity)",
        "Curve louder or softer, the point under the pointer, random (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Left, Right, Up, Down, Page Up, Page Down (pointer on a Random)",
        "Range, chance and interval (Shift: fine steps)",
    ),
    (
        "Device panel",
        "Ctrl+D, Ctrl+C, Ctrl+V",
        "Duplicate, copy the selected device, paste the copy after it",
    ),
    (
        "Device panel",
        "Ctrl+G",
        "Put the selected device into a new rack",
    ),
    (
        "Device panel",
        "Delete, Ctrl+A, Ctrl+C, Ctrl+X, Ctrl+V, Ctrl+D (pointer on a patch graph)",
        "Remove, select all, copy, cut, paste at the pointer and duplicate the modules of a Sounder Patch",
    ),
    (
        "Device panel",
        "Ctrl+wheel, Ctrl+=, Ctrl+-, Ctrl+0, Ctrl+Shift+0 (pointer on a patch graph)",
        "Zoom at the pointer, larger, smaller, show all modules, show the selected modules",
    ),
    (
        "Device panel",
        "Drag, Shift+drag (on the empty patch graph)",
        "Move the view, select the modules in a rectangle",
    ),
    (
        "Session, Mixer",
        "Delete",
        "Delete the selected track (click a track header to select it)",
    ),
    ("Mixer", "Left, Right", "Select the channel before or after"),
    (
        "Mixer",
        "Up, Down",
        "Volume of the selected channel: 1 dB, with Shift 0.1 dB",
    ),
    (
        "Mixer",
        "Wheel, Shift+wheel",
        "Scroll the tracks to the side",
    ),
    ("Mixer", "Ctrl+wheel", "Width of the strips"),
    (
        "Session",
        "N, R",
        "In the selected empty slot: new clip, record. R on a MIDI clip: overdub",
    ),
    (
        "Session",
        "Click Empty, + 4 bars, + file…, ■",
        "In an empty slot: only select it, make a MIDI clip with the length of the line, load a file, stop the track. A free row under the last scene becomes a scene",
    ),
    (
        "Session",
        "Left, Right, Up, Down",
        "Move the selected slot. The scene follows. Left of the first track: the scene column",
    ),
    (
        "Session",
        "Shift+Left, Right, Up, Down",
        "Select a rectangle of slots",
    ),
    (
        "Session",
        "Drag from an empty slot, Shift+drag",
        "Select a rectangle of slots with the mouse (Shift: also from a full slot)",
    ),
    (
        "Session",
        "Shift+click",
        "Select the rectangle from the selected slot to this slot",
    ),
    (
        "Session",
        "Drag a selected slot (Ctrl: copy)",
        "Move all selected slots",
    ),
    (
        "Session",
        "Enter",
        "Launch the selected slot, or the selected scene in the scene column",
    ),
    (
        "Session",
        "Ctrl+C, Ctrl+X, Ctrl+V, Ctrl+D",
        "Copy, cut, paste or duplicate the selected slots (the duplicate goes to the next free lines)",
    ),
    (
        "Session",
        "Delete",
        "Clear the selected slots (one undo step), or cancel a recording",
    ),
    (
        "Session",
        "Ctrl+click on S",
        "Solo this track only (the other tracks lose the solo)",
    ),
    (
        "Arrangement",
        "Delete",
        "Delete the selected clip, or the selected track if no clip is selected",
    ),
    (
        "Arrangement",
        "Ctrl+D",
        "Duplicate the selected clips or the time selection",
    ),
    (
        "Arrangement",
        "Ctrl+click",
        "Add a clip to the selection. Drag, Delete and Ctrl+D act on all selected clips",
    ),
    (
        "Arrangement",
        "Ctrl+drag a clip",
        "Copy the selected clips. Press or release Ctrl during the drag: copy or move",
    ),
    (
        "Arrangement",
        "Z (piano off)",
        "Zoom to the time selection or the selected clips",
    ),
    (
        "Automation lane",
        "Ctrl+click, Shift+drag",
        "Select points, select the points in a range. Delete removes them",
    ),
    (
        "Automation lane",
        "Alt+drag",
        "Bend the segment under the pointer",
    ),
    (
        "Arrangement",
        "Ctrl+C, Ctrl+X, Ctrl+V",
        "Copy or cut the selected clips or the time selection, paste at the insert marker",
    ),
    (
        "Arrangement",
        "Drag on an empty place",
        "Select a time range (Shift: over more tracks). Delete, Ctrl+C, Ctrl+X and Ctrl+D act on it",
    ),
    (
        "Arrangement",
        "Ctrl+drag on an empty place",
        "Select the clips in a box",
    ),
    (
        "Arrangement",
        "Shift+click",
        "Select the clips from the selected clip to this clip on one track",
    ),
    (
        "Arrangement",
        "Insert, Shift+Insert",
        "Insert a MIDI clip at the insert marker, insert silence (the time selection or one bar)",
    ),
    ("Arrangement", "Esc", "Clear the selection"),
    (
        "Arrangement",
        "Ctrl+E or S",
        "Split the clip at the play head (S without the piano)",
    ),
    (
        "Arrangement",
        "Ctrl+J",
        "Consolidate the clips in the range of the selected clip",
    ),
    (
        "Arrangement",
        "W (piano off)",
        "Warp on or off for the selected audio clips",
    ),
    (
        "Session",
        "W (piano off)",
        "Warp on or off for the audio clip of the selected slot",
    ),
    ("Arrangement", "Ctrl+wheel", "Zoom"),
    (
        "Arrangement",
        "Alt+Left, Alt+Right (Shift: one bar)",
        "Move the selected clips by one grid step",
    ),
    (
        "Arrangement",
        "Ctrl+Delete",
        "Delete the time selection on all tracks and close the gap",
    ),
    (
        "Arrangement",
        "Alt+drag the right edge of a clip",
        "Stretch the clip with its notes or its audio. It holds at × 0.5, 0.667, 0.75, 1.5 and 2",
    ),
    (
        "Arrangement",
        "Drag a section above the ruler",
        "Move the section with all tracks, automation and tempo points (Ctrl: copy). Double-click loops it, Delete removes it with its time",
    ),
    (
        "Arrangement, Clip editor",
        "Shift+drag on an automation lane, right-click",
        "Write a shape into the range (ramp, saw, triangle, sine, square, pump), scale or stretch its points",
    ),
    (
        "Arrangement",
        "Shift+drag on the ruler",
        "Scrub: hear the audio under the pointer",
    ),
    (
        "Arrangement",
        "Drag on the overview",
        "Move the view. A drag of a frame edge zooms",
    ),
    (
        "Arrangement",
        "Ctrl+click on S",
        "Solo this track only, also in the Session view and the Mixer (the other tracks lose the solo)",
    ),
    (
        "Arrangement",
        "Drag ⠿ of a track",
        "Move the track, into a group or out of it, also in the Session view and the Mixer. A group takes its tracks along",
    ),
    (
        "Arrangement",
        "Drag the bottom edge of a track header",
        "Change the height of the track (24 to 200 points). Below 48 points the header shows only the name",
    ),
    (
        "Arrangement",
        "Alt+wheel, ↕ Fit",
        "Change the height of all tracks, give all tracks the height that fills the view",
    ),
    (
        "Arrangement",
        "Right-click a clip or the time selection: Loop this",
        "Set the loop to the clips or the time selection on the grid (Ctrl+Shift+L)",
    ),
    (
        "All views",
        "Double-click the top border of the detail area",
        "Hide the detail area. A click on its bar shows it again (Ctrl+Shift+D)",
    ),
    (
        "All views",
        "Drag an item and hold it on a tab for 0.4 s",
        "The tab becomes active. A clip from the Arrangement goes into a slot as a copy, a slot goes onto a track row",
    ),
    (
        "Clip editor",
        "Click",
        "Give the keys to the editor (a click in the Session or Arrangement view gives them back)",
    ),
    ("Clip editor", "Delete", "Delete the selected notes"),
    ("Clip editor", "Ctrl+A", "Select all notes"),
    (
        "Clip editor",
        "Ctrl+C, Ctrl+V, Ctrl+D",
        "Copy, paste, duplicate notes",
    ),
    (
        "Clip editor",
        "Up, Down (Shift: octave)",
        "Move the selected notes",
    ),
    (
        "Clip editor",
        "Left, Right (Shift: one bar)",
        "Move the selected notes by one grid step",
    ),
    (
        "Clip editor",
        "Tab, Shift+Tab",
        "Select the next or the previous note",
    ),
    (
        "Clip editor",
        "Alt+Left, Alt+Right",
        "Make the selected notes shorter or longer by one grid step",
    ),
    (
        "Clip editor",
        "Ctrl+U",
        "Quantize the selected notes or all notes",
    ),
    (
        "Clip editor",
        "Ctrl+Shift+U",
        "Quantize settings (grid, strength, swing, record quantization)",
    ),
    (
        "Clip editor",
        "Ctrl+E",
        "Split the notes at the insert marker",
    ),
    (
        "Clip editor",
        "Ctrl+Shift+E",
        "Step input on or off (Right: rest, Left: back, Backspace: back and remove)",
    ),
    (
        "Clip editor",
        "1 to 9, 0",
        "Set the velocity of the selected notes (12 to 108, 0: 127)",
    ),
    ("Clip editor", "B (piano off)", "Draw mode on or off"),
    ("Clip editor", "Esc", "Clear the selection"),
    (
        "Clip editor",
        "Alt+drag",
        "Change the velocity of the selected notes",
    ),
    (
        "Clip editor",
        "Ctrl+drag, Shift+drag on a note",
        "Copy the notes, move on one axis only",
    ),
    (
        "Clip editor",
        "Drag on a free place",
        "Draw a note, the drag sets its length (Draw mode: a note on each grid step). Esc cancels it",
    ),
    (
        "Clip editor",
        "Ctrl+drag, Shift+drag on a free place",
        "Select the notes in a box, add a box to the selection",
    ),
    (
        "Clip editor",
        "Drag on the steps of a drum clip",
        "Set the steps of a row. From a set step: clear them",
    ),
    (
        "Clip editor",
        "Ctrl+Alt+click, Ctrl+Alt+drag",
        "Add or draw a note without snap",
    ),
    (
        "Clip editor",
        "Wheel, drag on the keys",
        "Scroll the pitches. Shift+wheel scrolls the time",
    ),
    (
        "Clip editor",
        "Ctrl+wheel, Ctrl+Shift+wheel",
        "Zoom the time, change the row height",
    ),
    (
        "Piano",
        "A to L, W E T Y U O P",
        "Play the selected MIDI track and the armed tracks (Ctrl+Shift+K: keyboard on or off)",
    ),
    (
        "Field for a note (Ctrl+Shift+N)",
        "Enter, Ctrl+Enter, Esc",
        "Save the note, save it without a place, close the field without a note",
    ),
    (
        "Notes",
        "Up, Down, Space, Enter",
        "Select a note, set it to done or open, go to its place",
    ),
    (
        "Notes",
        "Shift+Enter or double-click, Delete",
        "Edit the text of the selected note, remove the note",
    ),
    (
        "Device panel",
        "Alt+drag on a knob",
        "Change the depth of the newest modulation of the knob",
    ),
    (
        "Device panel",
        "Click on a ring",
        "Show the modulation card of the knob: depth, direction, on, remove",
    ),
    (
        "Piano",
        "A to L, Q to P",
        "With \"Keys in scale\" (Ctrl+Alt+K): the notes of the project scale from its root, and the same notes one octave higher",
    ),
    ("Piano", "Z, X", "Octave down, up"),
    ("Piano", "C, V", "Velocity down, up"),
    (
        "MIDI learn, key map",
        "Esc",
        "Cancel the wait for a controller or a key",
    ),
];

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
mod tests {
    use super::*;

    #[test]
    fn no_two_bindings_have_the_same_keys() {
        for (index, a) in GLOBAL.iter().enumerate() {
            for b in &GLOBAL[index + 1..] {
                assert!(
                    a.key != b.key || a.modifiers != b.modifiers,
                    "{} and {} have the same keys",
                    a.keys,
                    b.keys
                );
            }
        }
    }

    #[test]
    fn the_interface_size_keys_have_one_binding_each() {
        let interface = [
            Shortcut::InterfaceLarger,
            Shortcut::InterfaceSmaller,
            Shortcut::InterfaceReset,
        ];
        for binding in GLOBAL.iter().filter(|b| interface.contains(&b.action)) {
            let same: Vec<_> = GLOBAL
                .iter()
                .filter(|b| b.key == binding.key && b.modifiers == binding.modifiers)
                .map(|b| b.action)
                .collect();
            assert_eq!(same, [binding.action], "{}", binding.keys);
        }
    }

    #[test]
    fn plain_keys_do_not_conflict_with_the_piano() {
        // The piano uses letters without modifiers.
        for binding in GLOBAL.iter().filter(|b| b.modifiers == NONE) {
            let name = binding.key.name();
            assert!(
                !(name.len() == 1 && name.chars().all(|c| c.is_ascii_alphabetic())),
                "{} is a piano key",
                binding.keys
            );
        }
    }

    #[test]
    fn longer_shortcuts_come_before_shorter_ones() {
        // `consume_shortcut` matches Ctrl+Z also for Ctrl+Shift+Z: the longer one must come first.
        for (index, a) in GLOBAL.iter().enumerate() {
            for b in &GLOBAL[index + 1..] {
                let shorter_first = a.key == b.key
                    && b.modifiers.contains(a.modifiers)
                    && b.modifiers != a.modifiers;
                assert!(!shorter_first, "{} must come after {}", a.keys, b.keys);
            }
        }
    }

    /// Phase 195: the desktops Cinnamon and GNOME take these keys, and the window never
    /// gets them.
    #[test]
    fn no_shortcut_has_keys_of_the_desktop() {
        const FUNCTIONS: [&str; 12] = [
            "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12",
        ];
        const KEYS: [&str; 11] = [
            "Left", "Right", "Up", "Down", "L", "T", "D", "Delete", "End", "Esc", "Tab",
        ];
        let mut taken: Vec<String> = ["Escape", "F1", "F2", "F4"]
            .iter()
            .map(|key| format!("Alt+{key}"))
            .collect();
        for key in KEYS.iter().chain(&FUNCTIONS) {
            taken.push(format!("Ctrl+Alt+{key}"));
            taken.push(format!("Ctrl+Alt+Shift+{key}"));
        }
        for binding in GLOBAL {
            let mut name = String::new();
            for (held, part) in [
                (binding.modifiers.command, "Ctrl+"),
                (binding.modifiers.alt, "Alt+"),
                (binding.modifiers.shift, "Shift+"),
            ] {
                name.push_str(if held { part } else { "" });
            }
            let key = binding.key.name();
            name.push_str(if key == "Escape" { "Esc" } else { key });
            assert!(!taken.contains(&name), "{} belongs to the desktop", name);
        }
        // The texts of the keys in the views name none of them.
        for (place, keys, text) in LOCAL {
            for word in format!("{keys} {text}").split([' ', ',', '(', ')', ':', '.']) {
                assert!(!taken.iter().any(|t| t == word), "{place}: {word}");
            }
        }
    }

    #[test]
    fn every_action_has_a_shortcut() {
        let all = [
            Shortcut::PlayStop,
            Shortcut::JumpBack,
            Shortcut::ToStart,
            Shortcut::Record,
            Shortcut::AutomationWrite,
            Shortcut::Metronome,
            Shortcut::Loop,
            Shortcut::LoopThis,
            Shortcut::NextView,
            Shortcut::NextTab,
            Shortcut::PreviousTab,
            Shortcut::Tab(1),
            Shortcut::Tab(5),
            Shortcut::Tab(9),
            Shortcut::CloseTab,
            Shortcut::ClipEditor,
            Shortcut::DevicesTab,
            Shortcut::NextDetailTab,
            Shortcut::DetailArea,
            Shortcut::KeyboardPiano,
            Shortcut::KeysInScale,
            Shortcut::Undo,
            Shortcut::Redo,
            Shortcut::New,
            Shortcut::Open,
            Shortcut::Save,
            Shortcut::SaveAs,
            Shortcut::LoadFiles,
            Shortcut::Export,
            Shortcut::AddAudioTrack,
            Shortcut::AddSynthTrack,
            Shortcut::AddReturn,
            Shortcut::AddScene,
            Shortcut::StopAllClips,
            Shortcut::BackToArrangement,
            Shortcut::ZoomIn,
            Shortcut::ZoomOut,
            Shortcut::NextClip,
            Shortcut::PreviousClip,
            Shortcut::Again,
            Shortcut::AgainNext,
            Shortcut::Browser,
            Shortcut::Search,
            Shortcut::Settings,
            Shortcut::Help,
            Shortcut::InfoView,
            Shortcut::Mappings,
            Shortcut::History,
            Shortcut::ParkNote,
            Shortcut::Notes,
            Shortcut::Dim,
            Shortcut::Mono,
            Shortcut::Reference,
            Shortcut::Palette,
            Shortcut::AgentPanel,
            Shortcut::FullScreen,
            Shortcut::InterfaceLarger,
            Shortcut::InterfaceSmaller,
            Shortcut::InterfaceReset,
        ];
        for action in all {
            assert!(GLOBAL.iter().any(|b| b.action == action), "{action:?}");
        }
    }
}
