# Sounder user guide

Sounder is an audio sequencer and digital audio workstation (DAW). It has
a Session view with clips, an Arrangement view with a timeline, tracks, devices
and a mixer.

This guide tells you how to install and use Sounder. The file
[`architecture.md`](architecture.md) tells developers how Sounder works inside.

## Contents

1. [Install](#1-install)
2. [First start with the demo](#2-first-start-with-the-demo)
3. [The window](#3-the-window)
4. [Session view](#4-session-view)
5. [Arrangement view](#5-arrangement-view)
6. [Mixer](#6-mixer)
7. [Clip editor](#7-clip-editor)
8. [MIDI, instruments and recording](#8-midi-instruments-and-recording)
9. [Effects and plugins](#9-effects-and-plugins)
10. [Automation](#10-automation)
11. [Projects and export](#11-projects-and-export)
12. [Settings](#12-settings)
13. [Keyboard shortcuts](#13-keyboard-shortcuts)
14. [Console mode and command line](#14-console-mode-and-command-line)
15. [Audio files, devices and transport](#15-audio-files-devices-and-transport)
16. [Troubleshooting](#16-troubleshooting)
17. [Use Sounder with an AI agent](#17-use-sounder-with-an-ai-agent)

## 1. Install

The packages for Linux, macOS and Windows are on the page
[Releases](https://github.com/love2kick/sounder/releases) of the project:

| System | Package |
|--------|---------|
| Linux, x86-64 | `sounder-<version>-linux-x86_64.tar.gz` |
| macOS, Apple silicon | `sounder-<version>-macos-arm64.tar.gz` |
| Windows, x86-64 | `sounder-<version>-windows-x86_64.zip` |

You can also [build Sounder from the source code](#build-from-the-source-code).

### Check a package

The file `SHA256SUMS.txt` of a release has the checksum of each package. Put it into the
folder of the package. A wrong checksum means that the file is damaged or changed: download it again.

- **Linux:** `sha256sum --check --ignore-missing SHA256SUMS.txt`. The answer for a good
  package is its name and `OK`.
- **macOS:** `shasum -a 256 sounder-<version>-macos-arm64.tar.gz`. Compare the result with the line in
  `SHA256SUMS.txt`.
- **Windows:** `certutil -hashfile sounder-<version>-windows-x86_64.zip SHA256`. Compare the result with
  the line in `SHA256SUMS.txt`.

### Linux package

1. Extract the package: `tar -xzf sounder-<version>-linux-x86_64.tar.gz`.
2. Go into the folder: `cd sounder-<version>-linux-x86_64`.
3. Start Sounder: `./sounder`. To keep it on your computer, [install it](#install).

These are the commands and the files of version 0.7.1:

```text
$ tar -xzf sounder-0.7.1-linux-x86_64.tar.gz
$ cd sounder-0.7.1-linux-x86_64
$ ls
assets  impulses    presets    sounder
demo    LICENSE.md  README.md  THIRD_PARTY_LICENSES_RUST.html
docs    plugins     scripts    THIRD_PARTY_LICENSES.txt
$ ./sounder --version
sounder 0.7.1
```

The folder has the program, the `demo`, `plugins` and `presets` folders,
this guide and the licenses. Keep these folders next to the program: Sounder finds the demo
project, the factory presets and the samples of the Workstation synth
(`plugins/Workstation.samples`) there. The synths of Sounder are part of the
program. The `.clap` files in `plugins` are for other hosts.

#### Install

To install Sounder for your user account, run this script in the extracted folder:

```sh
scripts/install-desktop.sh
```

- The script copies the full package to `~/.local/share/sounder/app` (or to
  `$XDG_DATA_HOME/sounder/app`) and adds Sounder to the application menu. After it, you can
  delete the download and the extracted folder.
- The script of version 0.6.2 and older copies nothing: keep the extracted folder of these versions.
- **Update:** extract the new package and run its script. The old version stays until the new one
  is complete. If the old Sounder still runs, it continues, and the next update deletes its files.
- **Remove:** close Sounder, then run
  `~/.local/share/sounder/app/current/scripts/install-desktop.sh --remove`. Your projects, presets
  and settings stay.
- Do not keep your files in the folder `app`: an update deletes them. Its folders are read only. A demo
  song from there opens as a copy, and a save asks for a place.
- The program file is `~/.local/share/sounder/app/current/sounder`, for example for a terminal or an agent.
- To copy nothing and keep the program at its place, run `scripts/install-desktop.sh --link`. If you
  move the folder later, run this command again.

The script writes a menu entry with these lines (the full path of the program is in `Exec`):

```text
Name=Sounder
GenericName=Digital audio workstation
Comment=Make music with clips, synths and a mixer
Icon=sounder
Categories=AudioVideo;Audio;Music;
MimeType=application/x-sounder-project;
```

- The menu entry has the Sounder icon. A double-click on a `.sounder` file
  opens the project.
- The script changes only your user account (`~/.local/share`, or
  `$XDG_DATA_HOME`). It needs no administrator rights.
- On Wayland, the desktop takes the window icon from this entry. Without the
  entry, the window can have a general icon.

The package of a release is made on Ubuntu 22.04. A system with glibc 2.35 or
later can start it. `ldd --version` shows the version of your system.

The program needs these system libraries. Most desktops have them:

- ALSA (`libasound2`) for audio and MIDI.
- An X11 or Wayland session for the window.
- The XDG desktop portal (`xdg-desktop-portal`) for the file dialogs.

### Build from the source code

1. Install Rust 1.95 or later (<https://rustup.rs>).
2. On Debian or Ubuntu, install the development files:
   `sudo apt install libasound2-dev libwayland-dev`.
3. Get the source code: `git clone https://github.com/love2kick/sounder.git`. Go into the folder `sounder`.
4. Build and start: `cargo run --release`.
5. The synths of Sounder (Sketch, Mono, MDRC, Supernova, FM6 and Workstation) are
   part of the program. No extra build step is necessary. To use them in
   another host, build the `.clap` files: `scripts/build-plugins.sh release`.
   The script puts them into `target/release/plugins`.
6. For the application menu on Linux, run `cargo build --release` and then
   `scripts/install-desktop.sh --link` (see [Linux package](#linux-package)).

To make a package like the release package, run `scripts/package.sh`. The
package is in `target/package`.

### macOS and Windows

The macOS and Windows packages have less manual testing than the Linux package. If you find a bug,
[report it](https://github.com/love2kick/sounder/issues). The release notes on the page
[Releases](https://github.com/love2kick/sounder/releases) list the known issues.

On Windows, extract the full `.zip` file, then start `sounder.exe` in the folder. The
program does not find its demo, presets and samples if you start it inside the `.zip` file. The program
has no signature: Windows can show a warning at the first start. Click "More info" and then "Run anyway".

On Windows, a double-click opens only the window of Sounder. On systems before Windows 11 24H2,
a console window can show for a moment. To read the log, start `sounder.exe` in a command prompt or in
PowerShell. The console mode and the command line flags work there too.

On macOS, the package has `Sounder.app` with the program and its folders
inside. For the console mode and the agents, use the program file
`Sounder.app/Contents/MacOS/sounder`. The `.clap` files for other hosts are in
`Sounder.app/Contents/Resources/plugins`. The bundle has no signature: macOS can
stop the first start. Allow it in System Settings → Privacy & Security.
After the first start, a double-click on a `.sounder` file in Finder opens the project.

## 2. First start with the demo

At the first start, the command line has no files and there is no last
project. Thus Sounder loads the demo project (see "At start" in
[Settings](#12-settings)):

- 9 audio tracks: drum loops, a bass loop, vocal one-shots and an effect.
- 1 MIDI track ("Chords") with the synth. Its chord clip is in the scenes
  "Groove" and "Full". The track is armed: the computer keyboard plays it.
- Tempo 120 BPM, 4/4, metronome off.
- The transport loop is on: bars 1 to 20 (19 bars).
- One return track (`FX`) with a delay (1/8 dotted) and a reverb. The vocal,
  effect and chord tracks send to it.
- A compressor on the drums and an EQ on the bass.
- The master volume is -6 dB. This gives headroom before the limiter.
- The arrangement has several clips on each track, with a break at bars 11
  and 12. The chord clip is also on the timeline, from bar 9.
- Three scenes in the Session view: "Intro", "Groove" and "Full". The clip
  slots have the same files as the arrangement. Loops repeat until a stop,
  vocals play one time after a launch.
- Automation: the filter hats fade in over bars 1 and 2 (a Volume lane).
  The cutoff of the chord synth opens and closes from bar 9 to bar 17
  (a "Synth: Cutoff" lane). The chord clip in the scene "Full" has a clip
  envelope: its cutoff opens and closes with each pass of the clip.

![The Sounder window with the demo song](images/guide-start-demo.png)
*The demo plays in the Arrangement view.*

Push Play (or the space bar) to hear the arrangement. Click a scene button
(for example "▶ 2 Groove") to launch the clips of a scene at the next bar.
The tracks show "Loading..." until their files are ready.

- The demo files are in `demo/audio`. `demo/SOURCES.md` gives the origin
  and the license of each file. All files are CC0 (public domain).
- Sounder looks for the `demo` folder next to the program, in the macOS
  bundle, two folders up from the program (for `target/release`) and in the
  source tree.
- The demo is the project file `demo/demo.sounder`. Its paths to the audio
  files are relative to the `demo` folder.
- The demo opens as a template: it has no file after the load. "Save" asks
  for a new file, so the `demo` folder does not change.
- All loops are whole bars at 120 BPM. The loops of the Arrangement view have
  warp (Beats for the drums, Complex for the bass): they follow a new tempo.
  The clips of the Session view do not follow the tempo yet.
- A load is not an undo step: undo starts with your first edit.

## 3. The window

At the first start, the window opens maximized. At the next starts, it opens
with the size, the position and the state (maximized, full screen) of the end
of the last run. A window that was on a monitor of another size moves into the
monitor of the start. The browser window does the same.

- F11 (or View → Full screen) turns the full screen on or off.
- Ctrl+Alt+= and Ctrl+Alt+- make all controls and texts larger or smaller in
  steps of 10 % (80 to 200 %). Ctrl+Alt+0 sets 100 %. The View menu has the
  same items and shows the size. Settings → Appearance → "Interface size" sets
  the size too.
- Settings → Appearance → "Larger text" makes all texts 1.5 points larger. The
  controls keep their size. A name or a value of a knob that is then too wide gets a
  smaller size. A name that does not fit at the standard size ends with "…". The tooltip
  has the full name.
- Settings → Appearance has three themes: "Dark", "Light" and "High contrast". The
  high contrast theme has a black background, white text, frames on all
  buttons and lines of 1.5 points. In each theme, labels, values and grey hints
  have a contrast of 4.5:1 or more on their background. Grey (weak) text is only
  for hints. The light theme has light slots, pads, steps and meters with black
  text.
- The thin lines between the parts of the window pulse with the music while it
  plays. View → "Moving lines" turns them off or on. The command palette has the
  same command ("Moving lines: on or off"). See [Moving lines](#moving-lines).

The window has six parts:

![The window with the numbers 1 to 6 on its parts](images/guide-window-parts.png)
*The numbers are the parts of the list below.*

1. The transport bar at the top.
2. The browser at the left, from the transport bar to the status bar:
   instruments, effects, plugins, presets, drum kits and samples. See
   [Browser](#browser) below. "☰ Browser" at the right end of the tab bar (or
   Ctrl+Alt+B) shows or hides it.
3. The view in the middle, with a tab bar at the top. The tabs "Session",
   "Arrangement" and "Mixer" select the view (see [View tabs](#view-tabs)):
   - The Session view: a grid of clip slots. See "Session view" below.
   - The Arrangement view: the timeline. See "Arrangement view" below.
   - The mixer: one channel strip for each track. The return tracks and the
     master stay at the right while the tracks scroll. The tab bar has the width
     of the strips, "Fit all" and "Routing" (see [Mixer](#6-mixer)).
4. The detail area above the status bar, at the right of the browser, with two tabs:
   - "Devices": the devices of one channel (see
     [Effects and plugins](#9-effects-and-plugins)).
   - "Clip": the clip editor of the selected clip (see
     [Clip editor](#7-clip-editor)).

   One title row is at the top of the area. On the left, it shows what the
   area shows: the track color, the channel menu, the instrument and the
   effect count ("Devices"), or the track and the clip name ("Clip"). On the
   right are the height buttons "S", "M" and "L", "Hide" and the tabs.

   "Hide", a double-click on the top edge or Ctrl+Shift+D hides the area. A bar
   stays: it shows what is hidden and the name of the channel. Click the bar or
   press Ctrl+Shift+D to show the area again. Each kind of view tab keeps its own
   state and height: Session, Arrangement, Mixer, clip editors, device chains,
   patches and the agent panel. The Mixer and the clip editors start with a
   hidden area. An action that needs the area opens it: a click on a device, a
   jump to a knob, a new track. The selection of a track or a clip does not.

   Click a tab, or press Shift+Tab to switch the tab (while the clip editor
   has the keys, Tab and Shift+Tab select notes). Alt+4 shows "Clip",
   Alt+5 shows "Devices". "Open as a tab" in the title row shows the clip
   editor or the devices as a tab of the view (see [View tabs](#view-tabs)).
   The button "✎ Notes" of the instrument box shows
   the notes of a clip of the track: the open clip, else the first clip.
   Drag the top edge of the area to make it higher or lower. Sounder keeps
   the states, the heights and the tab in the settings. In a window wider than 1600 points, the
   setting "Devices and clip side by side" shows the clip editor and the
   devices (on the right) at the same time. Drag the border between them to
   give one part more room. Sounder keeps the part in the settings.
5. The info view above the status bar: it tells what the control under the
   pointer does. See [Info view](#info-view) below.
6. The status bar at the bottom: the audio device, the CPU load, the
   underruns, the files in progress, the warp renders ("Render… N"), the
   computer keyboard item, the current
   tool, the selection and the last message on the left. The buttons
   "Commands", "Mappings", "History", "Info", "Messages", "Settings" and
   "Help" are on the right. In a narrow window, the texts on the left are cut
   and the buttons stay.

The status bar also shows "Edit keys: …": the place that gets Delete,
Ctrl+C, Ctrl+V and Ctrl+D. This is the place of the last click: the
Session, Arrangement or Mixer view, the clip editor, a selected device, or a
text field. A double-click on a clip opens the editor, but the keys stay
with the view until you click in the editor. Esc leaves a text field.

The Edit menu next to the File menu has Undo, Redo, Copy, Paste, Duplicate,
Select all and Delete. Each item does the same as its key, for the place in
"Edit keys".

The Help menu is the last menu of the row. It opens the cheat sheet of the keys, the Help window, the user
guide and "What's new". See [Keyboard shortcuts](#13-keyboard-shortcuts).

"Clipboard: …" in the status bar shows the copied clips and the copied
device, for example "Clipboard: 2 clips (4 bars) · EQ". Ctrl+V pastes the
clips in the Arrangement view and the device in a device chain. A copy or a
cut in Sounder also puts a short text ("Sounder: …") on the clipboard of the
system: the window system sends Ctrl+V to a program only while that
clipboard has content.

The "?" button next to the view buttons (Session, Arrangement, Mixer) opens
the Help window at the keys of the view.

The computer keyboard item in the status bar, for example
`Keys: C3 · vel 100 → 12 Lead`, shows the octave of the A key, the velocity
and the track that the keys play. Click it, or press Ctrl+Shift+K, to turn the
computer keyboard on or off.

**Keys in scale**: without a MIDI keyboard, you can play only the notes of the project scale. Choose
the scale with "Key" in the transport bar. Then right-click the item and turn on "Keys in scale", or
press Ctrl+Alt+K. The command list and the MIDI window have the switch too.

- The row A to L plays the scale from its root. In A minor, A S D F G H J K L are A B C D E F G A B.
- The row Q to P plays the same notes one octave higher. Z, X, C and V work as before.
- The item shows the scale: `Keys: A minor · C3 · vel 100 → 12 Lead`. C3 is the start of the octave
  that has the root. The piano in the device panel shows the notes of all keys. The keys that are not in
  the scale are grey there.
- The pads of a drum machine stay on their keys. While the keys play a drum machine, also an armed one,
  all their tracks get the notes of the piano keys.
- In the Session view, R is then a note. Use Ctrl+R to record into the selected cell.
- Without a project scale, or with the chromatic scale, the switch is grey and tells the reason. The
  keys are then the keys of a piano.
- The switch is off at the first start. The settings keep it. The project does not.

The keys follow the selection: a click on the header of a MIDI track lets the
computer keyboard and the MIDI inputs play it. This track is the **keys
track**. The selection does not arm the track: nothing records.

- An armed track ("●") plays too. The item then shows it, for example
  `→ 12 Lead + 1 armed`. To hear only the selected track, turn off "●" on the
  other track.
- Older versions armed a MIDI track when you selected it. When you open a project
  of such a version, Sounder turns off "●" on its MIDI tracks. The audio tracks
  keep their arm. Save the project to keep the change.
- To keep the keys on one track, right-click "Keys" and turn on "Pin the keys to
  this track". The item then ends with "(pinned)".
- During an arrangement recording a click does not move the keys. They move
  when the recording ends.
- While a slot records, or a clip has its overdub, the keys play that track.
  Then they go back to the keys track.

A new track selects itself: a track from the "+ Track" menu, the browser, a
duplicate or an AI agent. Its device panel shows at once, for example the pads
of a new drum machine.

The selected track has a frame in its track color in the Session view. A
click on a track header, a click on a mixer strip or the arm of a track
selects the track. The device panel then shows the selected track, and the
Session view scrolls to it. In the mixer you can also select a return track or
the master (see [Mixer](#6-mixer)).

Transport bar, from left to right:

| Control          | Function                                                        |
|------------------|-----------------------------------------------------------------|
| ⏮               | Go to bar 1.                                                    |
| Play             | Start to play, the same as Space. In the Arrangement view: the song from the last stop or your click (see [Start marker](#start-marker)). In the Session view: the clips that played last (see [What plays](#what-plays)). In the Arrangement view, Shift+click always continues from the last stop. While the transport plays, a click does nothing. The button is blue while the transport plays. "Wait" in orange: the engine did not start to play yet, because it is overloaded or the audio output starts. The song plays when the engine is ready. Stop or Space cancels it. |
| Stop             | Stop. Click again to go to bar 1.                               |
| Position         | The play position as bar.beat.tick. While the Session grid plays, it counts on from the song position of the launch. During a count-in it shows the beats that are left ("3…"). |
| Time             | Two small lines: the play position and the song length (the end of the last clip) in min:sec. |
| BPM              | The tempo. While the Session grid plays, it shows the tempo of the grid. Drag the value, or double-click and type it.         |
| Tap              | Tap tempo. Click two or more times in the beat: the tempo is the mean time between the last taps (at most 5). A pause of more than 2 s starts a new count. |
| −3 % +3 %        | Tempo nudge. Hold −3 % to play 3 % slower, hold +3 % to play 3 % faster. The release gives back the tempo. Use it to align Sounder by ear with other music. Warped audio clips play their audio 3 % slower or faster too (with the same pitch), so the whole set moves and the clips stay on the grid. The set tempo and the undo history do not change. |
| N / D            | The time signature: beats in one bar, and the note value of a beat. |
| Metronome        | Turn the metronome on or off.                                   |
| Loop             | Turn the loop on or off. "bar" and "bars" set the first bar and the length of the loop. |
| ●                | In the Session view: record into the selected cell (Ctrl+R). In the other views: start or stop the arrangement recording. See [The record button](#the-record-button). |
| ● Overdub        | MIDI overdub of the armed tracks into the session clips that play. With no armed MIDI track, the keys track records. For one clip only, select the clip in the Session view and use "●" (see [Session view](#4-session-view)). |
| Record ⏷         | "● Record to the arrangement" (in each view) and the options of a recording: count-in, record quantization, overdub, loop passes, punch in and out, open the clip after a slot recording. See [Recording takes](#recording-takes). |
| Capture MIDI     | Make clips of the notes that you played with no recording. See [Capture MIDI](#capture-midi). |
| ● Automation     | Automation recording. While it is on, "Touch" or "Latch" next to it selects the mode. "Re-enable automation" shows when a manual change turned off a lane. |

The File menu also has "Load files…" (Ctrl+I: each file goes into a new
track) and "MIDI…" (the MIDI window). "+ Track" in the Session view adds a
return track.

Channel strip of a track, from top to bottom:

| Control       | Function                                                          |
|---------------|-------------------------------------------------------------------|
| Color bar     | The track color. Select it in the track menu.                     |
| ✕ and name    | Remove the track. Hold the pointer on the name to see the file path. A click on the strip selects the track. A right-click opens the track menu. |
| ●             | Arm an audio track for recording. See "Arrangement view".         |
| Info line     | The number of timeline clips and the storage. For a disk stream, the number of missed samples. |
| CPU           | The processing time of the track as a part of the audio time.      |
| r1, r2 ...    | The send level to each return track in dB. "pre" makes the send pre-fader. Double-click: off. |
| Pan           | The pan position. Double-click: center. Type `L50`, `C` or `R25`. |
| M, S          | Mute and solo.                                                    |
| Fader         | The volume from -inf to +12 dB. Double-click: 0 dB.               |
| Meter         | Left and right levels. The bar is RMS, the colored line is the peak, the white line is the peak hold. The gray line is 0 dB. |

The master strip also has the limiter gain reduction (orange bar).

Other actions:

- Drag audio files from a file manager onto the window to load them.
- Press Space to play, or to stop (when no text field has the focus). In the
  Arrangement view Space is a pause: the song continues from the same place. In the Session view the
  clips play. Shift+Space goes to the start of the section, a second press to the start of the song. See
  [What plays](#what-plays), [Start marker](#start-marker), and [Keyboard shortcuts](#13-keyboard-shortcuts)
  for all keys.
- Press Ctrl+Z to undo the last edit, Ctrl+Shift+Z or Ctrl+Y to redo it. Undo
  works for the timeline, the mixer, the sends, the devices, the instruments,
  the tracks, the scenes, the clip slots, the tempo, the time signature and
  the loop. A drag of the BPM field is one undo step. Undo does not change
  the arm state. A scene launch, the tempo nudge, tap tempo with no edit and
  the external clock change the tempo without an undo step.
  The status bar tells for 6 seconds what changed, for example "Undo: Track color.
  Ctrl+Shift+Z does it again." When an undo or a redo adds a track, Sounder selects this
  track. When it removes the selected track, Sounder selects the track from which you added
  it, or the track above it.
- Click "Messages" in the status bar to see all messages. Errors are red.
  The same message shows once, with the count, for example "(×3)". Select
  "Errors only" to see only the errors.
- Click "History" in the status bar (or press Ctrl+H) to see the undo
  history. See [Undo history](#undo-history) below.

### View tabs

The tab bar at the top of the view works like the tabs of a web browser.
The active tab has the color of the view under it. The other tabs are dim.
The hover text of a tab shows its keys. A ▶ in the tab "Session" or
"Arrangement" shows which of the two plays now.

![The tab bar with five tabs](images/guide-window-tabs.png)
*The tabs of a device chain and of a clip are open. The arrangement plays.*

- "Session", "Arrangement" and "Mixer" are always open. They have no close
  mark.
- You can open more tabs. A tab has a close mark (×):
  - "✎ <clip name>": the clip editor of a clip. Right-click a clip in the
    Session view or on the timeline and click "Open as a tab". Or click
    "Open as a tab" in the title row of the detail area while it shows the
    clip.
  - "<track name> devices": the device chain of a track, a return track or
    the master. Right-click a track header (or a return or master strip) and
    click "Open the devices as a tab". Or click "Open as a tab" in the title
    row of the detail area while it shows the devices.
  - "Agent": the agent panel. Click "Open as a tab" in the agent panel.
  - "◇ <track name> patch": the editor of a Sounder Patch. Click "Open as a
    tab" above the device (see "Sounder Patch"). The name of a patch in a
    rack chain has the name of the chain too.
- While a clip tab is active, the detail area shows the devices. While a
  device tab is active, the detail area shows the clip editor. In a clip tab the
  area is hidden until you open it (Ctrl+Shift+D).
- A clip tab follows the clip editor: open another clip and the tab shows
  it. A device tab follows the channel menu in the same way.
- A tab that an agent opened with the window tools has the violet agent
  mark. The mark goes when you click the tab.
- Drag a tab to change the order. Right-click a tab for "Close", "Close
  other tabs", "Move to the left" and "Move to the right". A middle-click
  closes a tab.
- When the tabs do not fit, they get narrower. Then "»" at the right of the
  tabs lists the tabs that do not fit.
- During a drag of an item (a browser item, a device, a clip or a slot),
  hold the pointer on a tab for 0.4 s: the tab becomes active. Then drop the
  item in that view. A clip from the Arrangement view goes into a Session
  slot as a copy. A slot from the Session view goes onto a track row of the
  Arrangement view (see [Arrangement view](#5-arrangement-view)).
- "☰ Browser" and "?" are at the right end of the tab bar. "?" opens the
  Help window at the keys of the active tab.
- Sounder keeps the open tabs and their order in the settings with the
  window layout, not in the project file. At the next start, the clip and
  device tabs open again only for the same project. A new or opened project
  closes them. A deleted clip or track closes its tab.

| Keys                  | Function                                              |
|-----------------------|-------------------------------------------------------|
| Ctrl+Tab              | Go to the next tab.                                   |
| Ctrl+Shift+Tab        | Go to the previous tab.                               |
| Ctrl+1 to Ctrl+8      | Go to the tab with this number.                       |
| Ctrl+9                | Go to the last tab.                                   |
| Ctrl+W                | Close the active tab (not Session, Arrangement or Mixer). |
| Tab                   | Go to the next main view: Session, Arrangement, Mixer. |

A text field with the focus gets these keys first. While the clip editor has
the keys, Tab selects the next note.

### Again

A command that you did once goes to the next object with one key:

1. Run a command for a clip, for example "Quantize" or a tool of the menu
   "Transform". It can come from a menu, a key or the command palette.
2. Select another clip and press **F4**. The same command runs there with the
   same values. The status bar tells "Again: Quantize on clip Amen 2".
3. Press **Shift+F4** to select the next clip of the track and run the command
   there. In the Session view it is the next slot with a clip below. Press it
   until the status bar tells "No next clip".

Each run is one undo step.

![The Edit menu with the command that F4 repeats](images/guide-window-again.png)
*The Edit menu names the command of F4. "What F4 repeats" is open.*

The Edit menu shows the command that F4 repeats now, for example "Again: Paste clips". Its item
"What F4 repeats" has this list:

| Object | Commands that F4 repeats |
|--------|--------------------------|
| Clips | Paste, duplicate, copy with Ctrl+drag, split, consolidate, crop, duplicate the loop, put on the timeline, gain, transpose, reverse, fades, warp, warp mode, color, quantize audio |
| Notes of a clip | Quantize, humanize, and the commands of the menu "Transform" |
| Tracks | Paste a device, duplicate, arm, freeze, color, convert to the new synth |
| Devices | Duplicate, group into a rack |
| Command palette | The last console line |

Examples:

- **Fill bars with one clip:** copy a clip and paste it (Ctrl+C, Ctrl+V). Each F4 puts the next copy after
  the last one.
- **One gain for many clips:** set the gain of an audio clip. Press Shift+F4 for each next clip of the track.
- **One effect for many tracks:** copy a device and paste it on a track. Press Shift+F4 for each next track.

- F4 does not repeat: move, delete, copy, and the commands of the transport, the views, the
  windows and the files. After one of these, F4 still repeats the command before it.
- A paste goes to the insert marker of the selected track. In the Session view it goes to the selected
  cell. To paste at another place, click there, then press F4.
- For a device, select the next device, then press F4.
- If the command does not fit the selection, the status bar tells what it needs,
  for example "Again: 'Quantize' needs a MIDI clip.", and nothing changes.
- With more than one selected clip, "Duplicate" and the copy with Ctrl+drag use all of them. The other
  commands run for the main clip: the clip whose name the toolbar shows.
- Ctrl+Shift+Right and Ctrl+Shift+Left select the next and the previous clip of
  the track in the Arrangement view. With no selected clip, they select the first
  clip of the selected track after the play position.

### Command palette

Press Ctrl+Shift+P, or click "Commands" in the status bar, to find a command
by its name:

![The command palette with a search text](images/features-palette.png)
*The palette shows the commands that have all words.*

1. Type words of the command, for example `consol` or `export midi`. The list
   shows the commands that have all words, with their keys on the right.
2. Press Up or Down to select a command. Press Enter, or click the command,
   to run it. Press Esc to close the palette.

The list has these commands:

- The commands of the selected clip: open, export MIDI, quantize, crop or
  duplicate the loop, put on the timeline, consolidate, split, duplicate,
  delete. Select a clip first (click its name).
- The commands of the clip editor: quantize settings, step input, draw mode,
  "Generate notes…".
- The commands of the selected track and of the selected device.
- All global shortcuts (see [Keyboard shortcuts](#13-keyboard-shortcuts)).
- With an empty text, the first row is the last command, for example
  "Again: Clip · Quantize" (see [Again](#again)).
- All console commands (see [Console commands](#console-commands)). A console
  command puts its name into the field after `>`. Type the arguments, then
  press Enter. A text that starts with `>` runs as a console line, for example
  `> tempo 128`. A command with an answer (for example `tracks`, `pos` or
  `info`) opens a window with the answer.

### Messages and toasts

A toast is a short message in the view, above the device panel. It tells the
result of an action: a quantize ("Quantize: 12 notes moved"), a capture, a
put on the timeline, a saved preset or kit, an export, an imported MIDI file,
or an error. Errors are red and stay longer.

![A toast under the button Quantize](images/guide-window-toast.png)
*The toast of a quantize shows next to the button.*

- Click "Open" in a toast to open its clip in the clip editor.
- Click a toast without "Open" to see all messages.
- Click "×" to close the toast.

Where the toast shows:

- If you clicked a button or a menu item, the toast shows next to it. An error
  also puts a red frame around the button for half a second.
- If the action came from a key or a drop, the toast shows at the bottom right of
  the view.
- A toast stays in the view. It never covers the device panel, the transport or the
  status bar. In a small window, a long text scrolls in the toast.

Help for actions that do nothing:

- A button that is grey does nothing now. Hold the pointer on it: the tooltip
  and the info view tell why, for example "Paste: no clip is copied. Copy a clip
  first (Ctrl+C)".
- An edit key that does nothing shows a yellow text in the status bar for
  2 seconds, for example "Ctrl+V: nothing to paste. Copy a clip, a slot or a
  device first."
- After an action that removes or replaces something (a track, clips, a slot, a
  scene, a device, an instrument), the toast names it and has an "Undo" link,
  for example "Track "Bass" deleted. · Undo".
- Each error says what to do, for example "Track 3 is gone. Select another
  track."

### Status bar

A warning about the engine load shows at the top right of the window, in the
line of the menus (see [CPU load](#cpu-load)). Its place is always free, so no
control moves.

From left to right: the audio output ("48 kHz · 240": the sample rate and the
block size, the hover text gives the device, the format and the channels), the
CPU load, the underruns, the computer keyboard ("Keys"), the current tool, the
selected object, and the buttons for the windows.

![The left part of the status bar under the info view](images/guide-window-status.png)
*The left part of the status bar. The line above it is the info view.*

A short message (a toast) shows in the view, above the device panel, the info view
and the status bar. It never covers them.

- The current tool shows in yellow: "Draw", "Step input", "MIDI learn: move a
  controller", "MIDI learn: press a button", "MIDI learn: press a button or move a controller" or "Key map: press a key".
- The selected object is the clip in the clip editor ("Clip: Chords · 4 bars"),
  or else the selected track ("Track: Bass").

### Empty views

An empty view tells the next step with its keys: the Session view and the
timeline without tracks, the timeline without clips, the "Clip" tab without a
clip, and a device chain without effects. With no open clip, the "Clip" tab
shows a clip of the selected track: the first full slot, else the first clip
of the timeline.

The Session view without tracks also shows the three newest recent projects
as buttons. A click opens the project. With unsaved changes, Sounder asks
first.

With "Follow" on, the Arrangement view also scrolls to the play head after a
stop or a jump of the stopped play head (for example "go to start"), not only
while the transport plays. A new device in the shown chain is selected and
scrolls into the view.

### What's new

After an update, the "What's new" window shows the five newest changes.
"More…" shows all of them, and the list scrolls. Click "OK" or press Escape to
close it. It opens again only after the next update. The very first start
shows no "What's new": the demo and the info line are the welcome. To see the
list again, open the Help window (F1) and click "What's new".

![The window What's new](images/guide-window-whats-new.png)
*"More…" shows all changes.*

### Check for a new version

At the first start, a line at the bottom left of the view asks: "Check for a new version of Sounder
one time each day?" The line stays until you answer. You can work without an answer.

- "Yes": Sounder checks now, and then at the start on each new day.
- "No": Sounder sends no request, and does not ask again.
- To change the answer, use Settings → General → "Check for a new version at the start".
- To check at any time, open the Help window (F1) and click "Check now". The result shows next to the
  button.

If there is a new version, a line shows "Version 9.9.0 is available" (an example) with these buttons:

| Button                 | Function                                                         |
|------------------------|------------------------------------------------------------------|
| What's new             | Shows the text of the new version.                               |
| Open the download page | Opens the page of the version on GitHub in your browser.         |
| Skip this version      | Shows no line for this version again. The next version shows a line. |
| ×                      | Closes the line. The check of another day shows it again.        |

![The line about a new version over the view](images/guide-window-new-version.png)
*The line about a new version at the bottom left of the view.*

- Sounder downloads and installs nothing. To update, see [Install](#1-install).
- The request goes to `api.github.com`. It has only the program name "Sounder", without its version, and no
  data about you or your computer. As for each web page, GitHub sees the network address of your connection.
- Sounder uses the proxy of the system variables `ALL_PROXY`, `HTTPS_PROXY` and `HTTP_PROXY`.
- Without a network, the check of the start shows no message, and the next try is on another day. The
  check never delays the start or the end of Sounder.
- The console mode, `--mcp`, `--no-audio` and exports send no request.

### Info view

The info view is the line above the status bar. It tells what the control
under the pointer does: the same text as the tooltip. A knob also shows its
value and the mouse gestures. Without a control under the pointer, the info
view tells what the part of the window under the pointer does (transport
bar, browser, view, device panel, status bar).

![A knob under the pointer, its tooltip and the info view](images/guide-window-info.png)
*The info view at the bottom has the same text as the tooltip.*

The info view is always one line, so the views above it do not move. A text of
more lines shows its lines in one line with " · " between them. A long text ends
with "…": put the pointer on it to see all of it.

With the setting "Frame times", the right end of the info view shows the frame
rate of the window and the time of the Sounder code in one frame, for example
"Window: 4 fps · UI 1.3 ms".

Press F2, or click "Info" in the status bar, to show or hide the info view.
Sounder keeps the setting.

### Undo history

The window "Undo history" (Ctrl+H, or "History" in the status bar) lists
the edits of the project, the oldest first. The selected entry is the
current state. Edits in gray and italics are redo steps.

![The window Undo history](images/guide-window-history.png)
*The blue entry is the current state. "Tempo" is a redo step.*

- Click an entry to go back or forward to the state after that edit. Sounder
  does the undo or redo steps one after the other.
- Click "Start" to go back to the state of the opened project.
- Two or more agent calls in a row show as one line "Agent: N calls (last:
  <tool>)". Click the arrow ⏵ to see each call (see
  [Use Sounder with an AI agent](#17-use-sounder-with-an-ai-agent)).
- The history has at most 200 steps. Opening a project clears it.

### Notes

Write an idea down in a few seconds and go on with the work. After a break, see what is open.

1. Press Ctrl+Shift+N at any time. A small field opens at the top right. It shows the place of
   your work, for example "At bar 33 · 5 Bass": the bar that plays (else the start marker, or the
   place where you stopped the song) and the selected track.
2. Type the idea and press Enter. The field closes, and the keys go back to where they were. A
   song that plays goes on.

![The window Notes with open notes](images/features-notes.png)
*The window "Notes" with the places of the notes.*

- Ctrl+Enter saves the note without the place. Esc closes the field without a note.
- In the Session view, a note has no bar while the clips play: the clips have no place in the song.

The button "Notes · 3" at the right end of the top bar shows the number of open notes. Click it, or
press F3, to open the window "Notes". The open notes come first, then the done notes with a line
through the text. "agent" marks the notes of an AI agent.

| Keys                      | Function                                     |
|---------------------------|----------------------------------------------|
| Up, Down                  | Select a note.                               |
| Space                     | Set the note to done, or to open again.      |
| Enter                     | Go to the place of the note. A click on the place does the same. |
| Shift+Enter, double-click | Edit the text. Enter keeps it, Esc leaves the old text. |
| Delete, or the button "✕" of the note | Delete the note, open or done. "Undo" in the message brings it back. |
| Esc                       | Close the window.                            |

- A right-click on a note has the menu: edit the text, set it to done, delete it.
- The place selects the track. While the song does not play, the play position goes to the bar. The
  Arrangement scrolls to the bar and the track. The view does not change.
- The field "Add a note…" at the bottom adds more notes. "Delete all done notes" removes
  all notes with a line through the text.
- The top of the window shows "Last work": the names of the last 5 edits before the last save, the
  newest first. Settings → General → "Show the last work in Notes" turns this line off.
- When you open a project with open notes, the message tells their number: "3 open notes".
- The notes are in the project file, also in its copies and versions. A template has no notes. The
  limit is 200 notes, each with at most 500 characters.
- Undo and redo change no note: an idea stays when you take music back.

### Monitor: Dim, Mono and Ref

The buttons "Dim", "Mono" and "Ref" at the right end of the top bar change only what you hear on the
outputs 1 and 2. The meters, the project, a recording and an export do not change. All three are off at
each start.

| Button | Keys       | Function                                                                  |
|--------|------------|---------------------------------------------------------------------------|
| Dim    | Ctrl+Alt+Q | The output is 12 dB quieter. Right-click: -6, -12 or -20 dB. Sounder keeps this level. |
| Mono   | Ctrl+Alt+M | Both sides play the sum of left and right, as a phone does. A sound that gets quiet has a phase problem. |
| Ref    | Ctrl+Alt+R | You hear a reference (a song that you know) in place of the mix. The next press gives the mix back. |

To compare your mix with a reference:

![The window Reference](images/features-monitor.png)
*The window "Reference" with the picture of the file.*

1. Right-click "Ref". The window "Reference" opens. Click "Choose a file…" and select a WAV, FLAC or MP3
   file of 1 second to 12 minutes. The window keeps the last 5 files.
2. Play your song, then press Ctrl+Alt+R. The reference goes on from its last position. Your song goes on
   without sound. The reference also plays while the song is stopped.
3. Click the picture of the file to set the position. Left and Right move it by 10 seconds.

- "Match the loudness" (on by default): each time you turn "Ref" on, the reference gets the loudness that the
  mix had in the last 3 seconds. If the mix did not play yet, it gets -14 LUFS. The gain is never over 0 dB: a
  quiet reference stays quieter than a loud mix. The line at the bottom shows the values.
- At its end, the reference starts again from its start.
- With "Ref" on, you do not hear the metronome, the count-in, the test tone and the notes that you play: they are
  part of the mix. A preview of the browser sounds on top of the reference.
- A try of a sound and a recording need the song. They turn "Ref" off, and a message tells it. "Stop all sound"
  also turns it off.
- "Dim" and "Mono" also change the reference, the metronome and the previews. They do not change the cue output
  (outputs 3 and 4).
- If Sounder cannot read the file, a message tells it and "Ref" goes off.

**Listening time.** Ears get tired, and then a mix gets too loud and too bright. Sounder counts the time with sound.
A silence of 5 minutes starts the time again. The hint of "Dim" always shows it. After 60 minutes, the time also shows
next to "Dim", for example "1:12". Nothing else happens. Settings → Audio → "Show the listening time after" sets the
time (45, 60 or 90 minutes) or "Off".

### Mappings: MIDI learn and key map

Sounder connects MIDI controllers and computer keys to controls:

- **MIDI learn**: right-click a knob, a fader, a pan control, a send, a mute or solo
  button, a scene, a clip slot or a [program button](#buttons-of-the-program), then click
  "MIDI learn". Move a controller or press a button on your MIDI device.
- **Key map**: right-click the same controls, then click "Map computer key".
  Press a key on the computer keyboard. Letters, digits, the function keys
  and other keys without Ctrl, Alt or Shift are possible. Esc stops the wait.
- **Map mode**: click "Map mode" in the MIDI window. The device knobs with a
  MIDI target get a blue frame. Click a knob (the frame becomes yellow), then
  move a controller. Map more knobs the same way. Click "Map mode" again to
  stop.

All parameters of the instruments, the effects, the MIDI effects, the modulators and the
CLAP and VST3 plugins have MIDI learn, also in a rack chain:

| Control | What you connect |
|---------|------------------|
| Knob, slider, fader | A controller (CC) goes over the full range. |
| Switch, list, M, S | A controller goes over all values. A note or a transport button gives the next value at each press. After the last value comes the first one. |
| Handle on a picture | The menu has an item for each value that the handle moves, for example "MIDI learn: Cutoff" and "MIDI learn: Resonance". |
| Envelope, wave or filter picture of a synth | The same: one item for each value. |
| Macro of a rack | A controller moves all knobs of the macro. |
| Plugin | Right-click a knob in its box, or a slider in the window "Parameters…". |

A button that sends a controller (CC) is on while its value is 64 or more. If a button of
your device must turn a switch on and off, set the button to "toggle" or to a note in the
software of the device.

A control without "MIDI learn" in its menu is not a parameter: a file, a sample, a preset, a
step or a note of a pattern, a cable, a zone, the levels of the chains of a rack, the ⏻ of a device,
"Listen" and "Solo" of an effect. To move the level of a chain, map a macro to a device in it.

A mapped key acts in all views when no text field has the focus:

| Target                         | A press of the key                         |
|--------------------------------|--------------------------------------------|
| Scene, scene up, scene down, selected scene | Launches or selects the scene, as a MIDI button. |
| Clip slot                      | Launches the clip (a short press).         |
| Mute, solo, switch             | Switches it on, the next press switches it off. |
| List of values                 | Sets the next value. After the last value comes the first one. |
| Knob, fader, pan, crossfader   | Sets the highest value, the next press the lowest value. |

A mapped key goes to its mapping first: the shortcuts and the computer
keyboard piano do not get it. Thus a mapping for the key A stops the piano
note of that key.

![The window Mappings with three keys](images/guide-window-mappings.png)
*Buttons of a MIDI keyboard play and stop. Four keys have a target. Sounder waits for a MIDI controller for a volume.*

The knobs show their connections under the name, for example `CC 74` or
`Key Q`. Buttons, sliders and handles show a small dot in the corner: rest the pointer on it
to see the connection. The window "Mappings" (Ctrl+Shift+M, or "Mappings" in the status
bar) lists all MIDI connections and key mappings with their targets. Click
✕ to remove one. While Sounder waits for a controller or a key, the window
tells which target waits, and the status bar button shows "Mappings …".

The project file keeps the MIDI connections and the key mappings of knobs, faders,
scenes and slots. A removed track removes its mappings.

#### Buttons of the program

You can play, stop and record with the buttons of your MIDI keyboard. Right-click a
button in the transport bar, then click "MIDI learn" and press the button on your
device. "Map computer key" connects a key in the same way.

| Program button | Right-click on | Function |
|----------------|----------------|----------|
| Play | ▶ Play | Play as a click on "▶ Play" does in the shown view. While the song plays, nothing. |
| Stop | ■ Stop | Stop. A press while the song is stopped goes to the start. |
| Play / Stop | ▶ Play, ■ Stop | One button for both, like Space. |
| Record | ● | The same as ● and Ctrl+R. See [The record button](#the-record-button). |
| Back to the start | ⏮ | Go to bar 1. |
| Loop, Metronome | Loop, Metronome | On or off. |
| Tap tempo | Tap | One tap. |
| Undo | History (status bar) | Undo the last edit. |
| Previous track, Next track | – | Select the track above or below. |

The window "Mappings" shows all of them in one table. Click a cell to connect a button
or a key, and click ✕ to remove it. "Previous track" and "Next track" are only there.

These mappings hold for **all projects**: the settings keep them, not the project file.
If a project uses the same controller, note or key for a control of its own, the control
of the project acts, and the program button waits. The window "Mappings" tells it.

A button of a MIDI device can send:

- A controller (CC). Sounder acts when the value goes to 64 or more. The release does
  nothing. A button that sends 127 at each press and no other value acts at each press.
  Set the button to "momentary" on your device. A button in the mode "toggle"
  sends 0 at each second press, so Sounder acts only at each second press.
- A note. The note then plays no instrument.
- A MIDI Machine Control message (MMC), for example Play, Stop or Record.
- MIDI Start, Stop or Continue. From the port with "Follow clock", these messages and
  MMC Play, Stop and Pause belong to the clock: they are no buttons.

Scenes, slots and locators take the same messages. Knobs, faders, M and S take only
controllers. The press that connects a program button does not run it.

### Right-click menus

Use the right mouse button to add and remove tracks, instruments and effects.
The menus are the same in the Session view, the Arrangement view and the
mixer. Each change is one undo step: Ctrl+Z puts it back.

A menu entry shows its keys or its mouse gesture at the right side, for example "Ctrl+D" or
"Double-click". The keys act on the selected object: click the object first. For an entry of a
device picture, keep the pointer on the picture. An entry without keys has none, or its keys act at a
different place: "Paste here" pastes at the pointer, Ctrl+V at the insert marker.

![The menu of a track header](images/guide-window-track-menu.png)
*The menu of the track "Kick" in the Arrangement view.*

| Right-click on                  | Menu                                                     |
|---------------------------------|----------------------------------------------------------|
| A track header or a track strip | Add automation (Arrangement view), add an instrument or an audio track next to this track (see [Add an instrument](#add-an-instrument)), duplicate the track, rename it, save it as a preset, select its color, move it to a group ("Routing"), show its instrument, freeze it or bounce it to a new track (MIDI track), open its devices as a tab, delete the track. |
| The name of the instrument (track header, mixer strip) | Show the instrument, replace it, add another instrument on a new track. |
| The empty area of a view        | Add an instrument, an audio track or a return track at the end. In the Session view and the mixer, this is the area right of and below the tracks. In the Arrangement view, it is the area below the last track. The button "+ Track" has the same menu. |
| The instrument box (device panel) | Replace the instrument, remove it, copy it to another MIDI track ("Copy instrument to": the copy has the same sound, samples and racks), show the plugin window. |
| An effect box (device panel)    | Insert an effect before or after it, replace it, bypass it, move it left or right, show the plugin window, remove it. |
| The empty part of the device chain | Add an effect at the end of the chain.                |

- A MIDI track without an instrument plays no sound. It sends its notes only
  to the MIDI output (switch "MIDI out" on in the mixer). Add an instrument
  later with "Set instrument…" in the device panel or in the menu of the name
  "No instrument" in the track header.
- To rename a track, double-click its name in the track header, in the mixer strip or in the
  band of a group, and type the new name. Enter, Tab or a click outside keeps the name. Esc or
  an empty text leaves the old name. While the field is open, the keys go into the text: they play
  no notes. "Rename…" in the menu opens a window for the same task. Return tracks and
  the master keep their names.
- A duplicate track has the name of the original track with the next free number: the copy
  of "Bass" is "Bass 2". It has copies of the clips, the clip slots, the devices,
  the automation and the sends. It comes directly after the original track
  and is not armed.
- "Save track as preset…" saves the track for other projects (see
  [Track presets](#track-presets)).
- A new instrument starts with its default values. The automation lanes
  and the MIDI learn connections of the old instrument are removed.
- A delete of a track asks for no confirmation. Undo is the protection.
- A click on a track header (or a mixer strip) selects the track. The
  device panel shows the selected track. The Delete key removes the
  selected track (in the Arrangement view only when no clip is selected).
  Ctrl+T and Ctrl+Shift+T add the new track after the selected track, in the same group.

### Add an instrument

While you arrange, you can add an instrument next to the track that you work on:

1. Right-click the track header and click "Add instrument…", or select the track and
   press Ctrl+Alt+I. The button "+ Track" adds at the end of the project.
2. Type a part of a name, a sound or an instrument, for example "bass" or "supernova pad".
3. Press Enter, or double-click a row. Esc or a click outside closes the window and adds nothing.

To hear a sound in the song before you choose it (a **try**):

1. Select a row with Up, Down or a click. Press Space, or click "▶" in the row. Without a search text,
   Space works at once. In a search text, Space is a space until you select a row.
2. Sounder adds the track and plays a short phrase: one note, a chord for a pad, or three pads of a drum
   kit. The song plays on. The title shows "Trying: …".
3. Play the sound with the keys A to L. Press Space again to hear the phrase again. Up or Down, then
   Space, puts another sound on the same track. Click the search to type again.
4. Press Enter to keep the sound of the row: one undo step. Press Esc, or click outside, to take the sound
   back: the project, the undo steps and the redo steps are as before.

![The window Add instrument during a try](images/guide-window-add-instrument.png)
*A try of the sound "Warm Pad": the title names it.*

In the window "Replace instrument", a try changes the instrument of the track, and Esc gives the old
instrument back. A try is not a part of the project until you keep it:

| Act during a try | Result |
|------------------|--------|
| Save, export, render, freeze, start of a recording, redo, or a call of an agent | The try ends first, and a message tells it. |
| Undo | Only the try goes away. |
| Another edit, for example a knob of the new sound | Sounder keeps the sound as its own undo step, then does the edit. |
| Close the window or open another project | The try ends. |

You cannot start a try during a recording.

The title of the window tells the place, for example "Add instrument · after 6 Bass · in Drum bus".
The Up and Down keys select a sound, and Tab goes to the next part of the list:

| Part | Content |
|------|---------|
| Usual | The default MIDI track, the last sounds that you used, each instrument with its default sound, and "No instrument". |
| Tracks | The track presets. |
| Drum kits | The kits for the drum machine. |
| One part for each instrument | Its default sound and its presets. |
| Plugins | The CLAP and VST3 instruments. |

The place of a new track is the same for the menus, the shortcuts, a track preset, a file, the console
and an AI agent:

| Current track | The new track |
|---------------|---------------|
| A track outside a group | Directly after it. |
| A track in a group | Directly after it, in the same group. |
| A group track | The last track of the group. A folded group unfolds. |
| No track | At the end. |

The new track is selected, and the keys play it. In the Arrangement, a time selection moves to the new
track with the same times: press Insert to make a clip of this length. In the Session, the same scene
is selected on the new track. One Ctrl+Z removes the track and selects the track from before.
To take a track out of its group, use "Routing" → "Move to group" → "No group".

**Replace an instrument.** Right-click the name of the instrument in a track header and click "Replace
instrument…", or click "Replace…" in the device panel. The same window opens, and Enter replaces the
instrument of this track. A click on the name shows the instrument.

### Browser

The browser shows all things that you can add, in one list with a search
field. Drag its right edge to make it wider. The browser takes the full height
of the window at the left. The line at its bottom tells where an item goes.
While no row is selected, the line is one line, so the list gets the room.

![The browser with a search](images/features-browser.png)
*A search in the browser. The line at the bottom tells what a double-click does.*

| Section       | Items                                                              |
|---------------|--------------------------------------------------------------------|
| Favorites     | The items that you marked (right-click → "Add to favorites"). A favorite has a ★. |
| Recent        | The items that you added last, the newest first.                   |
| Instruments   | Synth, Sampler, Drum machine, Instrument rack, Synth (classic). The Sounder synth plugins are in the subgroup "Sounder synths". They are part of the program. |
| MIDI effects  | Arpeggiator, Chord, Scale, Note length, Velocity, Random.          |
| Audio effects | EQ, Compressor, Delay, Reverb, Filter, Utility.                    |
| Plugins       | The CLAP instruments and effects, with the vendor.                 |
| Presets       | The factory presets and your presets, in one group for each device. Presets with tags are in one group for each category (the first tag), for example "Synth · Bass". |
| Patches       | The Sounder Patch instruments and effects (the presets of the two Sounder Patch devices), in groups of the kind and the first tag, for example "Instruments · Keys". The search finds `instrument`, `effect` and the tags. See "Sounder Patch". |
| Tracks        | The track presets of Sounder and your track presets (see [Track presets](#track-presets)). |
| Drum kits     | The kit files of Sounder and of your folders.                      |
| Samples       | The audio and MIDI files of Sounder (the demo).                    |
| Wavetables    | The factory wavetables of Synth v2, in groups. Double-click or drag one onto a track with Synth v2: oscillator 1 plays it. |
| Your folders  | One section for each folder in the settings, with its subfolders.  |

Sort the lists: the menu "Sort" over the list has the order of the rows in all sections.
The settings keep your choice.

| Order       | Result                                                                |
|-------------|-----------------------------------------------------------------------|
| Name        | A to Z (the default). "Kick 2" comes before "Kick 10". Upper and lower case are equal. |
| Most used   | The items that you added most often come first. The rest is A to Z.   |
| Last used   | The item that you added last comes first. The rest is A to Z.         |
| By type     | The audio effects by their task: EQ and filters, dynamics, drive, modulation, time, space, tools, modulators. Factory presets come before your own. The files are A to Z, but "Kick 10" comes before "Kick 2". |

- The groups (the device of a preset, a subfolder) stay together, and the order sorts them too. In
  "Most used", a group has the sum of the uses of its items. The items without a group come first.
- "Init" presets have no special place. In "Name" they are under I.
- "Candidates" keeps the order of your adds, and "Recent" has the newest item first.
- In a search, the better results come first in each section: first the full name, then a word of the name,
  then a word of the group or a tag, then a part of a word. The section with the best result is the first one. The menu sorts the results that fit equally.
- A use is an add to the song: a double-click, Enter, a drag, a choice in the window "Add instrument", an effect
  of a "+" menu, or a tried sound that you keep. A preview is not a use. The adds of an agent through the
  MCP tools and the adds in the console do not count.
- A use does not move the rows at once, so the next row stays under the pointer. The list takes the new
  counts after a change of the search, a choice in the menu, "⟳", another project or a restart, and when
  the browser shows again.
- The counts stay on this computer, in the settings file, for at most 500 items. A full list loses the items with
  the fewest uses. To remove all counts, click "Reset the use counts" in the menu. The message has an "Undo".
- The browser in its own window has the same order. The window "Add instrument", the console and
  the MCP tools keep their own order.

Use an item:

- Double-click: add the item. An instrument makes a new MIDI track, so a
  second instrument never replaces the first one. To replace the instrument
  of a track, drag the instrument onto the name of the old instrument or use the hot-swap. An effect or a
  preset goes to the chain that the device panel shows. A preset of another instrument makes a new track. A kit goes to the drum
  machine of the selected track, else to a new drum machine track. A sample
  goes to the sampler, to the first free pad of a drum machine, or to the
  first empty slot of an audio track. With no selected track, the item makes
  a new track.
- Drag the item and drop it. For an instrument the rule is: a row or a header adds a track, the
  instrument itself is replaced.

  | Drop on                     | Result                                          |
  |-----------------------------|-------------------------------------------------|
  | A track header, a mixer strip or a timeline row | An instrument makes a new track after this track, in the same group. A preset of the same instrument loads. A MIDI track without an instrument gets the instrument. Other items: the same as a double-click with this track. |
  | The name of the instrument (track header, mixer strip) | An instrument or its preset replaces the instrument. |
  | A device box (left or right half) | An effect goes before or after the box.   |
  | The instrument box          | An instrument replaces it. A preset, a kit or a sample loads into it. An effect goes into the chain at the drop line. |
  | The "+" at the end of the chain | An effect goes to the end of the chain.     |
  | A clip slot                 | A sample loads into the slot. An instrument: as on the track header. |
  | A drum pad                  | A sample loads into the pad. An effect goes into the chain of the pad. |
  | A rack chain or a pad chain | An effect goes into the chain (on a device: before it). An instrument or a sample goes into a chain of an instrument rack. |
  | The empty area of a view    | A new track with the item.                      |

  During a drag, each place that takes the item has a thin frame. The place
  under the pointer has a strong frame, and a label next to the pointer tells
  what the drop does, for example "Add EQ to the end of 3 Bass". A place that
  does not take the item has a red frame, and the label tells why, for
  example "Arpeggiator is a MIDI effect: 3 Bass cannot take it". Between two
  device boxes, the boxes move apart where the item goes.

  After the drop, a message tells the result, for example "EQ added to the end
  of 3 Bass", with an "Undo" link. A new device is selected in the device
  panel. A drop where nothing takes the item shows a message with the places
  that take it. A drop back on the browser does nothing.
- Drag a device from the chain to the line "User presets: drop a device here"
  at the top of the browser (it shows during the drag): Sounder asks for a
  name and saves the device as a user preset.
- Right-click: add to the selected track, add to a new track, preview, add
  to or remove from the favorites.
- Preview of presets: turn on "Preview". A click on a preset of an instrument lets you hear it in the
  song (a try, see "Add an instrument"). Without "Preview", select the preset and press Space. A preset
  of the instrument of the selected track plays on that track. A preset of another instrument gets a new
  track. The area under the list shows "Trying …": press Enter or click "Keep" to keep the sound, press Esc
  or click "Back" to go back to the sound from before the first preview. Many previews in a row are one
  undo step. A preset of an effect has no preview. A double-click on a preset of another instrument makes
  a new track with that instrument and the preset. The instrument of the selected track stays.
- Tags: type a tag (for example `bass`, `warm` or `mpe`) in the search field
  to see the presets with that tag.
- Type in the search field (Ctrl+F) to show only the items that contain all
  words. The search also finds the device of a preset and the folder of a
  sample, for example `bass sketch` or `drums kick`.
- "⟳" reads the folders and the presets again. Sounder also does this after
  a preset save and when the folders or the plugins change.
- During a search, the line over the list shows the number of
  results. With no result, a text names the most used tags, for example "No
  item for 'zz'. Try a tag: bass, lead, pad".
- Each row starts with a colored badge of its kind: INST (instrument), MIDI
  (MIDI effect), FX (audio effect), PRE (preset), TRK (track preset), KIT (drum kit), WAV (audio
  file), MID (MIDI file).
- Hold the pointer on an audio file for 0.5 s: a card shows its length, its
  sample rate, mono or stereo, a tempo guess, a waveform and its loudness (the
  loudest 0.4 s, in LUFS). Sounder reads
  the file in the background (files up to 64 MB). On a preset, the card
  shows the device, the tags and who made it (Sounder or you).
- The line at the bottom of the browser tells what a double-click (or Enter)
  does with the selected item, for example "Make a new MIDI track with
  Supernova". For a selected audio file it also shows the waveform.
- The search and the folder tree keep their own open sections and scroll
  position, so a search does not open all your folders.
- The search text, the selected row and the "Preview" switch come back at the
  next start: the list scrolls to the row, and no sound plays. A row whose file is
  gone gives no selection.

#### Track presets

A track preset is a track that you can use in each project. It has the
instrument, the devices and the racks, the color, the volume, the pan, the
sends and the routing. It has no clips and no automation.

- Save: right-click a track (its header or its mixer strip) → "Save track as
  preset…", and give a name. A preset with the same name is replaced. The files are in
  `presets/tracks` in the data folder (`.soundertrack`).
- Use: double-click the preset in the section "Tracks" of the browser. The new
  track goes to the end. Or drag it to a track: the new track goes after it.
- Sends go to the return tracks with the same names. The output, the inputs
  and the side-chains go to the tracks with the same names. What this project
  does not have is left out, and a message names it.
- Samples stay in their files, as in other presets: the preset has their
  paths. Do not move or delete the files.
- Default MIDI track: right-click a preset of a MIDI track → "Use as default MIDI
  track". Then Ctrl+Shift+T, and "Default: …" in the window "Add instrument", add this
  track. "Back to the factory default MIDI track" in the same menus gives a
  track with Synth again.
- Factory presets: "Hardcore kick", "Breakbeat bus" (a group track: set the
  output of the drum tracks to it), "Lo-fi drums", "Acid bass", "Hyper lead" and "Wide pad".

Keys of the browser:

| Key                         | Result                                                 |
|-----------------------------|--------------------------------------------------------|
| Ctrl+F                      | Go to the search field.                                |
| Enter or Down in the search | Select the first result and give the keys to the list. |
| Up, Down                    | Select the row before or after. With "Preview" on, the row plays. |
| Ctrl+Up, Ctrl+Down          | Go to the next row without a "✓": a sound that you did not hear. |
| Enter                       | Add the selected item (the same as a double-click).    |
| Space                       | Play a sample or a kit, or load a preset and play a note. |
| Right, Left                 | Add the selected row to the candidates ("◆"), or remove it. |
| Shift+Right                 | Compare the candidates, or show the full list again.   |
| Esc                         | Go one step back: the try, the compare, the hot-swap of a sample. Then give the keys back to the views (Space plays again).   |

A click in the list also gives the keys to it. A click in another part of
the window gives them back. The status bar shows "Edit keys: browser" while
the list has the keys. For example, to add Supernova: Ctrl+F, type
`supernova`, Enter, Enter.

Own window: "Window" at the top of the browser shows it in its own window,
for example on a second screen. "Dock", or a close of that window, puts it
back at the left. In its own window the list always has the keys. A drag
from that window into the main window does not work: use a double-click or
Enter there.

Preview:

- Turn "Preview" on. Then a click on a sample plays it once, and a click on a
  kit plays its first sample. The preview goes to the master output, a bit
  quieter than the mix, and does not change the project.
- Go through a list with one key for each sound: click the first row, then press
  Down. The new row plays when the selection rests on it for 0.15 s. Hold Down
  to scroll without sound: the row where you stop plays. A preset of an
  instrument plays as after a click (see "Preview of presets" above). At the end
  of a search, Enter or Down in the search field plays the first result.
- All previews have the same loudness, so a loud file does not seem better than a
  quiet one. Sounder measures the loudest 0.4 s of each file and changes the level
  of the preview by -24 to +18 dB. The peak is at most 0.7 of full scale, so a
  file with one high peak can be quieter than the others. The file and a loaded
  sample do not change. Off: Settings → Audio → "Preview at equal loudness", or
  `preview loudness off` in the console. A preset keeps its own level.
- A "✓" at the right end of a row marks a sound that you heard in this run of
  Sounder. Ctrl+Down and Ctrl+Up go to the next row without a mark. With no such
  row, the line at the bottom tells it, for example "All 48 rows are heard.", and the
  selection stays. To remove the marks, right-click a row → "Clear the heard
  marks", or use the command "Clear the heard marks" of the command palette
  (Ctrl+Shift+P). Settings → General → "Mark the heard sounds" turns the marks off:
  then Ctrl+Down stops at each row with a sound.
- "■" stops the preview. A new preview stops the last one with a short fade.
- A file that streams from disk (longer than the stream setting) has no preview.

Candidates: put the good sounds aside, then decide among a few:

1. Go through a list with Down. Press Right on each good row. The row gets the mark "◆",
   and the section "Candidates" at the top of the browser shows it. Left removes the row.
   A right-click on a row has "Add to candidates" and "Remove from candidates" too.
2. Press Shift+Right, or click "Compare". The browser shows only the candidates, and the
   selected one plays, also with "Preview" off.
3. Press Down and Up to hear them. After the last row comes the first one. "2 of 5" shows
   the place of the row.
4. Press Left on the weaker sound: it goes out, and the next one plays. Do this until one
   is left.
5. Press Enter to use the row. This also ends the compare. Esc, or Shift+Right again, ends
   the compare without a choice. The full list comes back with the row from before.

![Two candidates in the browser](images/guide-window-candidates.png)
*"Compare" shows only the two candidates. The mark "✓" shows a sound that you heard.*

- Each item of the browser can be a candidate. The limit is 32.
- The candidates are not in the project. They stay after a restart and in each project,
  until you remove them. "Clear" removes all. The message then has an "Undo".
- The search does not hide the candidates. A new search ends the compare.
- A candidate whose file or folder is gone shows no row. It comes back with the folder.
  "Clear" removes it too.
- During the hot-swap of a drum pad or of the Sampler, the compare puts each candidate in
  its place in the song (see below). It shows only the samples. During the hot-swap of a
  device, it shows only the items that fit there. "+2" means that 2 more candidates do not
  fit. They stay candidates.
- An agent can add candidates: ask for "five kicks that fit this bass", then compare them.

Hot-swap:

- To choose from a list with a search, click "Replace…" next to "⇄" in the title bar of the
  instrument (see [Add an instrument](#add-an-instrument)).
- Click "⇄" in the title bar of a device or of the instrument. The browser
  shows "Hot-swap: <name>". The next double-click replaces the device, or
  loads a preset of the same device into it. "Cancel" stops the hot-swap.
- For a drum pad and for the Sampler, the hot-swap tries samples in the song (see below).

Try samples on a drum pad while the song plays:

1. Click "⇄" next to the name of the pad in the pad editor, or right-click the pad →
   "Hot-swap sample". For the Sampler, click "⇄" in its title bar. The browser shows
   "Hot-swap: pad 1 of 3 Drums", and the list gets the keys. The walk starts at the
   selected sample. If no sample is selected, the list goes to the sample of the pad.
2. Press Down and Up. With "Preview" on, each sample goes into the pad when the selection
   rests on it for 0.15 s. Without "Preview", press Space.
3. The pattern plays the new sample from the next hit. The transport, the other pads and
   the effects go on. A hit of the old sample that still sounds ends with a short fade.
   While the transport stops, you hear one hit. Space plays the hit again.
4. Press Enter, or click "Keep", to keep the sample: one undo step, for example "Sample
   amen_kick_03 on pad 1 of 3 Drums". This also ends the hot-swap.
5. Press Esc, or click "Back", to get the old sample back. The hot-swap stays on for
   another walk. Press Esc again, or click "Cancel", to end it. During a compare of the
   candidates, the second Esc ends the compare and the third one the hot-swap.
6. To decide among a few samples, press Right on each good one and then Shift+Right (see
   "Candidates" above).

![The hot-swap of a drum pad](images/guide-window-hot-swap.png)
*The hot-swap tries "ride" on the first pad. "Keep" uses it.*

- During this hot-swap the browser and its search show only samples.
- Only the file changes. The level, the tune, the envelope, the choke group and the
  effects of the pad stay. A pad with a synthesized voice gets the voice "Sample", and Esc
  gives the voice back.
- The area under the list shows the sample, the pad, and the difference of the loudness,
  for example "3.2 dB louder than kick_01". Sounder does not change the level of the pad:
  a louder sample often seems better.
- A MIDI file, a file that does not load, and a file that streams from disk give no try.
  The area under the list tells the reason, and the last sample stays.
- You can select another track during the hot-swap. The rules of a try apply (see the
  table in [Add an instrument](#add-an-instrument)): a save has the old sample.

## 4. Session view

The Session view is a grid. The tracks are the columns, the scenes are the
rows. Each cell is a clip slot. The first column has the scene buttons. The
last row has a stop button (■) for each track.

![The Session view with clips that play](images/features-session.png)
*The Session view: tracks in columns, scenes in rows.*

A project with tracks always shows at least 8 rows. The rows under the last
scene are free rows: their scene button shows only the row number. A free
row becomes a scene when it gets a clip (a new clip, a recording, a paste,
a moved clip or a dropped file) or when you click its scene button. The free
rows above it become scenes too. Thus a song from the Arrangement view (no
scenes) has slots to fill under each track, and the project file gets no
empty scenes that you did not ask for. A project without tracks shows the
keys to add tracks in the middle of the grid area.

### Toolbar and grid

The toolbar has groups: the launch grid with launch and stop, the record
button, the scene buttons and the track button.

| Control              | Function                                                     |
|----------------------|--------------------------------------------------------------|
| Launch grid          | The global grid for launches and stops: None, 1/16, 1/8, 1/4, 1 bar, 2 bars, 4 bars. The default is 1 bar. |
| ■ Stop all clips     | Stop the session clips of all tracks at the next grid step. The scene follow action stops too. Then nothing plays, and the transport stops. |
| Back to the Arrangement | Stop all session clips now and play the arrangement again, from the song position (Ctrl+B). The button is on only while the grid has the tracks. |
| ● Record to the arrangement | Record the clips that you launch into the arrangement. Click again to stop. The "Record ⏷" menu of the transport bar has the same item. |
| + Scene              | Add a scene at the bottom (Ctrl+Shift+I). A new project (Ctrl+N) starts with one scene. |
| Capture scene        | Capture and insert scene: a new scene below the selected scene gets a copy of each clip that plays now. |
| Scene keys           | The keys for the scenes, and MIDI learn for the buttons "launch the selected scene", "scene up" and "scene down". |
| ▶ In order (over the scenes) | Play the lines in order (see [Lines make the song](#lines-make-the-song)). |
| Make song (over the scenes) | Copy all lines into the arrangement (see [Lines make the song](#lines-make-the-song)). |
| + Track              | Add an instrument, an audio track or a return track at the end (the same menu as a right-click on the empty area). |
| Mixer row            | Show a row under the grid with a small volume slider and a pan slider for each track column. Right-click a slider for MIDI learn. Double-click: 0 dB for the volume, the center for the pan. Sounder keeps the switch in the settings. |
| Track header         | Click: select the track. Double-click the name: rename the track. Right-click anywhere on the header, also on the drag handle ⠿: the track menu (see [Right-click menus](#right-click-menus)). |
| Level meter (track header) | The narrow bar at the right edge: the peak level of the track, on the scale of the mixer meters. It shows from a height of 48 points. |
| ● M S (track header) | Arm, mute and solo the track. Ctrl+click "S": solo this track only. Ctrl+click "●": arm one more MIDI track. Right-click "M" or "S": MIDI learn. The Arrangement view and the Mixer have the same buttons, colors and hints. |
| ■ (last row)         | Stop the session clip of this track at the next grid step.   |

### Clip slots

Work in three steps: click "+ 4 bars" in an empty slot and draw the notes. Click
another empty slot, click "●" in the transport bar and play: the other clips of the
line play while you record. Click ▶ of a clip to start or stop it. A row of the grid is a **line**: the
clips that play together, for example the intro or a verse. A line is a scene.

**Length of a line.** The small text under the scene name ("4 bars") is the length
of the line. New clips and recordings get this length.

- Click the text to change it: "Longest clip", or 1, 2, 4, 8, 16 or 32 bars. The
  scene menu has the same list under "Length and repeats". One Ctrl+Z takes a change back.
- "Repeats" in the same menu tells how many times the line plays in order and in the song (×1 to
  ×8). The text then shows it: "4 bars ×2".
- "Longest clip" is the default. The line has the length of its longest clip, in whole
  bars. An empty line has 4 bars.
- A length that you set stays, and its text is brighter. It cuts no clip: a clip
  that is longer than its line keeps all its bars and plays to its own end.

All slots have the same size and look. Each slot has a launch area on the
left and a body on the right. A full slot has the clip color, the clip
name, its length, the note or step picture of a MIDI clip and the state mark. An empty
slot is a dim plate with a thin border.

Each slot names its content in small text: "MIDI" or "Audio" under the launch mark of a clip,
and "Empty" in an empty slot. A slot of a group has no text: a group has no clips.

| Part of a full slot   | Mouse                                                       |
|-----------------------|-------------------------------------------------------------|
| Launch area (left, ▷ ◌ ▶ ■ ●) | Click: launch the clip. Click a clip that plays: it stops at the next grid step. Click a clip that waits: the launch is canceled. (See the launch modes for clips with another mode.) |
| Clip name (right)     | Click: select the slot (white frame). Double-click: open the clip editor. Drag to another slot: move the clip. Ctrl+drag: copy the clip. Right-click: the slot menu. |
| Length ("4 bars")     | The length of the clip. "2 bars ×2": the clip is shorter than its line and plays two times in it. "2 bars, once": the clip does not loop. |
| Repeat button (right end of the second line) | A ring: the clip repeats. An arrow to a line: it plays one time. "×3": it plays 3 times in the line. Click: change between "repeats" and "one time". See [Repeat a clip in its line](#repeat-a-clip-in-its-line). |
| Thin line (lower edge) | The part of the clip that is over, while it plays. |

The button of an empty slot shows under the pointer and in the selected slot. A click on the
other part only selects the slot: it makes no clip and starts nothing.

| Part of an empty slot | Mouse                                                       |
|-----------------------|-------------------------------------------------------------|
| ■ (left)              | Stop the clip of the track at the next grid step.            |
| Empty                 | Select the slot and its line. Then "●" in the transport bar, Ctrl+R or R records into it, and N makes a clip. |
| + 4 bars (MIDI track) | Make an empty MIDI clip with the length of the line and open it: the piano roll, or the step view for a drum machine. All bars of the clip are in view in the piano roll. |
| + file… (audio track) | Load an audio file or a MIDI file into the slot.             |
| All of the slot       | Drop target for clips, files and browser items. Right-click: the slot menu. |

Hold a dragged clip, line or browser item at an edge of the grid to scroll the grid.
A clip that you drag onto a full slot replaces its clip. An audio clip can
go only to an audio track, a MIDI clip only to a MIDI track.

An audio loop with warp gets a length of whole bars when it loads, if its length is
less than 4 % from whole bars. Then it stays together with the other clips.

The menu of a full slot:

| Item | Function |
|------|----------|
| Edit | Open the clip editor. |
| ● Overdub (MIDI) | Record more notes into this clip while it plays. |
| Length | 1 to 32 bars. A MIDI clip keeps the notes after a new end. An audio clip changes its speed with warp. |
| Loop | How often the clip plays (see [Repeat a clip in its line](#repeat-a-clip-in-its-line)). |
| Rename…, Color | The name and the color of the clip. |
| Copy, Paste | The clipboard of the slots. |
| Duplicate to line N | Put a copy into the next line that has a free slot there. The text names the line. "Duplicate to new line N" adds a line at the end. It replaces no clip and moves no line. |
| Delete | Empty the slot. |
| To the arrangement, at the end or at the play head | Copy the clip to the timeline (see [Into the arrangement](#into-the-arrangement)). |
| More | Launch mode, "Launch settings…", MIDI learn, "Map computer key", warp (audio), "Open as a tab", "Freeze track to audio" and "Put on timeline" (MIDI), "Copy from the Arrangement", "Load another file…" and "Cut". |

![The menu of a clip slot](images/guide-session-slot-menu.png)
*The menu of a MIDI clip. "More" is open.*

The menu of an empty slot: "New clip", "● Record 4 bars", "Load sample or MIDI file…", "Paste", and
under "More": "Record without a length", "Capture MIDI here" and "Copy from the
Arrangement". While a slot records or waits, it shows the state and the bars, and a click on it
ends or cancels the recording. Its menu has "End at the next bar" and "Cancel the
recording".

"Copy from the Arrangement" puts a copy of the timeline clip under the play
head of the track into the slot. The item is off when the track has no clip
at the play head.

"To the arrangement, at the end" and "To the arrangement, at the play head" copy the clip,
or all selected clips, to the timeline (see [Into the arrangement](#into-the-arrangement)).
A cell of a group track has only ■: a group has no clips.

When the selected scene has no clips, Space tells you so: "Line 1 has no clips.
Click + in a cell." When the full grid is empty and the arrangement has clips,
Space plays the arrangement and a message tells it.

The slot columns are 120 points wide. When the grid is wider than the view,
a scroll bar shows at the bottom, and a selected track scrolls into the view.

Colors and marks of a slot:

| Look                    | State                                          |
|-------------------------|------------------------------------------------|
| Gray, ▷                 | Stopped.                                       |
| Yellow, ◌, fills up     | Queued: the clip starts at the next grid step. The cell is full at the start. |
| Green, ▶                | Playing.                                       |
| Orange, ■               | Playing. The clip stops at the next grid step. |
| Red, ●                  | Recording.                                     |

![Slots that play, stop and wait](images/guide-session-slots.png)
*Green clips play, the orange clips stop at the next grid step, the yellow clip waits.*

After the clip name: [G] or [R] is the launch mode Gate or Repeat, ↻ is a follow action.

Launch modes:

| Mode    | Press                         | Release                      |
|---------|-------------------------------|------------------------------|
| Trigger | Launch. A second press launches again from the start. | Nothing.   |
| Gate    | Launch.                       | Stop.                        |
| Toggle  | Launch, or stop if the clip plays. | Nothing.                |
| Repeat  | Launch, and launch again at each grid step while you hold the slot. | Stop. |

New clips have the mode "Toggle": from the window, a recording, a file, the console
or an AI agent. The clips of older projects, templates and demo songs keep the mode that they
have ("Trigger" in most of them). A copy of a clip keeps its mode.

### Repeat a clip in its line

A new audio clip in a slot repeats until its line ends, and starts again with each pass of the line. This is
the same for a file from the browser or the file manager, "Load another file…" and a clip from the Arrangement that
plays one time.

To change it, click the small button at the right end of the slot, or use "Loop" in the slot menu:

| Choice | The clip plays |
|--------|----------------|
| Fill the line | Again and again to the end of the line, in each pass of the line. |
| One time after a launch | One time. Then it is silent, also when the line plays on in a loop. |
| Own length, until a stop | Again and again without silence. The line has no effect. This is the loop of older projects and of MIDI clips. |
| ×1 to ×16 | This many times from the start of the line, then silence to the line end. The next pass of the line plays them again. |

- The button changes between "repeats" and "one time". An audio clip then fills its line, a MIDI clip gets its own length.
- When the slot is one of more selected slots, the button and the menu change all of them. One Ctrl+Z takes all back.
- The repeats stay on the grid of the line. A clip of whole beats repeats with its length. A shorter or longer
  clip starts again on the next beat that divides the bar (1, 2 or 4 beats in 4/4), and a clip longer than a bar on the next bar. Between
  the repeats is silence. Thus a sample of 1.3 bars starts on bars 1 and 3, and it never moves against the drums.
- The end of the line cuts the last repeat. When a clip is longer than a line with a fixed length, it keeps all
  its bars while the line plays alone.
- A clip with a long fade plays its fade in each repeat.
- A change while the clip plays has no click. "One time" lets the repeat that plays go to its end. A clip that
  ended plays again after the next launch.
- "In order", "Make song", "To the arrangement" and the export give the same result as the grid. On the timeline, a clip
  with silence between its repeats becomes one clip for each repeat.
- The clips of older projects play as before, until you change them.

### Select slots with the mouse

- Drag from an empty slot over the grid to select a rectangle of slots.
- Shift+drag from any slot, also from a clip. The clip does not move.
- Shift+click a slot to select the rectangle from the selected slot to it. With
  Shift, a click launches, records and stops nothing.
- Copy, cut, paste, duplicate and delete the selected slots with the keys (see
  [Keys](#keys)) or with the slot menu: "Copy", "Duplicate to line N" and "Delete clips" act
  on all selected slots.
- Drag a clip of the selection to move all selected slots. Ctrl+drag copies them. The
  frames show the new places. If a clip does not fit there (a MIDI clip on an
  audio track, or a place outside the grid), no clip moves and a message tells
  why. A move is one undo step.

![A rectangle of selected slots](images/guide-session-select.png)
*Shift+drag selects the slots with a white frame.*

### Clip launch settings

Open them with "More" → "Launch settings…" in the slot menu.

| Setting        | Function                                                      |
|----------------|---------------------------------------------------------------|
| Launch grid    | "Global" uses the launch grid of the toolbar. Another value is the grid of this clip only. A scene launch always uses the global grid. |
| Legato         | The clip starts at the play position of the clip that it replaces on the track, not at its own start. |
| Velocity       | How much the launch velocity sets the clip volume. 0 %: no change. 100 %: velocity 64 gives half the volume. The mouse launches with full velocity. A learned MIDI button gives its value as the velocity. On a MIDI clip, the note velocities change. |
| Follow action  | See [Follow actions](#follow-actions).                        |

![The window Launch settings](images/guide-session-launch-settings.png)
*The launch settings of one clip.*

### Scenes

A scene button has two parts, the same as a full slot:

| Part                    | Mouse                                              |
|-------------------------|----------------------------------------------------|
| Launch area (left, ▷ ◌ ▶) | Click: launch the scene and select it. A track with an empty slot in the scene stops. |
| Scene name (right)      | Click: select the scene. Double-click: rename it. Drag onto another scene: move the scene with its clips. Right-click: the scene menu. |

The scene button of a free row: a click on the number makes the row a
scene and selects it. A click on ▷ makes the row a scene and launches it:
all clips stop. When the transport is stopped, nothing starts. Each new set of scenes is one undo step.

**Names.** The first free row has "+ line…": a click shows the names Intro, Verse, Build,
Chorus, Drop, Break and Outro, and "Other name…" for your own text. A name that another line
has gets a number: "Verse 2". The names go to the locators of the song.

The scene menu:

![The scene menu with Length and repeats](images/guide-session-scene-menu.png)
*The scene menu. "Length and repeats" is open.*

| Item | Function |
|------|----------|
| Launch | Launch the line. It plays in a loop and does not go to the next line. |
| Play in order from here | See [Lines make the song](#lines-make-the-song). |
| Rename | A name of the list, or "Other name…". |
| Length and repeats, Color | The length, the repeats and the color of the line. |
| Duplicate | A copy with all clips below the line: "Verse 2" from "Verse". |
| Insert above, Insert below | A new line with a name of the list, or without a name. |
| Move up, Move down | Move the line with its clips. |
| To the arrangement, at the end or at the play head | See [Into the arrangement](#into-the-arrangement). |
| Delete | Remove the line with its clips. |
| More | "Tempo, time signature and follow action…" and "MIDI learn: launch this scene". |

All scene edits are undo steps.

The name of the selected scene is highlighted. The launch button tells the
state: ▷ stopped, ◌ queued (fills up), ▶ the last launched scene. The tempo
and the time signature of a launch show before the name ("2 140 7/8 ·
Drop"). A ⚙ after the name tells that the scene has a follow action.

Scene settings ("Tempo, time signature and follow action…"):

- **Tempo** and **Time signature**: when the scene launches, the transport
  gets these values on the launch grid step, exactly on the first sample of
  the scene. The clips of the scene start with the new tempo. The tempo of the
  song does not change: "Back to the Arrangement" gives it back.
- **Follow action**: see the next section.

### Lines make the song

Line 1 is the intro, line 2 the verse, line 3 the chorus. Hear them as a song, then make the
song:

1. Set the repeats of each line: click the small text under its name.
2. Click "▶ In order" over the scenes. Each line plays its length and its repeats, then the next
   line starts, exactly on the bar. The last line stops the playback. Lines without clips are
   left out.
3. Click "Make song". Sounder copies the lines one after the other into the arrangement and
   shows it.

**In order.** The line that plays shows its pass ("2/4"), and the line after it shows "next".

![The lines play in order](images/guide-session-in-order.png)
*"In order" is on: line 1 plays its second pass, line 2 is next.*

- While a line plays, a click on "▶ In order" goes on in order from this line. From stop, the
  order starts at the first line. "Play in order from here" in the scene menu starts at a line.
- A second click ends the order, and the music does not stop: the line goes on in a loop.
- A launch of another line during the order goes on in order from that line.
- The follow actions of the lines and clips do not act during the order. They stay in the project
  and act again after it. A recording into a slot ends the order.

**Make song.** Each line gets a locator with its name, so the section bar shows the parts. The
line also brings its tempo and its time signature. If the arrangement is not empty, a window asks:

- "At the end" (the default): the lines come after the last clip.
- "Replace the arrangement": the window tells what goes away. Ctrl+Z brings back all of it: the
  clips, the takes, the automation, the tempo, the time signatures and the locators.

![The window Make the song from the lines](images/guide-session-make-song.png)
*The window tells what "Replace the arrangement" removes.*

After "Replace the arrangement":

- A message with an "Undo" button shows for 15 seconds. The button takes back only this step.
  When you make another edit, the message goes away. Then use Ctrl+Z step by step.
- Sounder keeps a version of the project from before. File → "Versions…" opens it, also after you
  close Sounder. See "Versions" in [Projects and export](#11-projects-and-export).
- If Sounder cannot write the copy, nothing changes, and a window asks again.

The Session keeps its lines.

### Into the arrangement

All that you make in the Session can go into the arrangement:

| What | How |
|------|-----|
| One clip, or the selected clips | The slot menu, or a drag. One clip gives one pass. A selection fills the length of its lines, one line after the other. |
| One line | The scene menu, or a drag of the scene name. |
| All lines | "Make song". |
| What you play | "● Record to the arrangement" in the toolbar or in the "Record ⏷" menu. |

For a drag, hold the clip or the scene name over the tab "Arrangement" until the view opens, then
drop it on the timeline. A line starts on the nearest bar line.

- The copies replace the clips in their range. A line clears its range on all tracks, because a
  track with an empty slot is silent in the line. One Ctrl+Z takes all back.
- The arrangement sounds like the grid: a short loop repeats to the end of its line, and a loop
  that does not fit is cut there. A clip that plays one time plays one time in each pass of the line.
- All values go along: notes, steps, controllers, envelopes, gain, transpose, reverse, warp,
  color and name. The launch settings of a slot (mode, grid, legato, velocity, follow action) have
  no function on the timeline.
- The grid does not read the song automation. Thus the automation in the range gets the values of
  the knobs, and the message tells it. The automation before and after the range stays.
- The tempo and the time signature of a line go along with a full line, not with single clips.
- A frozen track in the range gives a message, and nothing changes.

**The way back.** Right-click a block of the section bar and click "To the Session": the section
becomes a new line with one clip for each track. The MIDI clips of a track become one clip. An
audio loop that fills the section keeps its file, other audio becomes one new file. The
automation of a track becomes the envelopes of its clip. The arrangement does not change.

### Follow actions

A follow action launches another clip or another scene by itself after a
time. Clips and scenes have the same settings:

![The scene settings with a follow action](images/guide-session-follow.png)
*The settings of a scene with a follow action.*

| Setting      | Function                                                       |
|--------------|----------------------------------------------------------------|
| Action A, B  | What happens after the time (see the list below).              |
| Chance of A  | The chance of action A. Action B has the rest. 100 % always gives A. |
| Time         | The time from the launch in bars and beats.                    |
| Linked       | The time is the clip length. For a scene, it is the length of the longest clip of the scene. |

| Action   | Clip                                          | Scene                         |
|----------|-----------------------------------------------|-------------------------------|
| none     | The clip plays on.                            | The scene plays on.           |
| stop     | Stop the clip.                                | Stop all session clips.       |
| again    | Launch the clip again from its start.         | Launch the scene again.       |
| previous | Launch the clip above. The top clip goes to the bottom clip. | The same for the scenes. |
| next     | Launch the clip below. The bottom clip goes to the top clip. | The same for the scenes. |
| first    | Launch the top clip.                          | Launch the top scene.         |
| last     | Launch the bottom clip.                       | Launch the bottom scene.      |
| any      | Launch a random clip (it can be the same).    | Launch a random scene.        |
| other    | Launch a random clip that is not the same.    | Launch a random scene that is not the same. |

A clip follow action uses the group of the clip: the full slots next to it
on the track, without an empty slot between them. Thus an empty slot
separates two groups. A follow action acts exactly on its sample, without
the launch grid. A legato setting of the next clip applies (not for
"again").

A new scene launch, "Stop all clips", "Back to the Arrangement" and a stop of the
transport cancel the scene follow action.

### Keys

| Keys                   | Function                                             |
|------------------------|------------------------------------------------------|
| Left, Right            | Move the selected slot to the track on the left or on the right. Left of the first track is the scene column: then no slot is selected. |
| Up, Down               | Move the selected slot to the row above or below. The selected scene follows. In the scene column: select the scene above or below. |
| Shift+Left, Right, Up, Down | Select a rectangle of slots. The slot before the first Shift move is a corner. See also [Select slots with the mouse](#select-slots-with-the-mouse). |
| Enter                  | Launch the selected slot (an empty slot stops its track). In the scene column: launch the selected scene. |
| N                      | New clip in the selected empty slot (audio track: load a file). |
| R                      | Record into the selected empty slot (with "Keys in scale", R is a note: use Ctrl+R). On a MIDI clip: start or end the overdub. On a recording: end it at the next bar. |
| Ctrl+C                 | Copy the selected slots. The empty slots of the rectangle stay in the copy. |
| Ctrl+X                 | Copy the selected slots, then empty them.            |
| Ctrl+V                 | Paste the copy with its top left slot at the selected slot. The columns go to the next tracks. Free rows become scenes. The empty slots of the copy do not change the slots under them. |
| Ctrl+D                 | Put a copy of the selected slots into the next lines with free slots, and select the copy. If there are none, new lines at the end get it. |
| Delete                 | Clear the selected slots, or cancel the recording of a slot. Without a selected slot (a click on a track header or a scene), Delete removes the selected track. |
| Ctrl+Shift+L           | Loop this: the transport loop keeps its start and gets the length of the clip of the selected slot (whole beats). The loop turns on. |

Each edit of the selected slots is one undo step. The grid scrolls to the
selected slot. A selected slot has a frame, also when it is empty. A click
on a clip name selects one slot.

MIDI learn for scenes: "Scene keys" in the toolbar, and "MIDI learn: launch
this scene" in the scene menu. Click the item, then press a button on your
MIDI controller. A button acts when its value goes from below 64 to 64 or
more, or when it sends only 127, at each press. The scene connections use the scene number: a moved scene keeps its
connection on the old number.

### What plays

One of the two plays at a time: the **grid** of the Session view or the
**arrangement**.

- A launch of a clip or a scene, or a recording into a slot, starts the grid.
  All tracks leave the arrangement at the same moment. A track without a clip that
  plays is silent.
- ■ of a track and "Stop all clips" make the tracks silent. They do not start
  the arrangement.
- "Back to the Arrangement" (Ctrl+B, in the Session view and in the line over the
  timeline) and a start in the Arrangement view play the arrangement.
- A launch from stop keeps the song position. The arrangement continues there.
  A click on the ruler moves only the song position while the grid plays.

You see it in each view: the tab that plays has a ▶. In the Arrangement view the
clips are dim, the play line is hollow, and a line tells "The Session grid plays.
The arrangement is silent.".

![The Arrangement view while the Session grid plays](images/guide-session-grid-plays.png)
*The grid plays: the clips of the arrangement are dim.*

| View | Space or "Play" from stop | Space while it plays |
|------|---------------------------|----------------------|
| Session view | Launches the cells that played last. Without them: the selected scene. | Stops at once. |
| Arrangement view | Plays the song from the last stop or your click (the start marker). | Stops at once, and the next Space continues there. |
| Mixer and other tabs | Plays the one that played last. | Stops at once. |

A change of the view does not change the sound.

The grid does not read the automation of the song and its tempo points: each pass
of a loop sounds the same. The faders and knobs have the values that you
set. Thus a track with volume automation can be louder or softer in the grid than
in the song. Clip envelopes work. The tempo is the tempo of the scene, else the
tempo at the launch. While the grid plays, "● Automation" writes nothing
into the song.

### Rules

- One session clip plays on each track at a time. A launch stops the clip
  that plays on the same track.
- A launch and a stop wait for the next grid step. They start exactly on the
  sample of the grid step, the same as the metronome click.
- When the transport is stopped, a launch starts the transport and the clip
  at once. The transport also stops by itself when no clip plays, waits or
  records, so the next launch does not wait. Reverb and delay tails sound to
  their end.
- A stop of the transport stops all session clips and cancels the queued
  launches.
- A slot clip repeats in its line, or it plays one time (see
  [Repeat a clip in its line](#repeat-a-clip-in-its-line)).
- Drop an audio file on a clip slot to load it into the slot. It fills its line.
- Drop a clip from the Arrangement view on a slot to put a copy into the
  slot: drag the clip, hold the pointer on the "Session" tab for 0.4 s, then
  drop the clip on the slot. A full slot gets the copy in place of its clip.
  Files dropped elsewhere make new tracks.
- The arrangement recording ("● Record to the arrangement") records the session play: each clip
  that plays becomes a timeline clip, also the launches of follow actions. A
  legato clip keeps its play position on the timeline. During this recording a
  launch takes only its own track, and the other tracks play the arrangement:
  you hear what Sounder writes. When a recording starts while the grid plays, only
  the grid sounds, and only its clips go to the timeline. The recording plays at
  the tempo of the song: a message tells it when the grid has another tempo.

## 5. Arrangement view

The Arrangement view shows the timeline: a ruler, the track headers on the
left and the clips of each track.

![The Arrangement view with a song](images/features-arrangement.png)
*The Arrangement view: the section bar, the ruler and the clips.*

Toolbar, from left to right:

| Control          | Function                                                        |
|------------------|-----------------------------------------------------------------|
| ● Rec            | Start or stop the arrangement recording (see below). Red while it records. |
| Snap             | The grid for edits: Off, 1/16, 1/8, 1/4, 1, 2 or 4 bars.        |
| −, +             | Zoom out and in.                                                |
| Follow           | Scroll with the play head.                                      |
| Fit              | Zoom to the full arrangement (Ctrl+0). Ctrl+Shift+0 zooms to the time selection, else to the selected clips. A project with no saved view opens like this. |
| ↕ Fit            | Fit tracks: give all tracks one height that fills the view. |
| Tempo            | Show the tempo lane under the ruler. It shows by default when the project has tempo changes. |
| Mixer lanes      | Show the automation rows of the return tracks and the master. They show by default when one has lanes. Lanes that you folded stay folded. |
| ✏ Draw           | Draw mode: a drag on an automation lane draws points on the grid. |
| Ripple           | A clip delete closes the gap on its track, and a clip move moves the later clips of its track. |
| Groove           | The groove pool: add, extract and commit grooves (see below).  |
| ↶, ↷             | Undo or redo an edit. Hold the pointer on the button to see the edit. |
| Selected clip    | A menu with the clip name ("c15 drums_main_120.wav ▾"): Split, Duplicate, Delete, Loop and Fit selection. Next to it, the warp of an audio clip ("W 120.0 Beats" or "No warp"): a click opens the clip panel. In a narrow window, the text of the warp is shorter ("W 120.0" or "W"), and the tooltip has all of it. |

The toolbar is one row in a window of 1400 points.

Mouse:

- Click a clip to select it. Drag a clip to move it, also to another track
  of the same kind (audio or MIDI). Drag the left or the right edge of a clip
  to trim it. The positions snap to the grid.
- Drag the right edge of a MIDI clip to the right to make it longer. With "Loop" off the clip gets empty
  bars, and the piano roll shows them: write notes there. With "Loop" on the content repeats. A
  shorter clip hides its last notes, and a longer clip shows them again. An audio clip without "Loop"
  stops at the end of its file.
- Alt+drag the right edge of a clip to stretch it (see [Stretch a clip](#stretch-a-clip)).
- Ctrl+drag a clip to copy it: the clip stays, and the copy goes to the drop
  place, also on another track of the same kind. The dragged clip shows "+".
  With more selected clips, all of them are copied and keep their tracks and
  distances. You can press or release Ctrl during the drag: Ctrl at the drop
  counts. The copies are then selected. The copy is one undo step.
  A copy has the notes, the fades, the warp and the envelopes of its clip. The
  automation lanes of the tracks do not change, the same as with Ctrl+D: the copy
  plays with the automation at its new place. "Ripple" does not act on a copy.
- Click the ruler to go to a position. Drag on the ruler to set the loop range
  in full bars (this turns the loop on).
- Shift+drag on the ruler to scrub: the audio under the pointer plays for a
  short time after each move. A slow drag plays on, a fast drag jumps. The
  play position stays at the last place. While the transport plays, a scrub
  moves the play position. A scrub does not work during an arrangement
  recording.
- The overview strip above the ruler shows the clips of all tracks of the
  full song in small rows, the visible range as a frame and the play head.
  Drag the frame to move the view. Drag the left or the right edge of the
  frame to zoom. Click outside the frame to show that place. Right-click the
  strip to hide it. The ruler menu ("Overview of the song") shows it again.
- Ctrl+click a clip to add it to the selection. A drag, Delete and Ctrl+D act
  on all selected clips. Shift+click a clip to select all clips from the
  selected clip to this clip on the same track.
- Drag on an empty part of a track to select a time range. The range shows
  as a light box. Hold Shift during the drag to select the range on more
  tracks. Delete clears the range, Ctrl+C copies the clips in it, Ctrl+X cuts
  them, Ctrl+D puts a copy of the range directly after it. Esc clears the
  selection.
- Ctrl+drag on an empty part of the tracks to select the clips in a box.
- "Ripple" in the toolbar: Delete (the key, the button or the clip menu)
  removes the selected clips and moves the later clips of their tracks
  earlier, so no gap stays. A drag of clips on their tracks moves the later
  clips of the tracks by the same distance. Other tracks do not change.
- Click "S" in a track header to solo the track. Ctrl+click "S" to solo this
  track only: the other tracks lose their solo. Ctrl+click again to end it.
- Click an empty part of a track to set the insert marker: a thin line in the
  track and a small triangle in the ruler. Paste and Insert use it.
  This click, a time selection and a click on a clip also set the start marker
  (see [Start marker](#start-marker)).
- Double-click the name in a track header to rename the track.
- Drag "⠿" in a track header to move the track, also into a group or out of it
  (see [Groups and routing](#groups-and-routing)).
- A group has a frame in its color. The frame starts at the header of the group
  track. A rail at the left of the headers goes along all its tracks to the end of
  the frame, and thin lines go on over the timeline. A click on the rail selects the
  group. While the header of the group is out of the view, its name is at the right
  of the play position: click the name to go to the header.
- "▾" and "▸" at the name fold a group track. A folded group shows only its
  header and the number of its tracks, for example "5 tracks". Click the number to
  unfold it.
- Track height: drag the bottom edge of a track header up or down (24 to 200
  points). Alt and the mouse wheel change the height of all tracks. "↕ Fit"
  gives all tracks the height that fills the view. The automation lanes of a
  track change with it. Below 48 points the header shows only the name and
  the instrument: make the track higher to see the buttons. The project file
  keeps the heights (format version 22). A height is not an undo step.
- Loop: "Loop this" in the menu of a clip sets the loop to the clip (or to
  all selected clips) and turns the loop on. Right-click the time selection
  for "Loop this" of the range. Ctrl+Shift+L does the same for the time
  selection, else for the selected clips. The start and the end go to the
  grid (Snap).
- Drag a clip, hold the pointer on the "Session" tab for 0.4 s, and drop the
  clip on a slot: the slot gets a copy of the clip. The clip on the timeline
  does not move. Drag a slot of the Session view onto the "Arrangement" tab
  in the same way, and drop it on a track row: a copy of the slot clip goes
  there at the pointer (on the grid). It replaces the clips under it. A MIDI
  clip needs a MIDI track, an audio clip an audio track.
- Right-click a clip: "Split here", "Duplicate", "Copy", "Cut", "Delete".
  The menu shows the key of each item. With more selected clips, the items
  act on all of them.
  Right-click an empty part of a track: "Paste here (bar N)", "Insert silence
  here (1 bar)" and, on a MIDI track, "Insert MIDI clip here".
- Double-click an empty part of a track to go to that position.
- Drop audio files on an audio track to put them there as new clips.
- Mouse wheel: scroll the tracks. Shift and the wheel: scroll the time.
  Ctrl and the wheel: zoom. Alt and the wheel: the height of all tracks.
- Hold a drag at an edge of the timeline: the view scrolls. It scrolls faster nearer to the
  edge. This works for a move and a trim of a clip, the time selection, the loop range, a new
  clip in Draw mode, a track, and an item from the browser or the Session. It also works for
  automation points, tempo points, locators, sections and the range of a take. The scroll starts
  after 0.3 seconds. Move the pointer away from the edge to stop it.
- During a drag on the timeline, "Follow" does not move the view. After the drop it waits until the
  play head is in the view again, or until you stop the transport.

Keys (when no text field has the focus):

| Key             | Function                                                       |
|-----------------|----------------------------------------------------------------|
| Delete, Backspace | Remove the selected clips, or clear the time selection.      |
| Ctrl+D          | Put a copy of the selected clips (or of the time selection) directly after them. |
| Ctrl+C, Ctrl+X  | Copy or cut the selected clips, or the clips in the time selection. The copy keeps the tracks and the distances of the clips. |
| Ctrl+V          | Paste at the insert marker: after the last clicked clip, or at the last click on an empty part of a track. Without a click, at the play position. The clips of the first copied track go to the selected track, the other clips to the tracks below it. The copy is selected, and the next paste goes after it. A MIDI clip needs a MIDI track, an audio clip an audio track: else a message tells what to select. |
| Insert          | Put a new MIDI clip at the insert marker of the selected MIDI track. |
| Shift+Insert    | Insert silence: the length of the time selection at its start, or one bar at the insert marker of the selected track. The later clips, the clips of the take lanes and the automation points move, a clip over the place is cut. |
| Ctrl+Delete     | Delete time: remove the time selection on all tracks and close the gap. The later clips, the take lanes, the automation of the tracks, the return tracks and the master, the locators, the tempo points and the time signature changes move earlier. Also in the ruler menu: "Delete time (close the gap)". |
| Alt+Left, Alt+Right | Move the selected clips by one grid step (one 1/16 note with Snap off). With Shift: one bar. The first clip stops at the start. Fast nudges of one selection give one undo step. With "Ripple" on, the later clips of their tracks move too. |
| Z               | Zoom to the time selection, else to the selected clips, else to the full song. Z works only when the computer keyboard does not play notes. |
| Esc             | Clear the clip selection and the time selection.               |
| Ctrl+Shift+L    | Loop this: set the loop to the time selection, else to the selected clips, on the grid, and turn the loop on. |
| Ctrl+E          | Split the selected clip at the play position.                  |
| S               | Split, like Ctrl+E. S works only when the computer keyboard does not play notes. |

![A time selection on three tracks](images/guide-arrangement-range.png)
*A time selection on three tracks. Its start sets the start marker.*

Clip loop and warp:

- "Loop" repeats the clip content in the clip length. Drag the right edge to
  set the length.
- "Warp" makes an audio clip follow the tempo. When you turn it on, Sounder
  sets the original tempo from the file name (`drums_120.wav`, `bass 92bpm.wav`)
  or from the beat of the audio, else the project tempo. Correct it in BPM if
  necessary. A worker thread stretches the audio for the current tempo (the
  pitch does not change). The spinner shows a stretch in progress: until it is
  ready, Sounder stretches the last render while it plays, so the clip stays
  on the grid and keeps its pitch. This live stretch can sound a little grainy
  for a moment. One typed tempo starts the stretch at once. During a drag of
  the BPM field the stretch starts 0.15 s after the last change, so a drag
  stretches one time. The clips that play stretch first.
- Warp gives the best sound for a clip in memory. A clip that streams from
  disk has a grey "W": it uses the live stretch all the time. To load it into
  memory, set a higher "Stream from disk above" length in Settings and open
  the project again.
- A new loop gets warp: a file with a tempo in its name (any length), or a
  file of at most 60 s with a clear beat and a whole number of bars. A clear
  beat has hits on most beats. A vocal, an FX sound or a one-shot has no clear
  beat and keeps its speed. A name with "vocal", "vox", "fx", "hit", "shot"
  or "oneshot" gets no guess. The warp mode is Beats for drums (a name with
  "drum", "beat", "perc", "hat" and similar) and Complex for the rest. Turn
  this off in Settings → General → "Warp new loops".
- "Warp" on a clip with no tempo in its name and no clear beat uses the
  length of the clip: 1, 2, 4, 8 … bars, the tempo nearest to the project
  tempo. A notice tells the result, for example "Warp on: 2 bars at 128.0
  BPM". If the clip has another length, click "÷2" (the clip plays two times
  as long) or "×2" (half as long) next to the BPM field, or type the tempo.
- A clip without warp plays at the original speed of the file. If the tempo
  changes, its length in bars changes.
- A warped clip shows a small "W" in its title (Arrangement view) and before
  its name (Session view).
- After a tempo change or a change of the warp settings, Sounder renders the
  warped clips again. While it renders, the status bar shows "Render… N" (N is
  the number of clips that wait). Until a render is ready, the clip stretches
  its old render while it plays: it stays on the grid and keeps its pitch.
- Session clips: the clip header of an audio slot has the same "Warp"
  checkbox, the original tempo and the warp mode. A loop that you drop into a
  slot gets warp like a new loop on the timeline. A warped slot clip renders
  for the project tempo, plays on the grid at each tempo, and its length for
  the follow actions comes from its warp map.

Arrangement recording ("● Rec" or `rec on` in the console):

1. Arm the tracks that record ("●" in the track header or in the mixer). With
   no armed track, the notes of the keys track record, and a message tells it.
2. Push "● Rec". If the transport is stopped, it starts.
3. The audio input goes into a WAV file (32-bit float) in the recording
   folder. The session clips that you launch go to the timeline of their tracks.
4. Push "● Rec" again, or stop the transport. Then the recording goes onto
   each armed audio track. It replaces the clips under it.

- The recording goes to the position that was audible when the first frame
  came in: Sounder uses the latency of the input and of the output.
- A session clip becomes a timeline clip from its launch to its stop. The
  timeline content under it goes away. Its clip envelopes become arrangement
  lanes of the track for the same range.
- Session clips do not follow the arrangement loop: at a loop wrap they play on.

### Start marker

The start marker is the small "▶" in the ruler. In the Arrangement view, Space,
"Play" and an arrangement recording from stop start the song there.

Space is a pause: it stops the song, and the marker goes to this place. Press Space again to
continue from the same place. Click another place first to play from there. While the song plays, the
ruler shows no "▶".

![The start marker in the ruler](images/guide-arrangement-start-marker.png)
*The song stopped at the yellow line. A click at bar 25 moved the "▶": the next Space plays from there.*

These actions move it while the song is stopped:

- A click on an empty part of a track: to the click (on the grid).
- A time selection: to its start.
- A click on a clip, a paste, a move or a copy of clips: to the start of the first
  selected clip. The insert marker for the next paste goes to the end of the clip.
- Each jump of the song: a click on the ruler or on a locator, Ctrl+Right and
  Ctrl+Left, "Go to bar 1" (Home), a second click on "Stop", and a jump by an AI
  agent, the console or a control surface.

Shift+Space goes back:

- To the start of the section with the play head (see [Sections](#sections)). After a stop and a click
  on another place, the section of this place counts.
- A second press goes to the start of the song. While the song plays, press it in the first second of
  the section.
- Without sections, or before the first one, it goes to the start of the song.
- A song that plays goes on from there. A stopped song stays stopped.
- During a recording and a count-in it does nothing.

More about the marker:

- Shift+click "Play" continues from the last stop, also after a click on another place.
- The Mixer and the tabs use the start marker too, when the arrangement played last.
  In the Session view, Space plays the grid: see [What plays](#what-plays).
- With the loop on, the song starts at the marker and then stays in the loop. A
  marker after the loop end plays the song after the loop.
- During a count-in, Space and "Stop" cancel the recording. No clip comes.
- Space during a recording stops the song and ends the recording. The marker goes to the start of the
  recording: the next Space plays the take. The next recording from stop starts there too.
- Settings → General → "Space starts at" → "Start marker ▶" gives the old way: a stop does not move the
  marker, so Space plays the same part again.
- The console command `play` and the MCP tools start at the play position.

### Stretch a clip

Hold Alt and drag the right edge of a clip. The start stays, and the content gets longer
or shorter with the clip. A label shows the factor, for example "× 0.5".

![A clip during a stretch](images/guide-arrangement-stretch.png)
*Alt+drag makes the bass clip shorter. The label shows the factor.*

- The edge holds at × 0.5, 0.667, 0.75, 1, 1.5 and 2 of the old length. Between them it
  goes to the grid (Snap).
- A MIDI clip stretches its notes, its controller values, its loop and its clip envelopes.
- An audio clip stretches its warp: the original tempo and the warp markers change, the
  pitch stays (not in the warp mode Re-Pitch). An audio clip without warp gets warp in the same
  undo step. The label shows "turns warp on" during the drag, and a message tells it after it.
- The original tempo stays between 20 and 999 BPM. A stretch past this gives a message.
- Without Alt, the same drag trims the clip as before. The stretch changes one clip, also when more
  clips are selected.

### Sections

A section is a part of the song: from a locator to the next locator. The last section goes to
the bar line after the last clip or point of the song. The bar above the ruler shows one
block for each section. Without locators the bar tells how to add them.

- Drag a block to move the section. A line over the tracks and a text ("Move Drop before
  Verse") show the place. Esc stops the drag.
- Ctrl+drag a block to copy the section. The later sections move later.
- Click a block to select the section. Delete then removes it with its time: the later
  sections move earlier. Esc clears the selection.
- Double-click a block to loop the section.
- Right-click a block for "Loop this", "Duplicate section", "Delete section" and "To the Session"
  (a line of the Session from the section, see [Into the arrangement](#into-the-arrangement)).

![A drag of a block in the section bar](images/guide-arrangement-sections.png)
*A drag of the section "Build 2" shows its new place.*

Each edit is one undo step. All content of the time range moves: the clips and the take lanes of all
tracks (also of folded and hidden tracks), the automation of the tracks, the return tracks and the master, the
tempo points, the time signature changes and the locators. The Session view does not change.

- The time before the first locator is in no section and stays.
- A clip over the edge of a section is cut there. Each part goes with its section. The new
  edges get a short fade. A part shorter than a 1/64 note goes away.
- An automation line over the edge is cut too: each section keeps its values. Where two sections do not
  meet at one value, the line jumps in the last tick before the edge.
- The tail of a reverb or a synth is not in a clip: it sounds over the start of the section
  that comes next.
- Put the locators on bar lines. A section with a part of a bar moves the bar lines
  of the later sections against their content.

### Locators

- Right-click the ruler: "Add locator here". Ctrl+K adds a locator at the
  play position.
- Click a locator flag to go there. Drag it to move it. Right-click it to
  rename or remove it.
- Ctrl+Right and Ctrl+Left go to the next and the previous locator. The
  ruler menu has MIDI learn for these jumps.

![The menu of the ruler](images/guide-arrangement-locators.png)
*The menu of the ruler adds locators, tempo points and time signatures.*

### Tempo map and time signature changes

- Right-click the ruler: "Add tempo point here" or "Time signature from this bar".
- In the tempo lane, double-click to add a tempo point. Drag a point to move
  it. Double-click a point to remove it. Right-click a point to type the
  tempo and to set "Ramp to the next point".
- A ramp changes the tempo in steps of a 1/32 note.
- The tempo field of the transport bar is the tempo before the first tempo point.
- MIDI clips, automation, the metronome, the launch grid and the MIDI clock
  follow the tempo map. The export uses the tempo map.
- An audio clip that is not warped plays at its own speed. A warped audio
  clip follows all tempo changes inside it: Sounder renders it again after
  each change of the tempo map. A jump into an audio clip after a tempo
  change starts at the correct place.
- A looped warped clip with a tempo change inside it plays each loop pass at
  the tempo of its place: the render holds all passes one after the other.
  A clip that plays backwards keeps one pass for all tempos.
- The snap of the Arrangement view and the loop range in bars follow the time
  signature changes: the grid counts from the bar line where a time signature
  starts. The launch grid of the session clips and scenes does the same. The
  clip editor of a timeline clip shows the bar lines of each time signature
  and snaps to them. A slot clip uses the time signature of the project.

![The tempo lane with a ramp](images/guide-arrangement-tempo.png)
*The tempo lane under the ruler has a ramp between two points.*

### Capture MIDI

Select a MIDI track and play while the transport runs, with no recording. It
needs no arm. An armed track gives its notes too. Then
click "Capture MIDI" in the transport bar (Ctrl+Shift+C). Sounder makes a clip of
the notes, from the bar line before the first note to the bar line after the
last note. With the loop on, the last pass of the loop goes into the clip.
The clips get the names "Capture 1", "Capture 2" and so on. A message at the
bottom right names the clip and its place, for example "Clip 'Capture 3' on
Lead at bar 9". Click "Open" in the message to open the clip in the editor.

![A captured clip and its message](images/guide-arrangement-capture.png)
*The clip "Capture 1" on the track "Chords", and the message with "Open".*

To put the notes into a slot instead, right-click an empty slot of the track
and select "Capture MIDI here". The slot gets a looped clip of whole bars.

### Groove pool

- "Groove" → "Add a factory groove" adds a swing or timing groove to the pool.
- "Extract from the selected clip" makes a groove of 16 sixteenth notes from
  the notes of the selected MIDI clip.
- "Commit" writes a groove into the notes of the selected MIDI clip. The
  sliders set the amount of timing, velocity and quantize.
- Live groove: the "Groove" menu in the header of the clip editor gives a
  MIDI clip a groove of the pool. The clip plays with the groove, and the
  notes in the editor do not change. "No groove" removes it. The clip keeps
  a copy of the groove: a later change of the pool does not change the clip.

![The groove pool with the factory grooves](images/guide-arrangement-groove.png)
*The groove pool. "Add a factory groove" is open.*

### Audio clip edits

Select an audio clip in the Arrangement view. The bar above the timeline shows
the clip menu (Split, Duplicate, Delete, Loop) and the warp of the clip: "W
120.0 Beats" or "No warp". The hover text gives the full line, for example
"Warp 120.0 BPM, Beats". Click the warp text, or press
Ctrl+Shift+W, to open the clip panel in the Clip tab. The hover text of a clip
(in the Arrangement view and of a slot in the Session view) also gives the
warp, and "render in progress" while the render for the tempo runs.

![The clip panel and the warp view](images/guide-arrangement-clip-panel.png)
*The clip panel at the left and the warp view of the clip at the right.*

The clip panel at the left of the Clip tab has all settings of the clip with
labels. The audio clip of a slot has the same panel, without the Quantize row:

- **Warp** ("Follow the tempo") and **Original** (the original tempo). Warp on
  finds the tempo of the audio: the tempo in the file name, a clear beat (60
  to 180 BPM, near 120 BPM), else the length of the clip in bars at the tempo
  nearest to the project tempo. "÷2" and "×2" halve or double the original
  tempo when the result is half or double the real tempo.
- **Mode**: Beats (drums), Tones (a melody or a voice), Texture (pads, noise),
  Re-Pitch (like a tape: the pitch changes with the tempo), Complex (full
  mixes). "Tempo?" finds the tempo of the audio again.
- **Gain** in dB, **Transpose** in semitones, **Reverse** (play the clip
  backwards, needs a clip in memory), **Fade in** and **Fade out** in
  milliseconds.
- **Loop**: repeat the clip, the length in bars, and the **Loop seam** (the
  crossfade at the loop seam into the audio before the loop start).
- **Quantize**: the grid, the strength and "Apply" (see below).

A drag or a typed value of a field is one undo step.

**W** turns warp on or off: in the Arrangement view for the selected audio
clips, in the Session view for the audio clip of the selected slot. W works
only with the computer keyboard piano off (Ctrl+Shift+K): the piano plays W as
a note.

**Quantize audio** puts the hits of a loose recording on the grid. Right-click
the clip → "Quantize audio", set the strength, and select the grid (1/4 to
1/32). Or use the Quantize row of the clip panel. Sounder puts a warp marker on
the hit nearest to each grid step and moves it by the strength of its distance
to the step: 100 % puts it on the step, 50 % half way. The grid starts at the
start of the clip content, so put the clip on a bar line first. A clip without
warp gets warp first. One Ctrl+Z takes the full quantize back. The markers
replace the old warp markers.

The right-click menu of a clip has more edits:

- **Warp on** or **Warp off** (W) for the audio clips of the selection.
- **Open in the Clip tab** (Ctrl+Shift+W): the clip panel and the warp markers
  (also with a double-click).
- **Quantize audio**: see above.
- **Consolidate** (Ctrl+J): join the clips in the range of the clip into one
  clip. Audio becomes a new file in the `Renders` folder.
- **Crossfade into next clip**: a crossfade of one beat into the next audio clip.
- **Slice to drum track**: cut the clip at its transients or at a grid. Each
  slice goes to one pad of a new drum machine track, and a MIDI clip plays the
  slices.
- **Drums to MIDI**: put the kick, snare and hi-hat hits of the clip as notes
  on a new drum machine track.

The menu of an audio slot in the Session view has "Warp on" or "Warp off" and
"Open in the Clip tab".

### Warp markers

The warp view of an audio clip (at the right of the clip panel) shows the
waveform on a beat grid, the transients (thin lines) and the warp markers
(yellow). The ruler above shows the bars from the start of the clip content at
the warp tempo. A looped clip shows the loop content as a blue brace in the
ruler. With "Snap" on (the default), a moved marker goes to the nearest 1/16
step of the ruler.

![Warp markers in the warp view](images/features-warp.png)
*The warp view with markers on the waveform.*

1. Double-click near a transient to add a warp marker there.
2. Drag the handle of a marker to another beat. The audio between the markers
   plays faster or slower.
3. Right-click the handle of a marker to remove it.

While the clip plays, a green line shows the play position on the waveform.

### Recording takes

- **Count-in** ("Record ⏷" in the transport bar): 1, 2 or 4 bars of clicks
  before a recording that starts from stop. It is also for a slot recording.
- **Punch in** and **Punch out** ("Record ⏷"): a recording keeps only the
  audio in the loop range.
- With the loop on, each pass through the loop becomes a take lane under the
  track. The last pass plays.
- Drag over a take lane to use that range on the timeline (comping). Click a
  take clip to use all of it. The menu of a take lane uses the full take or
  removes it.
- **Input channels** (right-click a track header → Routing): the channels of
  the audio input device that the track records. Each armed track gets its own
  file.
- **Monitor** (right-click a track header → Routing → Monitor): an audio track
  plays the input channels through its devices. "In" plays them always,
  "Auto" only when the track is armed, "Off" never. Sounder opens the input
  device when a track monitors, and uses one input stream for the monitoring
  and the recording.
- The monitoring has the latency of the input device, a reserve of about
  10 ms and the output latency. The reserve grows after a gap in the input.
  Sounder corrects the clock drift between the input and the output device:
  it skips or repeats one frame when the reserve changes.
- **Resample:** set the audio input of an armed audio track to another track,
  or to "Resampling (master output)" (Routing → Audio input). The arrangement
  recording then records that signal into a clip, not the input device. At
  most 4 tracks resample at the same time. A track that resamples the master
  does not play it, so there is no feedback.

![Three take lanes under a track](images/guide-arrangement-takes.png)
*The track "Drums" has three take lanes.*

## 6. Mixer

The Mixer view has three areas: "Tracks", "Shared effects (returns)" and
"Master". The return tracks and the master keep their place while the tracks
scroll. If there are many return tracks, their area scrolls too.

![The Mixer view](images/features-mixer.png)
*The Mixer view of a song with groups and returns.*

**Width and scroll.** The tab bar has the controls while the Mixer shows:

| Control or mouse | Function |
|------------------|----------|
| "Width" with "−", a slider and "+" | The width of all strips, from 70 to 180 points. Double-click the slider: the first width (124 points). A wide strip has a wider fader and meter, larger texts and longer bars. |
| Ctrl+wheel over the strips | The same. The strip under the pointer stays there. |
| Fit all | The strips get narrower until all channels show, but not narrower than 70 points. Then the tracks scroll. The strips do not get wider than your width. Click it again, or change the width, to end it. |
| Wheel, or Shift+wheel | Scroll the tracks to the side. The pointer can be on a fader or a bar: the wheel changes no value. If the strips are higher than the view, the wheel scrolls them up and down, and Shift+wheel scrolls to the side. |

Sounder keeps the width and "Fit all" in the settings. In a window of 1900 points
with the browser, "Fit all" shows 22 channels.

The mixer scrolls to the selected channel when you select it with a key or in
another view, and when you add a track. After a scroll by hand, the view stays where it is. A
drag of a track, an effect or a sample to the left or right edge of the strips scrolls
them too.

All strips have the same parts in the same lines, from the top:

| Part | What it shows and does |
|------|------------------------|
| Color and name | The track color, the handle (⠿) and the name. A dot at the name is a heavy CPU load. |
| Instrument | The MIDI activity, the badge and the instrument. A click shows the instrument in the device panel. An arrow (→) tells that the track has a changed routing: the pointer on it names the settings, a click shows the routing. |
| Effects | A click on the name of an effect shows it in the device panel. A click on its dot turns the effect off or on. The icon at the right of a plugin opens the window of the plugin. A right-click opens the menu of the effect. A low mixer has one line, for example "4 effects": click it for the list. |
| Sends | One bar for each return track, in the color of the return track. Drag it to the side (Shift: fine steps). A double-click turns the send off. Right-click it for the exact level, "Pre-fader" and MIDI learn. A "•" marks a pre-fader send. |
| Pan | Drag it to the side. Double-click: center. Right-click it for the exact value and MIDI learn. |
| M, S, ● | Mute, solo and arm. A group track, a return track and the master have no ●. |
| Fader and meter | The volume and the level. The two short marks at the fader are its 0 dB. Double-click the fader: 0 dB. The numbers at the right belong to the meter, from -48 dB to +6 dB. |
| Values | The volume and the held peak in dB. The peak is red over 0 dB, and the meter then has a red mark at the top. A click on the peak clears it, a double-click clears the peaks of all channels. |

![Five strips of the mixer](images/guide-mixer-strips.png)
*The strips of a group and its tracks.*

- A return track names the tracks that send to it ("from Snare, Amen"). When you
  select a return track or put the pointer on it, the sends that go to it get a
  frame. Click "+" over the return tracks to add one, and "+ Effect" to give an
  empty return track its effect.
- The master shows the limiter ("Lim": how much it lowers the level now), the
  loudness ("LUFS") and the true peak ("dBTP").
- The tracks of a group stand under a band with the name of the group. Click the
  band to select the group, and ▾ or ▸ to fold it. The band of a folded group shows
  the number of its tracks.
- An empty project has the buttons "+ MIDI track" and "+ Audio track". When there
  is room, "+ Track" comes after the last strip.

**Select a channel.** Click a free place, the name or the color of a strip. This
works for tracks, groups, return tracks and the master. The strip gets a frame and
the device panel shows the channel. A double-click also opens the device
panel, but a double-click on the name of a track or a group renames it. A
fader, a send, the pan, M, S and the dot of an effect do not select. "●" selects the
track, because the keys then play it. After a project opens, the strip of the channel in
the device panel has the frame.

| Key (Mixer) | Function |
|-------------|----------|
| Left, Right | Select the channel before or after. |
| Up, Down    | Change the volume of the selected channel by 1 dB, with Shift by 0.1 dB. Many key presses in a row are one undo step. |
| Delete      | Delete the selected track. A selected return track or the master stays. |

The keys work while the status bar shows "Edit keys: Mixer". With a return track or
the master selected, the computer keyboard still plays the track that it played
before. Ctrl+D copies no channel: use "Duplicate track" in the menu of the strip. The
project keeps the selected track, but not a selected return track or master.

**Routing.** "Routing" (in the tab bar while the Mixer shows) shows five more lines in
all strips: the output, the monitor (In, Auto, Off), the inputs (and the MIDI output),
the track delay, and the crossfader side (A, B) with the CPU load. The master has the
crossfader there. Sounder keeps "Routing" in the settings.

A strip has no remove button. To delete a track, right-click its strip and
click "Delete the track". Ctrl+Z brings it back. A track that played the MIDI of the deleted
track gets the default MIDI input (all ports, all channels). A strip that is higher than the
view scrolls: the scroll bar is at the right. In a low mixer the rows are lower too.

- Each track and each return track has a channel: volume, pan, mute and solo.
  The master track has volume, pan and mute.
- The pan is constant power. The center gives 0 dB on both sides. A hard pan
  gives +3 dB on one side and silence on the other side.
- A change of volume, pan, mute, solo or send level has a short ramp
  (5 ms to 20 ms). Thus a change has no click.
- A soloed track silences the tracks without solo. A soloed return track
  silences the return tracks without solo. A track solo does not silence the
  return tracks.
- Ctrl+click "S" solos one channel only: the other tracks (or the other
  return tracks) lose their solo, in one undo step.
- Solo safe: right-click "S" of a return track (or its strip) and turn on
  "Solo safe". The return track then plays while other return tracks are
  soloed. Its button shows "S safe".
- A post-fader send takes the signal after volume, pan, mute and solo. A
  pre-fader send takes the signal before them. Thus a muted track still feeds
  its pre-fader sends.
- A limiter after the master track protects the output. No sample goes above
  -0.3 dBFS. The master meter shows the level before the limiter.
- The metronome and the test tone go directly to the limiter. The master
  volume does not change them.
- A device with latency (the compressor lookahead) delays its signal. The
  engine compensates on three levels: all tracks get the latency of the
  slowest track chain, all return tracks get the latency of the slowest
  return chain (the direct path of each track gets the same delay), and the
  master chain delays all signals. The clip players read ahead by the sum.
  Thus all tracks stay in time with the transport and the metronome.

### Groups and routing

Right-click a track header or a mixer strip, then open **Routing**:

| Item | What it does |
|------|--------------|
| Group track | Put the track into a new group track. The group track goes before it. |
| Move to group | Make the track the last track of a group, take it out of its group ("No group"), or put it into a new group. A group that cannot take the track is gray, and its hint tells why. |
| Fold group, Unfold group | Hide or show the tracks of the group in all views. The ▾ and ▸ buttons do the same: they are in the band of the group, and in the Arrangement at the name of the group track. |
| Arm all MIDI tracks | Arm the MIDI tracks inside the group. |
| Ungroup | Remove the group track. Its tracks send their output to the output of the group. |
| Output | Send the output to the master, to a group track or to an audio track. |
| Audio input | Take the signal of another track (Pre FX, Post FX or Post mixer), or the master output ("Resampling"), as the input of an audio track. A MIDI track with a plugin instrument can take an audio input too: see below. |
| Input channels | The channels of the audio input device for the recording and the monitoring. |
| Monitor | When an audio track plays its input channels: In, Auto or Off. |
| Crossfader | Put the track on side A or side B of the crossfader. |

![The mixer with the routing rows](images/guide-mixer-routing.png)
*The routing rows of the strips show the inputs and the outputs.*

- A group track has no clips. The outputs of its tracks go into it, then
  through its device chain and its channel.
- Mute of a group silences all its tracks. Solo of a group keeps all its
  tracks. Solo of a track inside a group keeps the group.
- An audio input plays when the monitor of the track is "In", or "Auto" and
  the track is armed. Use it to record the signal of another track
  (resample). Sounder does not delay an audio input for the latency.
- A plugin instrument with an audio input port (for example a vocoder or a
  synth with a side-chain input) gets the audio input of its MIDI track. The
  input then does not go to the output of the track. A plugin in its own
  process does not get the input yet.
- Sounder refuses a change that makes a loop, for example a group that sends
  its output into one of its own tracks. A message tells which track is in
  the loop.
- All views show which tracks are in a group. The Arrangement has a frame around
  them. The Session has a frame with a band and the name of the group. The mixer has the
  band. A group in a group has a frame in the frame. A track can stand away from its
  group: it then has a frame of its own with the name of the group.

**Move a track.** Drag a track by its handle (⠿) in the Session header, the
Arrangement header or the mixer strip. Drop it on another header or strip: it goes before
or after that track, and into the same group.

| Drop | Result |
|------|--------|
| On a track of a group | The track goes into the group. |
| On the second half of a group track (the right half, in the Arrangement the lower half) | The track goes into the group, as its first track. |
| On the first half of a group track | The track goes before the group. It is not in the group. |
| On a track without a group | The track goes out of its group. |
| On the free area after the last track | The track goes to the end, out of its group. |

![A track goes into a group](images/guide-mixer-group-drag.png)
*A drag of the track "Bass" into the group "Drum bus".*

For a place that does not show, hold the drag at the edge of the view: the tracks scroll.

- Before the release, the frame of the group that takes the track is bright, and a text at
  the pointer tells the result.
- A group track takes all its tracks along. It cannot go into itself.
- One Ctrl+Z takes back the place and the group.
- A move in the same group does not change the output of the track. A track that goes
  into another group or out of a group gets a new output. If you selected another output
  for it before, the message names the old output.
- A track that takes a signal of the group (a side-chain or an audio input) cannot go into
  this group. The text at the pointer tells the reason.
- The console command `movetrack` changes only the place, not the group.

**Side-chain.** A compressor, a gate, a glue compressor or a vocoder can
take the signal of another track. The dynamics devices use it as their
control signal, the vocoder uses it as its carrier (see [Vocoder](#vocoder)). Right-click the device box → **Side-chain** → a track
→ a tap. The title of the box shows the source: `SC ← Drums`. For example,
put a compressor on a pad and take the kick track as the side-chain: the pad
gets quieter on each kick. A device in a chain of an audio effect rack can
take a side-chain too. The devices in the chains of an instrument rack and in
the pad chains of a drum machine cannot.

**Track delay.** With "Routing" on, each mixer strip has a delay field in
milliseconds (−500 to 500). A positive value plays the track later, a negative value earlier.

**Crossfader.** With "Routing" on, the master strip has the crossfader (A to B).
The A and B buttons of a track strip put the track on a side. At the center both sides
play at full level. Double-click the crossfader to put it at the center.

**Freeze to audio.** A MIDI track with a heavy instrument and effects uses
much CPU. A freeze fixes the sound of the track as audio. Then you work
with the audio like with a recording: cut it, warp it, add effects.

To freeze a track, do one of these:

- Right-click a MIDI clip (in the Arrangement view or a Session slot) and
  choose **Freeze track to audio**. The whole track of the clip freezes.
- Right-click the track (the track header in the Arrangement view, the mixer
  strip or the Session column) and choose **Freeze to audio**.
- Choose Edit → **Freeze all MIDI tracks** (also in the command palette).

The render plays the track, the tracks that feed it (the members of a group,
the side-chain sources, the audio and MIDI inputs) and no other track. It
writes the signal after the device chain (before the volume, pan and sends)
to WAV files in the folder `Renders` next to the project file. Without a
project file, the folder is in the recording folder.

The result:

- The track becomes an audio track with no devices: the instrument and the
  effects are in the audio. It keeps its place and its number, so the
  side-chains and audio inputs from the track stay.
- Each MIDI clip becomes an audio clip at the same start. The audio clip is
  the clip and the tail of the instrument and the effects after it. The tail
  stops where it falls under −90 dBFS, or where the next clip starts. The bars
  without clips get no audio, so no silence plays.
- Each audio clip has its own short WAV file in `Renders`. A clip under the
  stream length (Settings) loads into memory like a sample: transpose,
  reverse and warp markers work. Each clip shows its waveform.
- Each MIDI clip in the Session view becomes an audio clip in its slot.
- The automation of the volume, the pan, the mute and the sends stays on the
  track, and you can edit it.
- The audio clips are normal audio clips: split, trim, warp and move them,
  and add new effects to the track.

**Back to MIDI…** in the track menu of a frozen track gives back the track
with its MIDI clips, instrument and devices (an unfreeze). The menu asks
first: the edits of the audio clips after the freeze go away. The mixer
settings and the mixer automation stay. The project file keeps the freeze:
the track stays frozen after a load. You can add, move, copy and remove
scenes while a track is frozen: its MIDI clips stay in their scenes.

If an old project file has clips without a scene, Sounder adds scenes with the
name "Recovered" at the bottom for them, and a message tells it.

| Item | Result |
|------|--------|
| Freeze to audio | The track becomes a frozen audio track, as above. |
| Bounce to new track | A new audio track with the audio after the track. The track gets muted. |
| Freeze all MIDI tracks | Freeze each MIDI track that is not frozen, as one undo step. Up to 4 tracks render at the same time, and the tracks change in their order. |

While a render runs, the status bar shows "Freezing tracks: 3 of 9 done, 4
at a time", and the header of each track that waits shows "Rendering…". A
frozen track shows "Frozen". At the end a notice tells the time.

"Routing" in the mixer shows the CPU load of each track. A track above 10 % has
a dot in the warning color next to its name, and a frozen track shows "Frozen"
in place of its instrument. When
the engine load stays over 70 % for 5 s while the song plays, a notice names
the three tracks with the highest load: freeze them.

Limits: a frozen track plays its render at the tempo of the freeze. After a
tempo change, go back to MIDI and freeze the track again. The render of a
session clip plays one pass of the clip, and the tail after the clip end is
cut.

A group track can only be bounced, not frozen.

**Bounce a time range to audio.** Select a time range on one or more tracks
(drag on an empty part of a track, Shift for more tracks). Right-click a clip or a track in the
range, or the ruler, and choose **Bounce to audio**. Without a time
range, the menu of a clip uses the time of the selected clips.

| Item | Result |
|------|--------|
| Keep the tail | The audio has the sound after the range too: the note ends, the reverb and the delay, at most 10 s. Without it, the audio ends with the range (a short fade). |
| To a new track | The audio goes on a new track below the source. The source does not change. The new track is muted, so the song sounds the same. |
| In place | The audio goes on a track below the source, and the clips of the range go away. A clip over an edge of the range is cut. One undo brings the clips back. |

- The audio has the sound after the devices of the track, before its fader. It
  has no sends, no return tracks and no master.
- The new track has the name "… (bounce)". It has the volume, the pan, the sends, the output, the track delay and the
  mixer automation of the source, and no devices. The devices are in
  the audio, so they do not process it a second time. The source keeps its
  devices for its other clips.
- After "In place" the song sounds the same. A second bounce in place of the same track uses the
  same audio track, if the range is free there.
- The difference from a freeze: a freeze changes the whole track and keeps the
  MIDI for "Back to MIDI…". A bounce in place changes one range, and only undo
  brings the clips back.
- A note that starts before the range does not play in the bounce. A message
  tells it. Start the range at the note to keep it.
- A track that takes its side-chain or its input from the source does not hear the
  bounce. A message names it.
- A group track, a frozen track and a track that plays the audio or the notes of another track
  cannot bounce in place: use "To a new track".
- A free-running LFO, a compressor or a delay with sound from before the range can
  make small differences: the render starts 2 s before the range, in silence.
- A synth with random phases (for example the saws of Supernova) starts each note with
  other random values when notes before it are gone. After a bounce in place, its later notes
  have the same sound but not the same samples.
- Console: `bouncerange <TRACK,TRACK,…> <BARS> [inplace] [notail]`.

**Return tracks and the master.** Right-click a return strip or the master
strip to add an effect, add a return track or delete a return track.

## 7. Clip editor

The clip editor is the "Clip" tab of the detail area at the bottom of the
window. It shows the notes of a MIDI clip, the step view of a clip on a drum
track, the warp markers of an audio clip on the timeline, or the clip
envelopes of a slot clip.

![The piano roll of a MIDI clip](images/features-piano-roll.png)
*The clip editor shows the notes and the velocities of a clip.*

- Click the name of a clip (a slot or a timeline clip) to select it. The
  "Clip" tab shows the selected clip.
- Double-click a clip to select it and to open the "Clip" tab.
- To make a MIDI clip, click "+ 4 bars" in an empty slot of a MIDI track, or
  right-click the slot and select "New clip", or right-click an empty place of a MIDI track row in the
  Arrangement view and select "Insert MIDI clip here". The editor opens the
  new clip.
- After a slot recording, the editor opens the new clip. The setting "Open
  the clip after a slot recording" turns this off.
- Click in the editor to give it the keys (arrows, Delete, Ctrl+C, Ctrl+U).
  A click in another view gives the keys back to that view.
- The editor keeps the zoom and the scroll of each clip (the last 64 clips).

Header strip, from left to right:

| Control          | Function                                                       |
|------------------|----------------------------------------------------------------|
| Title            | The track and the place of the clip, for example "Chords · scene 2" or "Chords · bar 9". |
| Name             | The clip name. Type a new name and press Enter.                |
| ■                | The clip color. "Color of the track" removes the clip color.   |
| Length           | The clip length in bars and beats, for example `2.0` or `1.3`. Drag or type. The loop ends at the clip end. |
| Loop             | Repeat the clip content.                                       |
| Loop from        | A looped MIDI clip: the loop start, for example `1.3` (bar 1, beat 3). The clip plays from its start one time, then repeats from the loop start to the clip end. |
| Launch mode, Grid | A slot clip: the launch mode and the launch grid ("Global" uses the launch grid of the Session view). |
| Envelope         | A MIDI slot clip or a timeline clip: show the clip envelopes under the notes or the warp view. "●" tells that an envelope has points. |
| Transpose, Gain  | An audio clip on the timeline: the transpose in semitones and the clip gain in dB. An audio clip in a slot has only the gain. |
| Follow           | Scroll the notes with the play position. The Arrangement view uses the same setting. |

A green line shows the play position while the clip plays: in the notes, the
lanes and the step view. The ruler above the notes shows the bar numbers and
the loop brace from the loop start to the clip end. A thin line shows the part
before the loop start. Drag the end of the brace to change the clip length. A
shorter clip keeps its later notes: a longer length shows them again. Drag the
start of the brace to change the loop start. Drag the middle of the brace to
move the loop.

Toolbar (one row):

| Control          | Function                                                       |
|------------------|----------------------------------------------------------------|
| Grid             | The grid for positions and lengths: Off, Auto, 1 bar, 1/2, 1/4, 1/8, 1/16 and 1/32. "Triplets" in the menu gives three steps in the time of two (1/8T, 1/16T). "Auto" follows the zoom: the smallest step of at least 12 points, for example "Auto (1/16)". The launch grid of the Session view is separate. |
| Snap             | Positions and lengths snap to the grid.                        |
| ✏ Draw           | Draw mode (B): a click adds a note, a drag along a row makes a note on each grid step, Shift and a drag draw one long note, a click on a note removes it. Without the Draw mode, a drag draws one note. |
| Scale            | A menu: "Project scale" (on or off), the root, the scale, "Snap new notes to the scale" and the fold (all rows, only the rows with notes, only the rows of the scale). The scale is the project scale: the transport bar shows it too. The rows of the scale notes are lighter, the root rows lighter still. A note outside the scale gets an orange edge. |
| Lane             | The lane below the notes: the velocity, the chance or one controller. |
| Quantize, ⏷      | A click quantizes the selected notes (or all notes, if none is selected). The arrow opens the strength, the swing, "Note ends" and "Quantize settings…". |
| Transform        | The tools of the selected notes, or of all notes without a selection (see "Transform tools" below). |
| Generate…        | Fill the loop (or the range of the selection) with new notes (see "Generate notes" below). |
| Step             | Step input (see "Step input" below).                           |
| …                | "Other clips" (the notes of the other clips of the track in grey), "Clips of other tracks" (in purple), the clip operations (see below) and "Export MIDI…" (a standard MIDI file). |

At the right, the toolbar shows the chord name of the selected notes (for
example "Am7" or "C/E"), the number of notes and of selected notes.

Quantize settings (Ctrl+Shift+U, or "Quantize settings…"): the grid, the
strength (100 % puts the notes on the grid), the swing (each second grid step
later, up to half a step), "Note ends" (also move the note ends) and "Also when
you record" (the record quantization of MIDI recordings). "Quantize now"
quantizes with these settings.

Mouse in the notes:

| Action                       | Result                                                     |
|------------------------------|------------------------------------------------------------|
| Drag an empty place          | Draw a note. It starts at the grid step under the pointer, and the drag to the right sets its length in grid steps. It ends in front of the next note of the row. The note sounds while you hold the button, but not while the song plays. Esc cancels it. |
| Hold the button on an empty place | Draw a note with the last length after 0.4 seconds. Then drag to change its length. |
| Click an empty place         | Set the insert position and clear the selection. A short click makes no note. |
| Double-click an empty place  | Add a note with the last velocity and the last length that you set (else one grid step and velocity 100). A new grid gives new notes one grid step again. |
| Ctrl+Alt+click, Ctrl+Alt+drag | Add or draw a note without snap.                          |
| Double-click a note          | Remove the note.                                           |
| Click a note                 | Select it. Shift and a click add it to the selection or remove it. |
| Ctrl+drag an empty place     | Select the notes in a box, also in the Draw mode.          |
| Shift+drag an empty place    | Add the notes in a box to the selection (in the Draw mode: draw one long note). |
| Drag a note                  | Move the selected notes in time and in pitch. With Shift: only the time or only the pitch (the larger move). With Ctrl: move copies, the notes stay. |
| Drag the right end of a note | Change the length of the selected notes.                   |
| Drag the left end of a note  | Change the start of the selected notes. The end stays.     |
| Alt and a drag on a note     | Change the velocity of the selected notes (up is louder). The value shows next to the note. |
| Alt+click a note             | Mute the note, or unmute it. On a selected note: all selected notes. A muted note is grey with a line through it. It stays in the clip, but it does not play. |
| Right-click a note           | The menu of the selected notes: Quantize, Quantize settings, Legato, Duplicate, Delete, Mute, Velocity (set, scale), Chance, Length (× 2, ÷ 2), Transpose (octave), Transform. |
| Right-click an empty place   | Paste here, Select all, Quantize all notes, Quantize settings, Generate…. |
| Click a grey or purple note  | Open the clip of that note ("Other clips" or "Clips of other tracks" must be on). |
| Click a key on the left      | Hear the note, also while the song plays. Select the notes of that pitch (Shift adds them). |
| Drag the keys up or down     | Scroll the pitches. The pressed key sounds.                |
| Ctrl+Alt and a drag on the keys | Change the row height.                                  |
| Drag the scroll bar at the right | Scroll the pitches. A press on its free part goes there. |
| Mouse wheel                  | Scroll the pitches. Shift: scroll the time. Ctrl: zoom the time. Ctrl+Shift: change the row height (6 to 24 points). |

A note that you draw, press or move sounds only while the transport is stopped. While the song or a
Session clip plays, also during a recording and its count-in, the clip plays the note at its place.

Hold a drag at an edge of the notes: the view scrolls, as in the Arrangement. This works for a
move of notes (also over the keys), a note end, a new note, the selection box, a line in the
velocity or the chance lane, the controller lane, the clip envelope and the loop brace. With Shift,
a move of notes scrolls only the time or only the keys. The scroll ends at the start and the end of
the clip and at the last key. Only the loop brace goes past the clip end.

On a track with a drum machine, the keys show the number and the name of each
pad, for example "1 Kick". A key lights when its pad plays. A drum clip without a saved view opens with the 16
pads in view. In a low detail area it opens with the first pads: scroll for
the others.

With a row height of 14 points or more, the keys show the name of each white
key, and the notes show their pitch. A note with a chance under 100 % has a
dashed border. Its hover text tells the chance.

Lanes below the notes:

- The buttons on the left select the lane: "Vel" (velocity), "Chance",
  "Bend" (pitch bend), "Mod" (mod wheel) and "CC…" (a menu with the sustain
  pedal, the channel pressure, the controllers of the clip and any CC number).
- Velocity and chance lanes: drag a bar up or down to set the value of its
  note and of the other selected notes. Drag on an empty place to draw a
  line: the notes under the line get the value of the line at their start
  (a crescendo in one drag). With Shift, only the selected notes change. The
  value shows next to the pointer during the drag.
- Controller lane: a value holds until the next value. Double-click an empty
  place to add a value. Double-click or right-click a point to remove it.
  Drag a point to move it. Drag an empty place to draw values on the grid:
  each grid step on the way gets a value. Draw back over the same place to replace the
  values. Shift and a drag on an empty place draw a ramp: a straight line of values
  from the press point to the pointer, one value each 1/64 note. Escape cancels a drag.
- "Key pressure" in the lane menu shows the polyphonic aftertouch of one key.
  Set the key in the field next to it.
- Drag the line between the notes and the lane to change the lane height.
  Sounder keeps the height in the settings.

Keys (after a click in the editor, when no text field has the focus):

| Key              | Function                                                      |
|------------------|---------------------------------------------------------------|
| Delete, Backspace | Remove the selected notes.                                   |
| Ctrl+A           | Select all notes.                                             |
| Esc              | Cancel a drag on the notes, else clear the selection.         |
| Tab, Shift+Tab   | Select the next or the previous note (in time, then in pitch). While the editor has the keys, Tab does not change the view. Use Ctrl+1 to Ctrl+9, Ctrl+Tab, Alt+4 and Alt+5. |
| Ctrl+C, Ctrl+V   | Copy the selected notes. Paste them at the insert position (the yellow line: the last click). |
| Ctrl+D           | Put a copy of the selected notes after them.                  |
| Up, Down         | Move the selected notes one semitone up or down. With Shift: one octave. |
| Left, Right      | Move the selected notes one grid step earlier or later. With Shift: one bar. |
| Alt+Left, Alt+Right | Make the selected notes one grid step shorter or longer.   |
| 1 to 9, 0        | Set the velocity of the selected notes: 1 is 12, 2 is 24, up to 9 (108). 0 is 127. |
| Ctrl+E           | Split the notes at the insert position into two notes.        |
| Ctrl+L           | Set the clip loop to the selected notes (whole beats).        |
| Ctrl+U           | Quantize the selected notes (or all notes) with the current settings. |
| Ctrl+Shift+U     | Open the quantize settings.                                   |
| Ctrl+Shift+E     | Step input on or off. While it is on, Right is a rest, Left goes back one step, Backspace goes back and removes the notes of the step. |
| B                | Draw mode on or off (only when the computer keyboard piano is off, Ctrl+Shift+K). |
| Ctrl+Z, Ctrl+Shift+Z | Undo, redo. Each edit of the notes is one undo step.      |

Example: a one-bar melody with the keys. Press B (Draw mode), click the steps
of the melody, press B again. Click the first note, then press Tab to go from
note to note: Up and Down change the pitch, Alt+Right makes a note longer, 1
to 9 set the velocity. Drag a line over the velocity lane for a crescendo and
press Ctrl+U to quantize.

### Transform tools

The "Transform" menu changes the selected notes, or all notes without a
selection. Each change is one undo step. The tools with a value have a field
next to them: set the value first, then click the tool.

![The menu Transform](images/guide-clip-transform.png)
*The "Transform" menu with its values.*

| Tool              | Result                                                        |
|-------------------|---------------------------------------------------------------|
| Legato            | Each note ends at the start of the next note.                 |
| Humanize          | Move the notes by chance, at most the time in ticks. Change the velocities (vel ±) and the lengths (len ±) by chance. |
| Length × 2, ÷ 2   | Make the notes twice as long, or half as long.                |
| Octave up, down   | Move the notes one octave.                                    |
| Split at the insert marker | Cut the notes at the yellow line (Ctrl+E).           |
| Scale step up, down | Move the notes one note of the project scale up or down. A note outside the scale first goes to the nearest note of the scale. Without a project scale, the tools use C major. |
| Invert            | Mirror the pitches: the highest note becomes the lowest note. |
| Reverse           | Play the notes from the last to the first.                    |
| Stretch × N       | Multiply the time from the first note and the lengths: 2 is twice as slow, 0.5 twice as fast. |
| Strum             | Play the notes of each chord one after the other, the ticks apart. A negative value strums down. The note ends stay. |
| Arpeggiate        | Play each chord as an arpeggio of steps of the ticks: up, down, up and down, or random. |
| Chop              | Cut each note into parts of the same length.                  |
| Join              | Join touching notes of the same pitch into one note.          |
| Velocity ramp     | Velocities in a line from the first value to the last value (a crescendo or a decrescendo). |
| Velocity spread   | Under 1: the velocities move toward their mean. Over 1: they move away from it. |
| Velocity range    | Each play gives a random velocity from the velocity to the velocity plus the range (a negative range goes down). The velocity lane shows the range as a thin bar. |

Note chance and velocity range: the same play gives the same notes. A render
of the same project gives the same audio.

### Generate notes

Click "Generate…" (or right-click an empty place). The window fills the loop
of the clip with new notes. If notes are selected, it fills the range of the
selection. "Replace the notes in the range" removes the old notes there first.

![The window Generate notes](images/guide-clip-generate.png)
*The settings of the generator "Melody".*

| Generator | Settings                                                           |
|-----------|--------------------------------------------------------------------|
| Rhythm    | Steps, hits and rotation of a Euclidean rhythm (the hits spread as evenly as possible on the steps), the note and the step length in ticks (240 is a 1/16 note). |
| Chords    | Scale degrees (for example `1,6,4,5`), triads or sevenths, the inversion, the octave and the length of each chord in bars. The chords use the project scale. |
| Melody    | The step length, the lowest and the highest note, the part of the steps without a note (rests) and a seed. The melody is a random walk in the project scale. The same seed gives the same melody. Click 🎲 for another seed. |
| Bass      | A clip with chords: the slot of the same scene on another track, or a timeline clip with the same start. The bass plays the lowest note of each chord, the octaves down, in steps of the ticks. |

### Step input

Step input puts notes into the clip one grid step at a time while the
transport stops.

![The insert marker of the step input](images/guide-clip-step-input.png)
*"Step" is on: the yellow area shows the step of the next note.*

1. Select the track of the clip, or another MIDI track with your keyboard. If
   the keys play the track of the clip, only its notes go in. Else the notes of
   the keys track and of all armed tracks go in.
2. Click "Step" in the toolbar (Ctrl+Shift+E). The insert marker becomes a
   yellow band of one step. Click in the notes to move it.
3. Play a note or a chord on a MIDI keyboard or the computer keyboard piano.
   Keys that you hold together make a chord. When all keys are up, the notes
   go in at the marker with the step as their length. The marker moves one
   step.
4. Press Right for a rest. Press Left to go back one step: the notes stay.
   Press Backspace to go back one step: the notes of that step go away.

The grid sets the step length: set the grid to 1/8 for eighth notes.

### Clip operations

The "…" menu has these operations of the clip:

- "Loop to selection" (Ctrl+L): the loop from the first selected note to the
  end of the last, on whole beats.
- "Crop to loop": remove the part before the loop start. The loop becomes the
  whole clip.
- "Duplicate loop": put a copy of the loop after the clip end. The loop gets
  twice as long.
- "Insert one bar at the marker" and "Delete one bar at the marker": move the
  later notes one bar later or earlier. The clip gets one bar longer or
  shorter.

![The menu with the clip operations](images/guide-clip-operations.png)
*The "…" menu of the clip editor.*

To split a timeline clip, use the Arrangement view. To make one clip
of several timeline clips, use "Consolidate".

### Project scale

The project has one scale, or no scale. Set it in the transport bar (the
button after the time signature: "Key" for no scale, "Key Am" for A minor,
"Key D dor" for D dorian), or in the "Scale" menu of the piano roll. The piano roll, the
tool "Scale step" and the generators use it.

![The menu Scale of the clip editor](images/guide-clip-scale.png)
*The menu of the scale A major in the clip editor.*

## 8. MIDI, instruments and recording

Sounder records in two ways:

- MIDI into a clip slot of a MIDI track, or into a session clip ("Overdub"),
  see below. The track needs no arm.
- MIDI onto the timeline of the armed MIDI tracks during the arrangement
  recording. With no armed track, the keys track records. If the transport loop wraps, the clip covers the loop range and
  keeps the notes of all passes (loop record). Turn off "Loop record keeps
  all passes" in the "Record ⏷" menu to keep only the last pass.
- Audio from an input device onto the armed audio tracks of the timeline,
  and the session clips that you launch (see
  [Arrangement view](#5-arrangement-view), "Arrangement recording").

Select the input device for audio recordings in the
[Settings](#12-settings).

A MIDI track has an instrument (the synth, the sampler, the drum machine, an
instrument rack or a CLAP instrument), or no instrument. MIDI clips give notes and controller values
(pitch bend, CC, pressure) to the MIDI effects of the track, then to the
instrument. A track without an instrument sends its MIDI only to the MIDI
output.

Each MIDI track has these MIDI settings (instrument box of the device panel, and
"Routing" in the mixer):

- ● (arm): the track records its MIDI input. A click arms only this MIDI
  track. Ctrl+click arms more than one track. Only "●", the track menu, a
  control surface or a command arms a track. A selection and a new track do not.
- Monitor In / Auto / Off: the track plays its MIDI input always, only when
  it is armed or is the keys track (default), or never.
- In: the input port ("All ports", "Computer keyboard" or one open port) and
  the channel ("All ch.", 1 to 16, or "MPE").
- "MPE" is for an MPE controller (lower zone). Channel 1 is for all notes. Each
  note comes on its own channel from 2 to 16, and the pitch bend, the CC 74
  (slide) and the pressure of that channel belong to the note. The clips
  record them as "Note bend", "Note slide" and "Key pressure" of the note (the
  "CC…" lane menu shows them). Plugins get them as note expressions. The
  synth uses them (see "Synth" below): the note bend moves the pitch of its
  note, and the matrix reads the note bend, the slide and the pressure.
  Synth (classic) and the sampler use the note bend. The drum machine does
  not use them.
- Out: the output port ("None", "All ports" or one open port) and the
  channel. The track sends its notes and controller values there. "MPE" in
  the channel menu
  sends each note on its own channel from 2 to 16 with its bend, slide (CC 74)
  and pressure. Channel 1 gets the values of the whole track. Console:
  `midiroute <TRACK> out all mpe`.
- MIDI files: a clip with note bends or note slides goes out as an MPE file.
  A file with notes on two or more channels from 2 to 16 and a pitch bend on
  such a channel reads as MPE.

![The MIDI settings of a track](images/guide-midi-routes.png)
*A click on the line "In: …" opens the MIDI settings of the track.*

#### Connect a MIDI keyboard

Plug in the keyboard, select a MIDI track with an instrument and play. Sounder connects a new
MIDI device by itself, at the start and while it runs. The status bar tells the name. If you
unplug the device and plug it in again, Sounder connects it again. If notes come in and no
track plays them, a message tells one time what to do.

![The MIDI inputs in the settings](images/guide-midi-inputs.png)
*Settings → MIDI. The devices are first. The ports of the system are at the end.*

Settings → MIDI and the MIDI window (File → MIDI…) show all input ports:

- The light of a port is on for a short time when notes or controller values come in. Only an
  open port has a light that works.
- A click opens or closes a port. Sounder keeps this choice: a port that you close stays closed
  until you open it, and a port that you open opens again at each start.
- "Connect a new MIDI device by itself" (Settings) turns the automatic connection off. Then only
  the ports that you opened connect.

These ports do not connect by themselves. A click opens a port:

- The ports of the system ("System: …", for example "Midi Through") and of other programs
  ("Program: …"). They are not a keyboard, and they can send the notes of Sounder back.
  One exception: a Bluetooth keyboard on Linux is a "Program: …" port. Open it one time.
- The second port of a device. A device can send each note on two ports.
- The ports of a control surface. Do not open them: its faders and buttons would send notes to the tracks.
- A port for which the system does not tell if it is a device. The status bar tells the name of a new one.
  This can occur with the MIDI service of new Windows versions and with some drivers on macOS.

On Windows, some drivers let only one program use a port. If another program needs the keyboard,
close its port in Sounder.

An export, the console, the MCP server and a start with `--no-audio` connect no new device. The console,
the MCP server and `--no-audio` open the ports that you opened by hand.

#### Ports, clock and controllers

You can open more than one MIDI port in the MIDI window or in the Settings. A click
on a port name opens or closes it. "Clock" sends the MIDI clock, start, stop
and the song position to an output port. "Follow clock" makes Sounder follow
the tempo, start, stop and song position of one input port. After a start
or a song position, Sounder also follows the beat: at each quarter note it
changes the tempo by at most 3 % until it is on the beat of the clock. A
distance of a quarter note or more makes it jump to the clock position.

A controller (CC) or a note with a MIDI learn connection changes only the learned
value: it does not go to the tracks. The project file keeps the MIDI learn
connections, but not those of the [buttons of the program](#buttons-of-the-program).

| Control (window)        | Function                                                   |
|-------------------------|------------------------------------------------------------|
| + Track → Add instrument… | Add a MIDI track with an instrument or without one. The keys play the new track. It is not armed. A right-click on a track header adds it after that track, in the same group. |
| ● (track header, mixer) | Arm the track. A click arms only this MIDI track, Ctrl+click arms more tracks. |
| In / Auto / Off, In, Out ("Routing" in the mixer) | The monitor setting and the MIDI routes of the track. |
| ● (transport bar)       | Record into the selected cell (Session view), or into the arrangement (other views). Ctrl+R does the same. See [The record button](#the-record-button). |
| ● Overdub (transport bar) | The armed MIDI tracks record their input into the session clips that play. With no armed MIDI track, the keys track records. The clips continue to play. A track with no session clip that plays records its controller values into the timeline MIDI clip at the play position. |
| Record ⏷ (transport bar) | "● Record to the arrangement", and all options of a recording: count-in, quantization of the recorded notes, overdub, "Loop record keeps all passes", punch in and out, "Open the clip after a slot recording". |
| Device panel            | The instrument parameters of a MIDI track, at the bottom of the window (see "Effects"). A double click on a control sets the default value. |
| Sample zone (sampler)   | Drop an audio file on it, or click it to load a sample. The root note (default C4) plays the sample at the original speed. |
| MIDI… (transport bar)   | The MIDI window: input and output ports, MIDI clock, computer keyboard, MIDI learn connections. |
| Right-click on a control (device panel) | "MIDI learn": then move a controller, or press a button for a switch or a list. "Remove MIDI connection" removes it. A connected control shows `CC <number>` or a dot. |
| Right-click on a fader, a pan control, a send, M or S | MIDI learn for the volume, pan, send level, mute or solo. |

### Control surfaces

Sounder drives a Mackie Control surface and a Launchpad. Add them in
Settings → MIDI: "+ Add a controller", then select the protocol, the
input port ("In") and the output port ("Out"). Do not also open these ports
in "MIDI inputs": Sounder does not connect them by itself. "Test" lights all lights for two seconds.

![A controller in the MIDI settings](images/guide-midi-surfaces.png)
*A new controller in Settings → MIDI. Select its ports.*

A Mackie Control surface (MCU, or a surface in its MCU mode) shows 8 tracks:

| Control               | Function                                                   |
|-----------------------|------------------------------------------------------------|
| Fader 1 to 8, master  | The volume of the track (-60 to +6 dB) and of the master. A volume change in the window moves the motor fader. A touched fader does not move. |
| V-Pot                 | The pan of the track. A push sets the center. The ring shows the pan. |
| Mute, Solo, Rec, Select | Mute, solo, arm and select the track. The lights show the state. |
| Bank ◀ ▶, Channel ◀ ▶ | Move the 8 strips by 8 tracks or by 1 track. |
| Play, Stop, Record, Cycle | The transport, the arrangement recording and the loop. |
| Rewind, Fast forward  | Move the play position by one bar. |
| Display               | The top row has the track names, the bottom row the volume in dB. |
| Meters                | The peak level of each track. |

A Launchpad (X, Mini MK3 or Pro MK3) goes into its programmer mode and shows
8 tracks × 8 scenes of the Session view:

| Control               | Function                                                   |
|-----------------------|------------------------------------------------------------|
| Pad                   | Launch the clip of the slot. A pad of an empty slot stops the clip of the track. |
| Right column          | Launch the scene of the row. |
| ▲ ▼ (top row 1 and 2) | Move the grid by one scene. |
| ◀ ▶ (top row 3 and 4) | Move the grid by one track. |
| Top row 8             | Stop all clips. It is red while a clip plays. |

The pad colors: dark is an empty slot, the track color is a clip that does not
play, green flashes for a clip that starts at the next grid step, green pulses
for a clip that plays, orange flashes for a clip that stops, red pulses for a
recording. When the surface closes, a Launchpad goes back to its own mode.

The computer keyboard (on by default, see the MIDI window):

![The Keys button in the status bar](images/guide-midi-keys.png)
*The button "Keys" shows the scale, the octave, the velocity and the track.*

| Keys                            | Function                                  |
|---------------------------------|-------------------------------------------|
| `A S D F G H J K L`             | White keys from C. `A` plays C3 at the start. |
| `W E T Y U O P`                 | Black keys.                               |
| `A` to `L`, `Q` to `P`          | With "Keys in scale": the project scale from its root, and one octave higher. |
| `Ctrl+Alt+K`                    | Turn "Keys in scale" on or off.           |
| `Z`, `X`                        | One octave down, one octave up.           |
| `C`, `V`                        | Velocity down, velocity up (20 to 127, start 100). |
| `Esc`                           | Stop the wait of MIDI learn.              |
| `Ctrl+Shift+K`                  | Turn the computer keyboard piano on or off. |

The keys do not play when a text field has the focus. When the window loses
the focus, all held notes end.

Make an empty MIDI clip:

- Session view: click "+ 4 bars" in an empty slot of a MIDI track, or select the slot and
  press N. The clip gets the length of its line, the clip editor opens it, and the keys
  play its track.
  A free row under the last scene becomes a scene.
- Arrangement view: double-click an empty place of a MIDI track. The clip
  starts at the grid position and is one bar long (two bars when the snap is
  1 bar or more). In Draw mode ("✏ Draw"), drag on an empty place to draw a
  clip of the drag length. The right-click menu has "Insert MIDI clip here".

### The record button

"●" in the transport bar and Ctrl+R do the same. The hint of the button names the target, for
example "Record into 6 Bass, line 2 (4 bars)".

| View and selection | "●" |
|--------------------|-----|
| Session view, an empty slot of a MIDI track | Record a new clip with the length of the line. It ends by itself. |
| Session view, a MIDI clip | Overdub into this clip. A second click ends it. |
| Session view, a slot that records or waits | End or cancel the recording, also when another slot is selected. |
| Session view, an audio slot, a slot of a group or no slot | Nothing starts. A message tells what to do. |
| Other views | Start the arrangement recording. |
| Each view, while the arrangement records | End the arrangement recording. |

To record into the arrangement from the Session view, click "● Record to the arrangement" in
the toolbar or in the "Record ⏷" menu.

![The menu of Record](images/guide-arrangement-record-menu.png)
*The menu "Record ⏷" of the transport bar.*

Recording into a clip slot:

1. Click the word "Empty" in a slot of a MIDI track, then click "●" in the transport bar. Or press
   R, or right-click the slot and click "● Record 4 bars". The track needs no arm. Without a
   MIDI device, play with the computer keyboard: the recording turns it on.
2. From stop, a count-in of one bar plays ("3…", "2…", "1…"), or the longer
   count-in of the "Record ⏷" menu. Then the other clips of the line and the recording
   start together.
3. Play notes. The slot shows the bar and the length: "● bar 2 / 4".
4. The recording ends by itself at the length of the line. The new clip
   plays on in a loop without a gap.

![A slot that records](images/guide-midi-record-slot.png)
*The red slot records. It shows the bar and the length.*

- **The line plays already:** the recording starts at the next pass of the line, so
  bar 1 of your take is bar 1 of the line. The slot shows the beats that are left.
  When another line plays, the line of the slot starts at the next grid step.
- **End earlier:** click the slot again. The recording ends at the next bar.
- **Cancel:** press Delete. Before the start, a click cancels it too.
- A note that you play a little before the start (up to 1/8 note) is the first note of the
  clip. A note that you hold over the end stops at the end.
- A take without notes makes no clip, and a message tells it.
- "More" → "Record without a length" in the slot menu records from the next grid step until you
  click the slot again, and does not start the other clips.
- The clip editor opens the new clip ("Open the clip after a slot recording" in the
  "Record ⏷" menu, on by default).

From the click to the end of the recording, the keys play the track of the slot,
also when they are pinned to another track. The notes go only into this slot.
Then the keys go back to their track. If they had no track, they stay on this one. The arm
of the tracks does not change.

Overdub into one clip:

1. Click a MIDI clip in a slot and click "●" in the transport bar. Or press R, or
   right-click the clip and click "● Overdub".
2. The clip starts at the next grid step if it does not play. A red "●" shows at
   the right end of the clip during the overdub. The computer keyboard is on.
3. Play notes. They go into this clip only, with the record quantization.
4. Click "●" on the clip or in the transport bar to end the overdub. The clip continues to play. The overdub
   also ends when the clip stops.

- Record quantization ("Record ⏷" in the transport bar, or "Also when you
  record" in the quantize settings of the clip editor, Ctrl+Shift+U): the
  note starts move to the nearest step of the grid. The default is 1/16.
  "None" keeps the played timing. The MIDI window shows the current value.
- The slot menu of a MIDI clip has "Put on timeline (bar 1, 4 times)": it
  copies the clip to the timeline of the track.
- A MIDI controller (CC) changes a learned value: volume (value 0 is silence,
  127 is +6 dB), pan, mute and solo (from value 64 on), and the instrument
  parameters on their scale.

MIDI files (`.mid`): drop a file on a clip slot of a MIDI track, on the
timeline of a MIDI track, or load it with "Load files…" (a new synth track).
All tracks and channels of the file go into one clip. "Export MIDI…" in the
clip editor saves a clip as a MIDI file.

The synth, the classic synth and the sampler: the pitch bend changes the
pitch (two semitones, or the "Bend range" of the synth), the mod wheel (CC 1)
adds vibrato, the sustain pedal (CC 64) holds the notes. The sampler and the
classic synth ignore the aftertouch. CLAP instruments get all controller
values as MIDI on channel 1.

### Synth

The synth is the built-in instrument of new MIDI tracks.

![The panel of the synth](images/features-synth-v2.png)
*The panel of the synth.*

The instrument box of the synth has these rows:

1. The title: the name, the preset, the voices that play and the unison
   copies of each voice ("4 voices · 2 unison"), the output meter. At the
   end of the title row are the piano strip and the scope: one period of the
   output of the synth. Noise and chords have no clear period: then the
   scope shows about 20 ms.
2. The synth header and the MIDI routes (see "The synth header and the
   preset browser" below). The button with "In: … · Out: …" opens the MIDI
   input, the monitor and the MIDI output of the track. "Routing" in the mixer
   has the same controls.
3. The page tabs in module groups (Osc, Wave, Mix, Filter, Route | Env, LFO,
   Matrix | FX, Voice | Mod). At the right of the tabs, the signal path
   (Osc ─ Mix ─ Filter ─ Amp ─ FX) shows the module of the open page in the
   accent color.
4. The page.

A step parameter (for example "Wave", "Octave" or "Target") has a menu in
place of a knob. Click the menu to open the list, then click a step. A
right-click on the menu shows the default value, MIDI learn and the other
items of the knob menu. A menu with a long step name takes the place of two
knobs, so it shows the full name ("Supersaw", "Osc 1 and 2").

| Page   | What it shows |
|--------|---------------|
| Osc    | The three oscillators side by side. The picture shows one cycle of the wave with its warps. While the synth sounds, a thin line behind it shows one period of the output. Drag left or right on it to change the shape (the pulse width or the table position). |
| Wave   | For each oscillator: the user table ("Import…", "Clip", "Factory", "Edit…", "✕"), the 3D view of the frames, the cycle with the warps, the table, the position (shape) and the two warps (see "Wavetables and warps" below). "Warp quality" after the tabs sets the oversampling of the warps. |
| Mix    | The mixer (sync, FM, ring, sub, noise) and the unison. |
| Filter | The curve of both filters with the spectrum of the synth output behind it. Drag the handle left and right for the cutoff of filter 1, up and down for its resonance. The curve shows the settings without the envelope and the modulation. While a note sounds, a thin line shows the curve that the filter envelope of the newest voice moves the filters to. A filter with the type "Drawn" shows the editor of its response next to the curve (see "The voice route and the insert effects" below). |
| Route  | The voice route as a graph: the blocks of a voice, the links between them with their levels, and the knobs of the selected block (see "The Route page" below). |
| Env    | The three envelopes with handles. Drag the peak for the attack, the corner for the decay and the sustain, the end for the release. Drag up or down inside the shape for the curve. A dot for each voice that sounds moves along the shape. |
| LFO    | The shape of each LFO. An LFO in the mode "Retrigger" shows a dot for each held voice. A free LFO shows one dot while a note sounds or the transport plays. |
| Matrix | The used slots of the matrix: an on/off box, source, target, amount and a trash button. A slot that is off keeps its settings: turn it off to hear the sound without it. "+ Slot" adds LFO 1 on the cutoff of filter 1. |
| FX     | The effect chain after the voices: hyper/dimension, distortion, flanger, phaser, chorus, delay, compressor (OTT style), reverb, EQ and filter, in the order that you set (see "The effect chain" below). |
| Voice  | The voice mode, glide, polyphony, bend range, transpose, the output and the macros. |
| Mod    | The routes of the Mod kit and the editors of its LFOs, envelopes and lanes (see "The Mod kit" below). |

Modulation on the knobs:

- A knob that a slot or a route modulates has a colored ring outside the
  dial: the range of the modulation, in the color of the source. The rail
  shows the color of each source: LFO 1 is green and LFO 2 is blue. LFO 1 to
  4 and envelope 1 to 4 have different colors.
- Drag a source from the "Sources" rail onto a knob: a new route of the Mod
  kit modulates the knob with 50 %. Then drag the knob up or down to set the
  depth (see "The Mod kit" below).
- Right-click a knob → "Modulate in the matrix" → a source puts it into a free slot
  of the matrix. "Remove … modulation" clears the slot. A slot has no
  modulation card: change its amount on the "Matrix" page.

The parameter groups of the synth:

| Section    | Parameters |
|------------|------------|
| Osc 1, 2, 3 | Wave (saw, pulse, triangle, sine, table), table (Basic, Harmonics, Vocal, Pulse, Organ, User), shape, octave, semi, fine, level, pan. Shape: the width of the pulse (50 % to 5 %) or the position in the wavetable. Warp 1 and warp 2 with depth 1 and depth 2, and the source of the FM, AM and RM warps (Osc 1, Osc 2, Osc 3, Noise). |
| Mixer      | Hard sync (oscillator 2 restarts with oscillator 1), FM (oscillator 1 moves the phase of oscillator 2), ring mod (oscillator 1 × oscillator 2), sub level, wave (sine, square, triangle, saw) and octave (one or two octaves below oscillator 1), noise level and type (white, pink, brown, crackle, vinyl, digital, wind, metal, breath), noise pitch and noise key track. |
| Unison     | Voices (1 to 16 copies of each oscillator), detune of the outer copies in cents, spread in stereo, blend (the level of the outer copies against the center copies), curve (the places of the copies between the center and the outer detune), warp spread (each copy gets another warp depth) and phase random (each note starts the copies at random phases). |
| Filter 1, Filter 2 | Type (low, high and band pass with 12 or 24 dB/octave, notch, ladder, formant, SVF morph, diode, Sallen-Key, comb +, comb -, phaser, vowel, drawn), cutoff, resonance, drive, key track, env (octaves of the filter envelope), morph. Filter 2 is off by default. Routing: serial or parallel, with a balance for parallel. The formant filter reads the cutoff as the vowel: from A (low) to U (high). See "The voice route and the insert effects" for the new types. |
| FX 1 to FX 4 | The insert effects of each voice: type, amount, freq, key track, feedback, mix. They play only when the voice route has a link through them. |
| Amp, Filter env, Mod env | Attack, decay, sustain, release, curve (-1 slow to 1 fast), velocity (how much the velocity changes the level). The amp section also has the level. |
| LFO 1, LFO 2 | Shape, rate in Hz, sync (a note value instead of the rate), delay and fade after the note start, mode: "Retrigger" (starts again with each note), "Free" (each voice runs on), "Mono" (one LFO for all voices). |
| Matrix     | 16 slots: a source, a target and an amount (-100 % to 100 % of the target range). |
| Voice      | Mode (poly, mono, legato), glide (off, always, legato) and glide time, polyphony (1 to 32 voices), bend range, transpose. |
| Effects    | The effect chain: hyper/dimension, distortion (the older drive with the modes soft, tube, hard, fold and crush), flanger, phaser, chorus, delay (synced or free), compressor, reverb, EQ and filter, each with an on switch. "FX chain 1" to "FX chain 10" set the order. |
| Output     | Oversample (the filters run two steps for each sample: a cleaner high resonance and drive), volume, warp oversample (on the page "Wave": see "Wavetables and warps" below). |
| Macros     | Macro 1 to 8: matrix sources. Map a rack macro or a MIDI controller to them. |

Matrix sources: amp env, filter env, mod env, LFO 1, LFO 2, velocity, key,
mod wheel, pitch bend, aftertouch, note pressure, note slide, random (a new
value for each note) and macro 1 to 8. The targets are the continuous
parameters of the oscillators, the mixer, the unison, the filters, the
envelopes, the LFO rates and the transpose. The slots 1 to 3 start with the
note slide, the note pressure and the aftertouch on the cutoff of filter 1: an
MPE controller or the aftertouch of a keyboard opens the filter at once.

#### The synth header and the preset browser

Synth v2, Synth (classic), Sounder Patch and the Sounder synth plugins
(Supernova, Mono, MDRC, FM6, Workstation, Sketch) have the same header above their
knobs:

- The preset name with "⏷" opens the preset browser:
  - The search field finds the names, the tags and the descriptions.
  - The chips filter by category (bass, lead, pad, keys, pluck, arp, bell,
    brass, strings, drone, FX, drums). The number on a chip is the count of
    its presets.
  - "★ Favourites" shows only your favourites. The star (☆ or ★) in front of a
    preset adds it to the favourites or removes it. The favourites are the
    favourites of the browser: the settings keep them.
  - Click a name to load the preset. The browser stays open, so you can hear
    one preset after the other. Point at a factory preset for its
    description. Click outside the browser to close it.
  - A dot after the name ("Warm pad •") tells that you changed the sound after
    the load (not for a plugin).
- The chips after the name show the category and the tags of the preset.
- ◀ and ▶ load the previous or next preset of the same category.
- "Save" writes your changes into your preset (a factory preset does not
  change). "Save as…" asks for a name and tags. The first tag is the
  category.
- "Init" loads the default sound. "Random" loads a random preset of the same
  category.
- A and B: two states for a compare. Click the other letter to hear the other
  state. B starts as a copy of A. "A→B" copies the state that plays to the
  other one. The state is the whole sound: the values, the Mod kit, the
  tables, the voice route and the effect chain (a plugin: its full state).
  Each swap is one undo step.
- "Mutate" moves each knob by a random step. The slider sets the largest step
  (1 % to 100 % of the knob range). Many clicks stay near the sound that you
  loaded: each click also pulls the knobs back to it. Your own change of a knob
  makes a new start. The level and the volume, the pitch, the voice count, the
  split and the arpeggiator swing do not move. The knobs that can make a sound
  silent (for example attack, sustain, cutoff and the levels of the oscillators)
  move by a quarter of the step. Each "Mutate" is one undo step: Ctrl+Z goes back.
- "Large" (only MDRC) opens the synth in a large window. See "MDRC" below.
- FM6 also has "Import .syx…" and "Export .syx…".

![The preset browser of a synth](images/guide-synth-presets.png)
*The preset browser with the categories and the search.*

#### One window style for all synths

The Sounder synth plugins use the same window style as Synth v2:

- The page tabs in the first row, and the source chips of the Mod kit next to
  them (Supernova and Mono). The last tab "Mod" shows the routes and the
  editors of the Mod kit.
- Each page has blocks side by side: a title, a display and the knobs.
- The displays: one cycle of the oscillator with the output of the synth
  behind it, the filter curve with a handle (drag it for the cutoff and the
  resonance) and the curve that the filter envelope moves it to, the
  envelopes with handles and a dot for each voice, the LFO shapes with a dot.
- The knobs are the same in all synths: point at a knob for its name and
  value, drag up or down, Shift + drag for fine steps, double-click for the
  default value, click to type a value, right-click for more.

| Synth | Pages |
|-------|-------|
| Supernova | Osc (oscillators 1 and 2, mix, pitch envelope), Filter, Env, LFO, Voice (voice, layers), Arp (arpeggiator, motion), FX (chorus, delay), Mod |
| Mono | Osc (the oscillator mixer, sub, envelope modulation), Filter, Env, LFO, Voice (voice, arpeggiator), Mod |
| MDRC | Sound (oscillators 1 to 3, filter, chip, voice, vibrato), Tables (the frame tables), Mod |
| Sketch | One page without tabs: Osc, Filter, Env, LFO and Voice in one row. A small wave shows in the free knob cell of Osc and LFO. |
| FM6 | Global (algorithm, LFO, voice), Pitch env, Op 1 to Op 6 |
| Workstation | Osc, Filter, Env, LFO, FX, Combi (timbres 1 to 4), Combi 5-8 |

Sounder Patch keeps its own panel (see "Sounder Patch" below) with the same
knobs and tabs.

#### The skin of each synth

Each synth has its own skin, so you can tell the synths apart at a glance.
The controls stay the same: only the colors and the paint of the knobs
change. The skin has a color for the dark theme and one for the light theme.
The high contrast theme uses the dark color of the skin.

| Synth | Accent | Knobs | Other |
|-------|--------|-------|-------|
| Synth | Steel blue | Ring (an arc around the dial) | Tabs in module groups, the signal path |
| Supernova | Violet | Ring, larger hero knobs | A gradient line along the top of the panel, tabs in capitals |
| Mono | Amber on a warm panel | Cap (a filled dial with a pointer, the name under it) | One page, values in monospace, smaller knobs, a frame around each block, switches |
| FM6 | Teal on a navy panel | Slim (a thin arc and a large value) | Values in monospace |
| Workstation | Cyan | Ring, smaller | |
| MDRC | Brick red on a gray-green panel | Slim, smaller | A frame around each block |
| Sketch | Lime | Slim, smaller | One page, a compact header |
| Synth (classic) | Sand | Cap | |
| Sounder Patch | Gray | Ring | A compact header |

The accent colors the knob arcs, the selected tab, the lines of the
displays and the instrument badge in the track headers. The panel fill
has a little of the accent. A compact header has no tag chips, no "Random"
and no "Mutate".

The displays draw again only while a voice sounds or the transport plays.
The voice dots come from the notes of the track: they are exact to about 30
ms.

#### The home view of each synth

Four synths open on a home view of their own. All parameters stay on a page
or on the home view.

- **Supernova**: the Osc page shows the unison spread. Each line is one saw
  of one unison voice. The distance from the middle is the detune, the
  height of the side lines is the mix of the side saws. Click or drag in the
  spread to set the detune and the mix. The knobs at the right of the spread
  are larger: the wave, "Control 1", "Control 2", "Unison" and "Unison
  detune". The tabs show their names in capitals, and a gradient line runs
  along the top of the panel.
- **Mono**: one page without tabs, like a hardware synth. The modules are in
  the order of the signal: Osc, Sub, Filter 1, Filter 2, Filter env, Amp,
  LFO 1, LFO 2, Voice, Arp and Seq. In a narrow panel the module row
  scrolls sideways. A step parameter with 4 or fewer steps (for example
  "Legato" or "Sub wave") shows its steps as switches: click a switch. The
  row under the modules is the note sequencer: a box for each step. Click a
  box to change the step between a note and a rest. Click "SEQ ▸" to open
  the full sequencer (the note, the length, the velocity, slide and
  accent). A high panel shows the full sequencer under the modules. While the
  sequencer plays, a frame marks the step that plays now. "Mod ▸"
  at the right end opens the Mod page, "◂ Panel" goes back.
- **FM6**: the Routing page is the home page: the operator graph, the
  matrix, the knobs of the selected operator and the output levels of the 8
  operators as bars. Click an operator in the graph or its number (1 to 8)
  to select it. The line under the numbers shows the frequency ratio and the
  level of the selected operator. The page "Ops" shows the envelopes of the
  operators in a picture, and the knobs and the keyboard scaling of the
  selected operator (see "FM6" below). The other pages are "Global",
  "LFO", "Pitch" and "Mod".
- **Workstation**: an LCD strip under the header shows the preset, the mode
  (program or combi with the parts that play), the number of sample zones
  and the voices that sound. The home page "Program" shows the program list
  at the left (click "PROG" or "COMBI", then click a preset to load it), the
  zone map in the middle and the part strips T1 to T8 at the right. Click or
  drag a part strip to set the level of the part, or its lower bar to set the
  pan. The bar at the bottom shows the key range of the part. The "Combi"
  pages change all part settings.

Sketch shows one page with a compact header and the "Mod ▸" button. The
picture at the right end shows the curve of its filter from 20 Hz to 20 kHz,
with the spectrum of the synth behind it. Drag the handle "F" left and right
for the cutoff, and up and down for the resonance. Hold Shift for fine steps.
Double-click the handle for the default values. While a note sounds, a thin
line shows the filter that the envelope of the newest voice moves. Synth,
Synth (classic) and Sounder Patch keep their pages.

![The panel of Sketch with the filter curve](images/guide-synth-sketch.png)
*The panel of Sketch with the curve of its filter.*

#### The Mod kit (routes without slots)

Synth v2, Supernova and Mono have the Mod kit: one modulation system that
the Sounder synths share. The 16 slots of the Synth v2 matrix stay. In
addition, the synth keeps a list of routes. The list has no slots: it holds
up to 256 routes.

![The modulation card of a knob](images/guide-synth-card.png)
*LFO 1 moves the cutoff. The card sets the depth.*

A route has:

- A source: LFO 1 to 8, Env 1 to 6, Macro 1 to 8, velocity, release
  velocity, key, aftertouch, note pressure, note slide, note bend, pitch
  bend, mod wheel, random, voice (the voice number), note on and note off
  (1 in the first 0.33 ms of the note or of its release), follower (the level
  of the synth output) and lane 1 to 4 (the performer).
- A target: a continuous parameter of the synth (the targets of the slots and
  the key tracking of the filters), or the amount of another route (the
  modulation of a modulation).
- An amount from -100 % to 100 % of the target range. For a parameter on a
  log scale (the cutoff, the times) it is a part of the octaves of the range.
- Bipolar (on or off): a source from 0 to 1 moves the target to both sides of
  its knob value.
- A curve from -1 to 1: a positive curve moves fast at the start, a negative
  curve moves slow at the start.
- An aux source: the amount times the aux value.
- On or off.

In Synth v2, LFO 1 and 2 are the LFOs of the panel. Env 1 to 3 are the amp,
filter and mod envelopes. The Mod kit adds:

| Modulator | Settings |
|-----------|----------|
| LFO 3 to 8 | A drawn shape of up to 32 points. Each point has a value, a curve to the next point, or a step. Rate in Hz or a note value (sync), start phase, delay, rise (a fade-in), mode: "Retrigger", "Free" (with sync it follows the song position), "One-shot" (one cycle, then the end value) and "Envelope" (one cycle that waits at the sustain phase while the note is held). |
| Env 4 to 6 | DAHDSR: delay, attack, hold, decay, sustain, release, with a curve for the attack, the decay and the release. |
| Lane 1 to 4 | The performer: up to 64 steps, each with a value from -1 to 1, and a glide with a curve to the next step. The step length is a note value or a rate. A lane starts again with each note, or follows the song position. |
| Follower | The level of the synth output with a gain, an attack and a release. |

The routes to the amp level, the FM and the ring mod move sample by sample:
a fast LFO on the level gives a tremolo without steps.

Edit the routes with the console (or the MCP `console` tool for agents):

```
mod 3                                        (show the routes of track 3)
mod 3 add "LFO 1" "Filter 1 cutoff" 0.4     (add a route)
mod 3 set 1 amount=-0.5 curve=0.6 bipolar    (change route 1)
mod 3 set 1 aux="Mod wheel"                  (scale route 1 by the mod wheel)
mod 3 set 1 off                              (keep route 1, but stop it)
mod 3 remove 1                               (remove route 1)
mod 3 lfo 3 rate=4 shape=square mode=oneshot (LFO 3: rate, shape and mode)
mod 3 lfo 4 sync=0.5 points=0:1,0.5:-1:step  (LFO 4: an 8th note, drawn points)
mod 3 env 4 attack=0.2 decay_curve=0.8       (Env 4)
mod 3 lane 1 steps=1,0,-1,0.5 sync=0.25      (lane 1: four 16th steps)
```

A route from a kit modulator that does not exist yet (for example LFO 5)
adds the kit modulators up to it with the default settings: a triangle at
2 Hz, an envelope with a short attack, and a lane of 16 steps at 0. Type
`help` in the console for all settings.

Each change is one undo step. The synth plays on during the change. The
project file keeps the routes and the modulators (format version 17). An older
project opens with the same sound: the slots of the matrix play as before.

**Routes in the window.** The "Sources" rail is at the left of the pages
of the synth panel. It shows the sources of the synth in groups, each group
in its color: LFOs (green), envelopes (orange), macros (yellow), lanes
(cyan), the keys and the controllers (violet and blue: velocity, key, mod
wheel, aftertouch), the note and random sources (pink) and the follower
(gray). A thin line separates the groups. Each source has an icon, its name,
a small meter and the number of its routes. A source without routes has
pale text. Put the pointer on a source to see its routes.

The rail shows the LFOs and the envelopes that the synth has, the next new
one of each kind, the first two macros, velocity, key, mod wheel,
aftertouch and each source with a route. "+ more…" shows all sources, and
"− less" shows the short list again. The meter shows the live value of the
LFOs, the kit envelopes and the key for the newest note. The other
sources show no meter (also the LFO of FM6: its speed is not in Hz). The
matrix page of Synth v2 shows no rail. Until the synth has a route, a text
under the sources tells what to do first.

1. Drag a source onto a knob. The knobs that can take a route get a halo in
   the color of the source, and a tag above the knob under the pointer
   shows the result, for example "LFO 1 → Cutoff". The drop makes a route
   with a depth of 50 %.
2. Or click a source to arm it, then click a knob. The result is the same,
   and the source disarms. Hold Shift for the click to keep the source armed
   for more knobs. Press Esc or click the source again to disarm it.
3. Now the knob is in the depth mode. It shows a wide ring and the text
   "depth +50 %". Drag the knob up or down: the depth changes, and the value
   of the knob stays. Hold Shift for fine steps. A negative depth moves the
   knob the other way.
4. Click outside the knob or press Esc: the knob turns its value again. The
   depth mode also ends after 3 seconds without a movement on the knob or on
   its card. The card then stays open.

A source that moves the knob already makes no second route: its depth mode
opens again. A route from a new kit modulator (for example LFO 3) adds the
modulator. The drop is one undo step, and the depth drag after it is one
more: the first Ctrl+Z puts the depth back to 50 %, the second one removes
the route.

**The modulation card.** The card opens next to the knob after a drop, or
when you click a ring of the knob. It shows:

- The route, for example "LFO 1 → Cutoff". A knob with more routes shows a
  button for each source above it.
- "Depth": -100 % to 100 % of the range of the knob. Double-click: 0.
- "Range": the lowest and the highest value that the route gives.
- "± Both directions": the route moves the knob to both sides of its value.
  A source of the synth from -1 to 1 (an LFO) always does this. For a modulator of the
  device chain you can change it (see "Modulators").
- "On": turn the route off to hear the sound without it. For a modulator of the
  device chain, this turns off the modulator with all its targets.
- "Edit LFO 1": go to the page with the settings of the source. An LFO, an
  envelope and a lane have this button.
- "Remove": remove the route.

Esc or a click outside closes the card. "Modulation…" in the right-click menu
of the knob opens it too.

**The rings.** A route shows a ring outside the dial in the color of the
source: the range of the modulation. A bipolar route shows the ring to both
sides. A route that is off shows a pale ring. The rings of the 16 slots are
outside the rings of the routes. While a note sounds, a dot on the ring shows
the value now, if the source has a meter in the rail. Put the pointer on the
knob to see its routes with their depths. Alt+drag on the knob changes the
depth of its newest route (the outer ring) without the card.

Right-click a source to see each of its routes with its amount, "±", "On" and
a remove button. "Remove all routes" removes the routes of the source.
"Edit..." shows the page with the settings of the source.

Click "◂" at the top of the rail to fold it to a strip of color dots. A
filled dot has routes. Click "▸" to open the rail again. Each synth panel
keeps its fold state while the program runs. A narrow panel shows the
button "Sources ⏷" at the end of the tab row in place of the rail. The
button opens the rail in a popup.

The "Mod" page has the route list and the editors of the kit modulators:

- The route list: source, target (a parameter or the amount of another
  route), amount, bipolar, curve, aux source, on and remove. "+ Route" adds
  a route from LFO 1.
- A tab for each kit LFO, envelope and lane, and "+ LFO", "+ Env" and
  "+ Lane".
- The LFO editor: drag a point to move it. Double-click adds a point.
  Right-click on a point removes it. Shift+click on a point makes it a step
  (the value stays until the next point). Alt+drag up or down on a line
  changes its curve. "Snap" puts the points on a grid of 4, 8, 16 or 32
  parts. The buttons Sine, Triangle, Saw, Ramp and Square replace the shape.
  Below: the sync (a note value or "Free" with a rate in Hz), the mode, the
  start phase, the delay, the rise and the sustain phase.
- The envelope editor: the shape of the DAHDSR envelope and its times, the
  sustain level and the three curves.
- The lane editor: click or drag to set the steps (with the snap grid).
  Right-click on a step for a glide to the next step. Above: the number of
  steps, the step length, the rate and "Retrigger".

Supernova, Mono, MDRC, FM6 and Workstation show the same rail and rings, and the
route list and the editors on their "Mod" page. A synth with the Mod kit in
a chain of an instrument rack has a "Mod kit" section below its knobs, with
the rail at the left of the route list. The routes of a synth in a rack chain
make a new render graph at each change: a held note can stop.

| Synth | Own sources | Kit LFOs and envelopes | Targets |
|-------|-------------|------------------------|---------|
| Synth v2 | LFO 1 and 2, Env 1 to 3 (amp, filter, mod), the macros, MPE, voice, follower | LFO 3 to 8, Env 4 to 6 | the targets of the slots and the key tracking |
| Supernova | LFO 1 and 2, Env 1 to 3 (amp, filter, pitch), note pressure (the channel pressure), voice | LFO 3 to 8, Env 4 to 6 | the oscillator controls, osc 2 coarse and fine, ring, cross mod, balance, pitch env depth, cutoff, resonance, key track, filter env amount, the LFO 1 and 2 amounts |
| Mono | LFO 1 and 2, Env 1 and 2 (amp, filter) | LFO 3 to 8, Env 3 to 6 | the oscillator levels, width, metalizer, cutoff, resonance, drive, brute factor, key track, env amount, the LFO 1 amounts and the vibrato |
| MDRC | Env 1 to 3 (the envelopes of the oscillators 1 to 3) | LFO 1 to 6, Env 4 to 6 | the pulse width, semitones and fine of each oscillator, cutoff, resonance, key track, velocity to cutoff, character, noise floor, unison detune, width, glide, velocity to level, the vibrato, level |

All of them have velocity, release velocity, key, mod wheel, aftertouch, pitch
bend, random, note on, note off and lanes 1 to 4. Supernova, Mono and MDRC keep
their routes in the plugin state (a line `kit 1 …`): the project and the
plugin presets have them. A plugin state without the line has no routes, so
an old project sounds as before. Supernova and Mono run the kit once each
32 or 16 frames. MDRC runs one set of modulators for each chip, once each 64
frames: with "Three notes", the three notes share it.

**Presets.** A Synth v2 preset keeps its routes and kit modulators (a line
`kit 1 …` after the values). A preset without the line loads with no routes.
"Init", "Random" and the A/B compare change the routes too (see "Init, Random
and A/B").

#### Wavetables and warps

Each oscillator of Synth v2 can play a user wavetable: up to 256 frames
(single cycles). The position (the "Shape" knob) moves through the frames
with a crossfade. A route of the Mod kit or a slot can move the position: an
LFO on "Osc 1 shape" sweeps through the table.

Get a table:

- **A WAV file.** On the Wave page, click "Import…" above the oscillator. The
  import reads the file in this order:
  1. A `clm` chunk (the format of Serum): frames of the size in the chunk.
  2. A length that is a multiple of 2048 samples: frames of 2048 samples.
  3. A length of 256 to 4096 samples: one frame (one cycle).
  4. Other audio: a sample. The import finds its pitch and cuts 64 frames of
     one cycle each, from the start to the end of the sample.
- **An audio clip of the project.** Click "Clip" and select the clip. The
  import cuts the clip (up to 20 s) into 64 frames at its pitch.
- **A factory table.** Click "Factory" and select a table. The program makes
  28 tables of 32 frames each. No table comes from another product. The
  groups are Basic (Basic Shapes, PWM, Skew Triangle), Harmonic (Harmonic
  Sweep, Odd Harmonics, Even Harmonics, Partial Scan, Organ Drawbars, Comb
  Sweep, Bell Bright), Vocal (Vowels AEIOU, Choir Ooh Aah, Formant Sweep,
  Talk Yeah), FM (FM Sweep, FM 2 to 1, FM 3 to 1, FM Feedback), Sync (Sync
  Saw, Sync Square, Sync Sine), Digital (Bit Crush, Sample Steps, Digital
  Glitch), Noise (Noise Spectra, Noise Grit) and Drive (Wavefold, Phase
  Distortion). The browser has them too, in the category "Wavetables". A
  double-click or a drag onto a track with Synth v2 puts the table on
  oscillator 1.
- **The editor.** Click "Edit…" (see "The wavetable editor" below).

The import sets the wave of the oscillator to "Table" and the table to
"User". Each frame becomes 2048 samples without DC. The loudest frame gets a
peak of 1. "✕" removes the table. Each change is one undo step and makes the
synth again: notes that play stop.

The synth makes band-limited copies of each frame. The oscillator reads the
copy whose highest harmonic stays below half the sample rate, with a cubic
interpolation. The aliasing stays under -95 dB from 30 Hz to 10 kHz.

The Wave page shows two pictures for each oscillator. The left picture is
the 3D view: the cycle over the full range of the shape (the frames of the
table, or the pulse widths), the first frame in front. The bright line is
the position now. The text names the user table. The right picture is one
cycle with the warps. A drag left or right on a picture changes the shape.

##### The wavetable editor

Click "Edit…" above an oscillator on the Wave page. The editor window edits
the user table of that oscillator. An oscillator without a table gets a new
table at the first edit. Each edit is one undo step (Ctrl+Z). The synth
makes the band-limited copies again after each edit: notes that play stop.

![The wavetable editor](images/guide-synth-waves.png)
*The wavetable editor with a table from a formula.*

- **Frame.** The arrows and the number select the frame that the canvas and
  the bars edit. A click on the 3D view selects a frame too. "Add" puts a
  sine frame after the frame, "Copy" puts a copy after it, "Remove" removes
  it. "Normalize" brings the peak of each frame to 100 %. "Remove DC" removes
  the mean of each frame.
- **Draw, Line, Curve.** Drag on the canvas. "Draw" follows the mouse. "Line"
  draws a straight line from the press to the mouse. "Curve" draws a curve
  with the bend (above 0 slow at the start, below 0 slow at the end). The
  edit goes into the table when you release the mouse button.
- **Harmonics.** The bars under the canvas show the harmonics 1 to 64 of the
  frame. The upper row is the level (a square root scale), the lower row is
  the phase (-180° to 180°). Drag on a row to set the harmonics.
- **Formula.** Type a formula and click "To frame" (this frame) or "New
  table" (a new table with the number of frames next to the button). `x` is
  the phase in the cycle (0 to 1), `y` is the position of the frame in the
  table (0 to 1). The window shows an error with its place while you type.
- **Key frames and morph.** Select "Key frame" on the frames that you want
  to keep. "Morph" makes a table with the number of frames next to the
  button: the key frames move to the same place in the table, and the frames
  between them come from a morph. "Crossfade" mixes the samples. "Spectral"
  mixes the level and the phase of each harmonic: the harmonics move from
  one key frame to the next without a dip in the level.
- **Stretch.** "Apply" stretches the distances between the harmonics:
  harmonic `h` moves to `1 + (h - 1) × (1 + amount)`. The amount grows from 0
  on the first frame to the slider value on the last frame, so the position
  sweeps the stretch. A table of one frame first becomes 64 copies. An amount
  of 1 turns a saw into a square on the last frame.
- **Remap curve.** The square shows the curve of the "Remap" warp. Drag on an
  empty place to add a point, drag a point to move it, right-click a point
  to remove it. "Off" removes the curve.

The formula language:

| Part | Items |
|------|-------|
| Names | `x`, `y`, `pi`, `e`, `rand` (a random value from -1 to 1 for each sample, the same in each run) |
| Functions | `sin cos tan abs sign floor min max pow exp log sqrt`, `select(c, a, b)` |
| Operators | `+ - * / %`, `^` (power), `< <= > >= == !=` (1 or 0), `&& || !`, `c ? a : b` |

Examples:

```
sin(2*pi*x)                                   (a sine)
sin(2*pi*x) * (1 - y) + (2*x - 1) * y         (a sine that morphs into a saw)
x < 0.5 - 0.45*y ? 1 : -1                     (a pulse that gets narrow)
sin(2*pi*x + 4*y*sin(2*pi*x))                 (an FM sweep)
floor(sin(2*pi*x) * 8) / 8                    (a sine with 16 steps)
```

Each oscillator has two warps. A warp changes the wave before you hear it.
The depth goes from 0 (no change) to 100 %. Warp 1 comes before warp 2.

| Warp | What it does |
|------|--------------|
| Sync | Plays the wave up to 16 times in one cycle (a hard sync inside the wave). |
| Bend +, Bend - | Squeezes the wave to the middle of the cycle (+) or to its ends (-). |
| PWM | Plays the wave in a shorter part of the cycle and holds its end value for the rest. |
| Asym +, Asym - | Slow in the first half and fast in the second (+), or the opposite (-). |
| Flip | Turns the wave over from a point of the cycle to its end. |
| Mirror | Plays the wave forward, then backward. |
| Quantize | Fewer levels of the value: a rough, digital sound. |
| Remap | Reads the wave through a drawn curve (draw it in the editor, or set it with the console). |
| FM | Moves the phase with the signal of the source. |
| AM, RM | Multiplies the level by the signal of the source (AM keeps a part of the wave). |
| Phase dist | The phase distortion of Casio synths: a fast first half and a slow second half. |
| Spectral LP, Spectral HP | Takes away the high (LP) or the low (HP) harmonics. |
| Formant | Moves the formants of the wave up (a sync with a window). |

The source of FM, AM and RM is "Osc 1", "Osc 2", "Osc 3" or "Noise". An
oscillator with level 0 still plays as a source. The Mod kit can move the
depths: drag a chip onto a depth knob.

The warps keep the band limit: the read takes a copy with fewer harmonics
for the fast parts of the wave. Steps and corners of a warp get a correction
(BLEP and BLAMP). Sync, Bend, Asym, FM, AM, RM, the spectral warps and
Formant stay under -90 dB up to 3.4 kHz. PWM, Flip, Mirror, Remap and Phase
dist keep some aliasing on high notes of a bright table (about -40 dB at 2 to
3 kHz, under -65 dB at 60 Hz). For these five warps, set "Warp quality" on
the page "Wave" to "2x" (the parameter "Warp oversample"). The aliasing is then 20 to 35 dB
lower. The pitch, the phase and the level stay the same, and the synth has no
more latency. A warped oscillator needs about twice the processor time. A sound
without these warps needs no more time. A note keeps the setting of its start:
the next note takes a change. The switch is off in a new sound and in older
projects. Quantize makes aliasing on purpose. Many
warped unison copies need much processor time: a warped copy costs about
ten times a saw copy.

Unison has up to 16 copies of each oscillator. "Warp spread" gives each
copy another depth: the outer copies get more or less warp. "Phase random"
starts each copy of a note at a random phase.

The noise oscillator plays white or pink noise, or a loop of noise that the
program makes: brown, crackle, vinyl, digital, wind, metal and breath. Noise
pitch (-48 to 48 semitones) and key track (0: the same speed on all keys,
100 %: one octave for each octave of the key) set the speed of the loop.

Edit the tables with the console (or the MCP `console` tool for agents):

```
wavetable 3                                  (show the tables of track 3)
wavetable 3 1 import "/home/me/tables/glass.wav"   (a table for oscillator 1)
wavetable 3 1 import "/home/me/voice.wav" cut=32   (32 frames cut from a sample)
wavetable 3 2 import "/home/me/odd.wav" frames=600 (frames of 600 samples)
wavetable 3 2 clip c4                        (a table from audio clip 4)
wavetable 3 2 clear                          (remove the table of oscillator 2)
wavetable 3 1 remap 0:0,0.3:0.8,1:1          (the curve of the Remap warp)
wavetable 3 1 factory                        (the list of the factory tables)
wavetable 3 1 factory Vowels AEIOU           (a factory table)
wavetable 3 2 formula "sin(2*pi*x)*(1-y)+(2*x-1)*y" frames=64
wavetable 3 2 formula "x < 0.5 ? 1 : -1" frame=3   (change frame 3 only)
wavetable 3 2 morph spectral keys=1,64 frames=32   (keep two key frames)
wavetable 3 2 normalize                      (a peak of 1 for each frame)
wavetable 3 2 dc                             (remove the DC of each frame)
wavetable 3 2 frame copy 4                   (also: frame add 4, frame remove 4)
wavetable 3 2 stretch 1                      (the harmonic stretch)
param 3 176 2                                (Osc 1 warp 1: Bend +)
```

A formula without `y` makes a table of one frame, a formula with `y` makes
64 frames (without `frames=` or `frame=`).

The project file keeps the tables (format version 18): the samples are
Base64 text in the file. A Synth v2 preset keeps them too (a line `waves 1 …`
after the values). A factory table that you did not edit takes only its name
in the file (format version 19, preset line `waves 2 …`): the load makes it
again. A table of a formula (`formula … frames=N`, the formula button of the
editor on the full table, or the agent tool `wavetable_make`) or of harmonic
levels (`wavetable_make`) takes only its recipe and the recipe version in the
file (format version 23, preset line `waves 3 …`): the load makes the same
samples again. After an edit the file has its samples. A table from an audio
file or a clip always has its samples. An older project or preset opens with
the same sound.

#### The voice route and the insert effects

Each voice of Synth v2 has these blocks (nodes): Osc 1, Osc 2, Osc 3, Sub,
Noise, Ring (oscillator 1 × oscillator 2), Filter 1, Filter 2, the insert
effects FX 1 to FX 4, and Out (the amplifier). The voice route is a list of
links between the nodes. Each link has a level from -2 to 2.

- Without links the voice plays the fixed flow of the older synth: all
  sources into filter 1, then filter 2 in series or in parallel ("Filter
  routing"). Older projects and presets have no links: they keep their sound.
- A node adds the signals of its links. A node can have links to many nodes:
  the signal goes into all of them (parallel).
- A link that closes a loop reads the output of the frame before (one sample
  of delay) through a soft clip: feedback stays in range.
- A link into an oscillator moves its phase (FM) with the signal of the frame
  before.
- When filter 1 and filter 2 both have a link into the same node, the
  balance knob mixes them: filter 1 × (1 − balance), filter 2 × balance.
- A filter with the type "Off" (filter 2) passes its input. An insert with
  the type "Off" passes its input.
- Nodes that reach neither Out nor an oscillator do not run.

The Route page of the window shows the route (see "The Route page" below).
The console and the MCP `console` set the route too:

```
route 3                          (show the links, the order and the feedback links)
route 3 preset serial            (the fixed flow, filter 2 after filter 1)
route 3 preset parallel          (the fixed flow, both filters next to each other)
route 3 preset fx                (sources → filter 1 → filter 2 → FX 1 → FX 2 → out)
route 3 link osc1 filter1        (a link with level 1)
route 3 link filter2 filter1 0.3 (a feedback loop)
route 3 unlink filter2 out
route 3 response 1 0:0.5,0.5:0.9,1:0.2   (the curve of the "Drawn" type of filter 1)
param 3 199 4                    (FX 1 type: Fold)
```

The first `link` or `unlink` on a synth without links starts from the links
of the fixed flow. A route without links plays the fixed flow again.

The insert effects (parameters "FX N type", "amount", "freq", "key track",
"feedback", "mix"; parameter 199 is "FX 1 type", each insert has 6 parameters):

| Type | What it does |
|------|--------------|
| Soft drive, Hard drive, Tube drive | A soft clip, a hard clip, an asymmetric soft clip (even harmonics). Amount: the drive. |
| Fold | A wavefolder: the signal bounces back at the top. Amount: the gain into the folder. |
| Crush | Fewer bits (amount: 16 bits to 1 bit) and a lower sample rate (freq). |
| Comb | A comb filter at freq with feedback (-1 to 1). Amount: the damping of the high harmonics. |
| Shift | A frequency shifter: amount 50 % is no shift, 0 % shifts down by freq, 100 % shifts up by freq. |
| Ring | A ring modulator with a sine at freq. Amount: the depth. |
| Delay | A delay of 1 / freq (50 ms at 20 Hz) with feedback. Amount: the damping. Mix 50 % gives an echo. |
| Formant | A formant filter: amount is the vowel (A to U), feedback the resonance, freq moves the formants (261.6 Hz: no move, without the key tracking). |

"Key track" moves the frequency with the note: 100 % (the default) keeps the
frequency at freq for middle C and one octave higher for each octave of the
key. The Mod kit can move the amount, the freq, the feedback and the mix of
each insert, and the morph of each filter.

The filter types of phase 106:

| Type | What it does |
|------|--------------|
| SVF morph | A 12 dB/octave state variable filter. Morph goes from low pass (0 %) to band pass, high pass and notch (100 %). |
| Diode | A diode ladder low pass (24 dB/octave, four coupled stages in the style of a TB-303 filter). The resonance peak sits at the cutoff, as in the ladder. Without resonance the slope starts about 1.8 octaves below the cutoff (the ladder: 1.2 octaves) and is softer. |
| Sallen-Key | A 12 dB/octave low pass with the saturation in the loop (MS-20 style). It screams at a high resonance. |
| Comb +, Comb - | A comb filter at the cutoff: resonance is the feedback, morph the damping. Comb - has only the odd harmonics. The lowest pitch is 40 Hz. |
| Phaser | Six all-pass stages at the cutoff: notches that move with the cutoff. Resonance is the feedback. |
| Vowel | A formant filter: morph moves the vowel from A to U, the cutoff moves the formants (1 kHz: no move). |
| Drawn | Eight bands one octave apart around the cutoff with the drawn response. The curve goes from 4 octaves below the cutoff to 4 above it, and from -24 dB to +24 dB. Draw it on the Filter page or with `route N response`. |

**The drawn response in the window.** Set a filter to "Drawn". The Filter
page shows the editor of its curve next to the filter plot. The middle line
is the cutoff. Left to right: 4 octaves below the cutoff to 4 octaves above
it. Bottom to top: -24 dB to +24 dB. Drag on an empty place to add a point,
drag a point to move it, right-click a point to remove it. The thin line is
the response that plays (eight bands). "Default" removes the points. Each
drag is one undo step. The filter plot shows the drawn curve.

##### The Route page

The Route page shows the route as a graph. The sources (Osc 1 to 3, Sub,
Noise, Ring) are on the left, then Filter 1 and Filter 2, the inserts FX 1 to
FX 4 and Out.

![The Route page of the synth](images/guide-synth-route.png)
*The Route page with drawn links.*

- **Link.** Drag from the dot on the right edge of a box (its output) to
  another box. The new link has the level 100 %. A link that exists keeps its
  level.
- **Level.** The level is on each link, off the boxes. Where many links
  meet, a dot takes the place of the level: move the mouse onto the dot to
  see the level. Drag the level (or the dot) up or down. A
  double-click sets 100 %. A right-click gives the levels 200 %, 100 %, 50 %,
  25 %, -50 % and -100 %, and "Remove link".
- **Colors.** An orange link reads the frame before (feedback in a loop). A
  violet link goes into an oscillator: it moves the phase (FM).
- **Presets.** "Serial" and "Parallel" remove the links and set "Filter
  routing": the fixed flow plays. "Filter → FX" links the sources, filter 1,
  filter 2, FX 1 and FX 2 (FX 1 gets a soft drive and FX 2 a delay when they
  are off). "Reset" removes the links and keeps "Filter routing".
- **Knobs.** A click on a box selects it. The knobs of the block show next
  to the graph: for example the type, amount, freq, key track, feedback and
  mix of an insert.

Each change is one undo step ("Voice route"). Without links the page shows
the links of the fixed flow, and the first change starts from them.

Example: drag Osc 1 → Filter 1, Filter 1
→ FX 1, FX 1 → Filter 2, Filter 2 → Out, Osc 2 → FX 2 and FX 2 → Out. Remove
the other links with a right-click on their levels. Set FX 1 to "Fold" and FX
2 to "Comb".

##### The effect chain

The FX page shows the effect chain after the voices. The row of chips is
the order: the left chip plays first.

- **On and off.** The box before each chip turns the effect on or off.
- **Order.** Drag a chip onto another chip: the effect moves to that place.
  Or select a chip and click "◀" or "▶".
- **Knobs.** The knobs of each effect that is on show under the chips, in
  the order of the chain. A click on a chip shows the knobs of that effect
  too, also when it is off.

| Effect | What it does |
|--------|--------------|
| Hyper/Dimension (the chip "Hyper") | Detuned copies (the ensemble of Sounder): rate, detune, dimension (the stereo width) and mix. |
| Distortion | The drive of the older synth with modes: soft (the older drive), tube (even harmonics), hard, fold and crush (16 bits to 2 bits). Drive amount and mix. |
| Flanger | A short delay that an LFO moves: rate, depth, feedback, mix. |
| Phaser | All-pass stages that an LFO moves: rate, depth, freq, feedback, mix. |
| Chorus | The chorus of the older synth: rate, depth, mix. |
| Delay | The delay of the older synth: sync, time, feedback, mix. |
| Compressor | Three bands (split at 120 Hz and 2.5 kHz) in the style of OTT: loud bands go down ("Down"), quiet bands go up ("Up", silence stays silent). Depth mixes it with the signal, time sets the attack and the release, gain is the output. |
| Reverb | The reverb of the older synth: size, damping, mix. |
| EQ | A low shelf and a high shelf: freq and gain of each. |
| Filter | Low pass, high pass, band pass or notch: cutoff, resonance, mix. |

The default order is the order of the table. The older synth had drive,
chorus, delay and reverb in this order: older projects and presets sound the
same. The Mod kit can move the main knobs: hyper detune and mix, drive
amount, distortion mix, flanger depth and mix, phaser depth, freq and mix,
chorus mix, delay feedback and mix, compressor depth, EQ gains, filter cutoff
and resonance, and reverb mix. The chain runs once for all voices: the
modulation of the newest voice moves it. The project and the presets keep
the chain (it is in the parameters "FX chain 1" to "FX chain 10" and the
knobs of the effects).

The console shows and sets the chain too:

```
synthfx 3                         (the order, the effects that are on and their parameter numbers)
synthfx 3 order ott dimension     (the compressor first, then hyper/dimension, then the others)
synthfx 3 on compressor           (turn an effect on; also off)
```

**Init, Random and A/B.** In the preset header, "Init" loads the default
sound (the default values, no Mod kit routes, no user tables, no voice route
and the default effect chain). "Random" loads a preset of the category with
all its parts. The A/B compare keeps two full states: the values, the Mod
kit routes and modulators, the user tables, the voice route and the effect
chain. A swap is one undo step.

**A/B compare.** The header of each synth of a track, and of a Sounder Patch in
a rack chain, has "A", "B" and a copy button ("A→B" or "B→A").

- The first click on "B" makes B a copy of A. Then change B and click "A" and
  "B" to compare. A click with two equal sides changes nothing.
- "A→B" copies the side that plays to the other side. It is one undo step.
- Undo and redo also put back the letter and the other side.
- The project keeps the other side and the letter: also an autosave, a version
  and a template. The file grows by one state of the synth. If the two sides
  are equal, the file keeps no other side, and the project opens with "A".
- A copy of a track or an instrument has both sides, and each copy is on its own. A
  move keeps them. Another instrument removes them, and undo gives them back.
- A preset loads into the side that plays. A preset that you save has only this
  side, also a track preset and a rack preset.
- If the plugin of a synth is missing, the project keeps both sides, but
  you cannot swap them.
- If the other side in a file is damaged, the project opens without it, and a
  message names the track. The side that plays does not change.
- The samples of a Sounder Patch are the same for both sides.

A change of the route makes a new graph. A synth that plays takes the new
route: with new links the voices fade out in 5 ms and fade in with the new
route (no click). New levels glide. The project file keeps the route
(format version 20, `route`). A Synth v2 preset keeps it too (a line `route 1
…` after the values).

**Release velocity.** The note end of a MIDI keyboard has a velocity. The
source "Release velocity" gets it: in Synth v2, and through the CLAP note end
in Supernova and Mono (also in a plugin process of its own). A note of a clip
ends with the velocity 64 (the middle).

- The built-in wavetables (Basic, Harmonics, Vocal, Pulse, Organ) are made
  by the program from harmonic spectra. Each table has 16 waves. The table
  step "User" plays the user table of the oscillator (see "Wavetables and
  warps").
- In "Mono" each new key starts the envelopes again. In "Legato" a key that
  you play while another key is down changes only the pitch. A release goes
  back to the newest key that is still down.
- Glide "Legato" glides only between connected notes.
- The synth has 32 voices. A new note in a full synth takes the oldest
  released voice, or the oldest voice, after a 3 ms fade.
- The synth has 84 factory presets in eight categories: bass, lead, pad, keys,
  pluck, arp, FX and drums. Each preset has tags: type a tag (for example
  `bass` or `mpe`) in the search field of the browser or of the synth
  header. 24 presets show the newer parts of the synth: the factory
  wavetables, the warps, the voice route with the insert effects, the effect
  chain and the Mod kit (for example "Choir table pad", "Ladder acid bass",
  "Talk box lead", "Comb pluck").

### Synth (classic)

The classic synth has the same preset header as the synth. Its envelope
shapes have handles too: drag the points to change the times and the
sustain.

![The panel of the classic synth](images/guide-synth-classic.png)
*The panel of the classic synth.*

The classic synth is the synth of Sounder before version 4. Projects that use
it keep it and sound the same. Right-click the instrument box → "Convert to
the new synth" changes it into the synth with the same settings. The
automation, the MIDI learn connections and the key mappings of the classic
parameters go to the new parameters with the same role. The sound is very
close but not bit-exact. Undo goes back to the classic synth. Console:
`convertsynth <TRACK>`.

Classic synth parameters: Wave (saw, square, triangle, sine), Detune and level of the
second oscillator, Cutoff, Resonance, Filter env (in octaves), Filter decay,
Filter sustain, Attack, Decay, Sustain, Release, Volume. The classic synth has 16
voices. A new note in a full synth takes the oldest released voice (or the
oldest voice) after a 3 ms fade.

Sampler parameters: Root, Tune, Attack, Decay, Sustain, Release, Volume. The
sampler has 16 voices. The sample plays one time. A sample longer than the
stream threshold is not accepted.

![The panel of the sampler](images/guide-midi-sampler.png)
*The panel of the sampler with one sample.*

Sampler zones: one sampler can play many samples. Click "Load folder…" in the
sampler box, or drop a folder from the file manager on its sample zone. The file
names give the zones:

- The note of the sample: a note name (`piano_C3.wav`, `bass_F#1.wav`, middle C
  is C3) or a MIDI number (`harp_60.wav`).
- The velocity: `v` and the highest velocity of the sample (`piano_C3_v60.wav`
  plays the velocities 1 to 60, `piano_C3_v127.wav` the rest).
- Files with the same note and velocity take turns (round robin):
  `snare_D1_1.wav`, `snare_D1_2.wav`.

A file without a note is not used. Each note plays the sample of the nearest
root, at the pitch of the note. The zone map shows keys from left to right and
velocities from the bottom to the top: point at a block to see its file. Click
a block to play its root key at its lowest velocity. "One
sample" removes the zones. The Root knob applies only without zones.

Loop follows the tempo: a sampler with a loop can play it at the project tempo.
Turn on "Loop follows the tempo" under the sample zone. Sounder finds the
original tempo of the sample from its file name, its beat or its length (as
"Warp" of a clip), shows it in the BPM field and tells it in a notice. Then the
sample plays a warp render for the project tempo: the loop keeps its pitch and
fits the bars. Each key still changes the pitch of the render, as without warp.

- "÷2" and "×2" halve or double the original tempo, for a loop that Sounder
  counted with half or twice its length.
- The menu next to the BPM field selects the warp mode (Beats, Tones, Texture,
  Re-Pitch, Complex). Re-Pitch changes the pitch with the tempo.
- A spinner shows while the render for a new tempo runs. Until then the
  sampler plays the render of the old tempo: the pitch stays, only the length
  is off for a moment.
- The setting applies to the first sample. Each zone sample can also have it
  through the console and agent tools (see `sampler_warp`).

### Sounder Patch (modular instrument and effect)

Sounder Patch is a modular device. You build an instrument or an effect from
modules and cables, save it, and use it like a built-in device. Add the
instrument with `miditrack patch` (or "Add instrument…"). Add the effect
with `addfx <CHANNEL> patchfx` (or the effect menu). A new instrument plays
the "Init" patch: a saw through a low pass with an envelope. A new effect
lets its input through.

![The graph of a Sounder Patch](images/features-patch.png)
*The modules and the cables of a patch.*

The device panel shows a Sounder Patch with three views. Click the buttons
above the device:

- **Panel**: the face of the device. It shows the knobs, sliders, buttons
  and displays of the patch (see "The panel").
- **Edit panel**: the panel with its grid, to place the controls.
- **Graph**: the modules and the cables (see "The graph editor").

"Open as a tab" shows the patch in its own tab of the view tab bar (see
"View tabs"): the editor gets the room of the window. "Large" shows it in a
large window over the other views. A second click closes the window. "Save patch…" saves
the patch with its knob values as a preset with a name and tags (see
"Patches in the browser"). You can also edit a patch with the console or
the MCP `console` tool (see "Build a patch in the console").

A patch has:

- Modules. Each module has a kind, an ID (1, 2, 3 and so on), parameters,
  inputs and outputs. `patch <TRACK> kinds` shows all kinds with their ports.
- Cables. A cable goes from an output to an input. More cables into one
  input add up.
- Knobs. The device has 16 parameters, "Knob 1" to "Knob 16". A `knob`
  module gives the value of one knob in a range. Automation, MIDI learn and
  the Mod kit move the knobs like any device parameter.
- Voices. An instrument has 1 to 32 voices (8 by default). An effect has
  none.

The module kinds:

| Group | Kinds |
|-------|-------|
| In/out | `voice` (pitch, gate, velocity, trigger of a note), `mpe` (pressure, slide, bend of a note), `midi` (pitch bend, mod wheel, pressure, one CC), `in` (the audio input of an effect), `out` (the audio output), `knob`, `const` |
| Sources | `osc` (saw, square, triangle, sine), `operator` (a sine for FM with a pitch ratio, phase modulation and feedback), `wavetable` (a factory table), `noise` (white, pink and the noise loops of Synth v2), `grain` (grains of a sample or of the input) |
| Filters | `filter` (low pass, band pass, high pass, notch, ladder, diode, Sallen-Key) |
| Envelopes | `adsr`, `decay` (attack and decay for hits) |
| Modulation | `lfo`, `clock` (gates at a rate or on the tempo grid), `seq` (16 steps) |
| Math | `add`, `sub`, `mul`, `scale`, `mix`, `clip`, `curve`, `compare`, `select`, `slew`, `hold` (sample and hold), `tocontrol` |
| Logic | `gate`, `trigger`, `counter`, `divider`, `logic` (AND, OR, XOR, NOT) |
| Delays | `delay` (with feedback and a time input) |
| Spectral | `spectral` (blur, shift, freeze and whisper of the spectrum) |
| Effects | `reverb`, `echo`, `chorus`, `phaser`, `compressor`, `eq`, `saturator`, `redux` (the Sounder effects, in stereo) |
| Sub-patches | `subpatch`, `subin`, `subout` |
| Core | `core` (your own DSP code) |

Pitch signals are in semitones (MIDI note numbers: 60 is middle C). The
cutoff input of a filter adds semitones to the cutoff. Gates and triggers
are on above 0.

Some modules have inputs that add to a parameter once for each block, so a
knob module can move them: the feedback of an `operator`, the spray, size
and density of a `grain`, the blur, shift, whisper and mix of a `spectral`.

- `operator`: the frequency is the pitch times the "Ratio" plus the
  "Detune" in Hz. The "PM" input moves the phase (in radians): put the
  output of another operator into it for FM. "Amp" sets the level (an
  envelope, or the modulation index of a modulator).
- `grain`: "Source" is "Input" or a sample of the instrument (1 to 8). The
  grains of a sample play at the note pitch: the sample sounds at its pitch
  on the "Root" note (60 is C4). An empty sample uses the input: the grains
  then read the last second of the "In" input, so a patch can make a cloud
  of an oscillator or, in an effect, of the audio input. The parameters:
  position in the source, spray (a random offset of the start), size
  (grain length), density (grains per second), pitch spread, width (the
  random pan) and scan (the position moves after each trigger).
- `spectral`: a short-time Fourier transform of 1,024 samples (21 ms at 48
  kHz of latency). "Blur" smears the spectrum in time, "Shift" moves it in
  semitones, "Freeze" (or a high "Freeze" input) holds it, "Whisper" gives
  random phases. "Mix" is the part of the processed signal.

#### Rates and voices

Each signal has a rate:

- Audio: a value for each frame.
- Control: one value for each block of frames (at most 64). A new block
  starts at each note, so a note starts at its exact frame.

An audio input takes both rates. A control input (the rate and reset inputs
of an LFO) takes only control signals. A cable from an audio output into a
control input is an error: put a `tocontrol` module between them. Math and
logic modules have the rate of their inputs.

Each module runs once for each voice or once for all voices:

- `voice` and `mpe` run for each voice. A module that gets a signal from them
  runs for each voice too.
- `midi`, `in`, `out`, `knob` and the effects run once for all voices. The
  signals of all voices into them add up.
- The other modules run once for all voices if no voice signal comes in (a
  vibrato LFO for all notes).
- `patch <OWNER> voicing <MODULE> mono|poly|auto` sets it by hand. For
  example `poly` gives each voice its own free LFO.

A voice stops 50 ms after its note ends and its signal is below -80 dB.

#### Loops and sub-patches

A cable loop (feedback) is correct. The cable that closes the loop reads the
signal of the block before (64 frames or less). For a loop of one sample, use
a Core module with a state cell.

A `subpatch` module has a graph inside. The `subin` and `subout` modules
inside are its ports (the "Port" parameter gives the number, the module name
gives the port name). Add modules into a sub-patch with `in <PATH>`, for
example `patch 3 add osc in 5`. The path of module 2 in sub-patch 5 is `5/2`.

#### Core code

A `core` module runs your own code for each frame. Example, a one-pole low
pass with a knob:

```
in x;
out y;
param amount = 0.1 [0, 1];
state s;
s = s + (x - s) * amount;
y = s;
```

- `in` and `out` give the ports. `param` gives a parameter with a default and
  a range. `state` gives cells that keep their value from frame to frame.
  `delay d[0.5];` gives a delay line of 0.5 seconds: `d.write(x);` and
  `d.read(frames)`.
- Operators: `+ - * / %`, comparisons, `&& || !`, `c ? a : b`. Functions:
  `sin cos tan tanh exp exp2 log log2 sqrt abs floor ceil round fract sign`,
  `min max pow atan2`, `clamp(x, lo, hi)`, `mix(a, b, t)`, `noise()`. Names:
  `pi`, `sr` (the sample rate).
- An error gives its line and column, for example `line 2, column 5: ...`.
- A state cell that gets a value that is not a number keeps 0.

Sounder compiles the code to a bytecode. An interpreter runs each
instruction for a block of frames. The parts with state cells run frame by
frame.

#### The graph editor

The Graph view shows the modules of the patch as boxes. The inputs of a
module are on the left edge of its box, the outputs on the right edge.

- **Cables**: drag from an output to an input. A drag from an input takes
  its last cable off: drop it on another input to move it. Click a cable to
  select it, Delete removes it. Right-click a cable or an input for more.
- **Rates and voices**: the color of a cable is its rate (orange: audio,
  blue: control). A solid line is a signal for each voice, a dashed line one
  signal for all voices. "≡" on a box tells that the module runs for each
  voice. The side panel shows the legend.
- **Errors**: a module or a cable with a compile error is red. Put the
  pointer on it to read the error. The line above the graph tells "✔ Plays"
  or the number of errors.
- **Add modules**: "+ Module" or a right-click on the empty graph gives the
  module menu by group, with a search field (type, then click, or press
  Enter for the first match).
- **Move and select**: drag a box to move it (with the other selected
  boxes). A click with Shift adds a box to the selection. Shift+drag on the
  empty graph selects the boxes in a rectangle. "Arrange" puts the
  modules in columns in the order of the signal.
- **Move the view and zoom**: drag the empty graph or turn the mouse wheel to
  move the view. Ctrl+wheel zooms at the pointer, from 10 % to 300 %. "Fit"
  shows all modules, "100 %" goes back to the normal size. The number next to
  the buttons is the zoom. With the pointer on the graph, the zoom keys of the
  Arrangement view zoom the graph: Ctrl+= and Ctrl+- (larger and smaller),
  Ctrl+0 (all modules) and Ctrl+Shift+0 (the selected modules). In a small
  graph the names of the ports go away, then the titles: put the pointer on a
  box to read its title. The project does not keep the zoom.
- **Keys** (with the pointer on the graph): Delete removes the selection,
  Ctrl+C copies, Ctrl+X cuts, Ctrl+V pastes at the pointer (also into
  another patch), Ctrl+D duplicates, Ctrl+A selects all.
- **Sub-patches**: double-click a sub-patch box (▣) to open it. "↑" and the
  path above the graph go back up.
- **Side panel**: a click on a box shows its name, how it runs for the
  voices ("Auto", "One for all", "Each voice"), its errors and its
  parameters as knobs (a drag is one undo step). A Core module shows its
  code in a text box: the error of the text shows while you type, "Apply
  code" (or Ctrl+Enter) sets it. Without a selection the side panel shows
  the voices of the instrument, all errors and the legend.

Each change is one undo step.

#### The panel

The panel is the face of the device, like the panel of a hardware synth. It
is a grid of 24 × 8 cells. The items:

- **Knob**, **slider** and **button**: one of the 16 device parameters ("Knob
  1" to "Knob 16"). A `knob` module in the graph reads the parameter. MIDI
  learn, automation and presets work as on any knob. A button is 0 or 1.
- **Value**: the value of a module output, as a number.
- **Scope**: the wave of a module output (of the newest voice). The height
  fits the largest value. An audio signal shows 21 ms, a control signal 1.4
  s at 48 kHz.
- **Text**: a label.

A patch without items shows a knob for each `knob` module. In "Edit panel",
the buttons above the grid add items ("+ Knob", "+ Slider", "+ Button": pick
the parameter; "+ Value display", "+ Scope": pick the module output). Drag
an item to move it, drag its corner to size it. Right-click an item to
change its parameter, its source, its text, the name of its knob, or to
remove it. Each change is one undo step. A panel has at most 8 displays.

#### Samples of a patch instrument

A `grain` module with the source "Sample N" plays sample N of the
instrument. The device shows a row for each sample that a grain module
reads: "Load…" (or drop an audio file on the row), "From clip"
(the audio file of an audio clip of the project) and "✕". The project keeps
the samples like the samples of the sampler.

#### Patches in the browser

The browser category "Patches" shows the factory and user patches: the
presets of the Sounder Patch instrument and effect. A group has the kind and
the first tag ("Instruments · Keys", "Effects · Delay"). The search finds a
patch by its name and its tags, and by `instrument`, `effect` or `patch`.
Double-click a patch, or drag it to a track or a device, to load it: on a
Sounder Patch of the same kind it replaces the patch, else it adds a new
Sounder Patch. "Save patch…" (or "Save…" in the title of the device) saves
the patch with a name and tags. The patch keeps the name and the tags.

#### Build a patch in the console

```
miditrack patch                  (a new MIDI track with the "Init" patch, say track 3)
patch 3 clear                    (an empty patch)
patch 3 add voice                (module 1)
patch 3 add osc                  (module 2)
patch 3 add adsr                 (module 3)
patch 3 add mul                  (module 4)
patch 3 add out                  (module 5)
patch 3 connect 1.Pitch 2.Pitch
patch 3 connect 1.Gate 3.Gate
patch 3 connect 2.Out 4.A
patch 3 connect 3.Out 4.B
patch 3 connect 4.Out 5.L
patch 3 connect 4.Out 5.R
patch 3 set 2 Wave square        (a number or the name of a step)
patch 3                          (show the modules, the cables and the errors)
patch 3 save mysynth.sounderpatch
```

Each command is one undo step and changes the sound at once without a
click: the new patch fades in over 10 ms, and held notes play on. A change
of a value only (`set`) keeps the running patch and takes the new value.
After each change the console tells if the patch compiles. A patch that does
not compile is silent, and the console shows the errors (for example a cable
into a control input).

Other commands: `remove`, `disconnect`, `code`, `name`, `voices`, `knob`
(the name of a knob), `load <FILE>` or `load factory:<NAME>`, `arrange`. See
`help`. A file or a factory name can have spaces. Quotes are optional:
`patch d4 load factory:Spectral smear`. The panel and the samples:

```
patch 3 panel                      (show the panel items)
patch 3 panel add knob 1 at 0,0    (a knob of Knob 1 at column 0, row 0)
patch 3 panel add scope 2.1        (a scope of output 1 of module 2)
patch 3 panel add label "Bass"     (a text at the first free place)
patch 3 panel move 2 6,0 6x3       (move item 2 and size it)
patch 3 panel remove 2             (or `panel clear`)
patch 3 sample 1 loop.wav          (or `sample 1 clip 4`, `sample 1 clear`)
```

The `sample` command waits for the import. Then it shows "Sample 1 is
ready". A render after the command plays the sample.

#### Files, presets and factory patches

- A patch file has the extension `.sounderpatch` (RON text with a format
  version). A newer version gives an error. An older version loads. Version
  2 adds the panel.
- The project keeps the patch of each Sounder Patch device (project format
  21). Older projects load as before.
- A preset of a Sounder Patch keeps the knob values and the patch.
- Factory patches (also as factory presets, each with a panel):
  - "Classic subtractive": two detuned saws, a ladder filter with its
    envelope and key tracking, vibrato on the mod wheel. Knobs Cutoff,
    Resonance, Env amount and Level.
  - "FM keys": an FM electric piano of four operators in two stacks (a body
    and a tine of ratio 14). Velocity makes it brighter, a chorus widens it.
    Knobs Brightness, Tine, Feedback and Level.
  - "Granular cloud": grains of sample 1 at the pitch of each note. Without a
    sample, the grains read a slow wavetable at C4: the patch plays a pad as
    it is. A reverb for all voices. Knobs Position, Spray, Size, Density and
    Level. The grains read all the length of the sample: a short word with a
    long silence after it gives silent grains. Sounder warns after
    `patch <T> sample` and in `synth_patch_read` when a sample has sound in
    less than half of its length. Then move the Position knob into the sound,
    or cut the silence from the sample.
  - "Step drums": hold a key and three 16-step patterns play on the 1/16
    grid of the song (a free 8 Hz clock while the transport stops): a sine
    kick with a pitch drop, a snare of noise and a tone, and a hat with
    accents. Knobs Kick tune, Snare tone, Hat tone and Level.
  - "Dub delay" (an effect): two delay lines in ping-pong with a tone filter
    and a soft clip in Core code in the feedback loop. Knobs Time, Feedback,
    Tone and Wet.
  - "Spectral smear" (an effect): each side goes through a `spectral`
    module, then a reverb. Knobs Blur, Shift, Freeze (a button), Whisper and
    Mix.

The device meter of a Sounder Patch instrument (and of a rack or a drum
machine) shows the level of its sound.

A Sounder Patch can also be the instrument of a chain of an instrument rack
(see "Racks"). It has the same views, presets and samples there. In the
console, `rack <TRACK>` shows its device number: `patch d5` shows and changes
the patch.

### External instrument

The external instrument plays a hardware synth like a built-in instrument. The
notes go out through the MIDI output of the track ("Out" in the track routing).
The sound of the synth comes back on the audio input: "Input" is the first
channel (0 is channel 1), "Channels" is Mono or Stereo, "Gain" sets the level.

![The panel of the external instrument](images/guide-midi-external.png)
*The panel of the external instrument.*

"Latency" is the delay of the hardware in milliseconds: Sounder delays the other
tracks by it, so the synth plays in time. To measure it, connect a cable from
the audio output to the input channels of the instrument and click "Measure":
a click goes out and Sounder sets the latency that it measures. Turn the
speakers down first. The value is the delay of the audio path. Add the delay of
the synth itself if its manual gives one.

### MIDI from another track

A MIDI track can play the notes of another MIDI track: select the track in the
MIDI input menu ("In") of the track routing. The track gets the notes after the
MIDI effects of the source track: clips, the keyboard and the arpeggiator of
the source. Two tracks with one input play two instruments from one keyboard
(layers). A route back to the source (a cycle) is refused.

### Drum machine

The drum machine is a built-in instrument with 16 pads. Add it with
"+ Track" → "Add instrument…" → "Drum machine", or replace the instrument of
a MIDI track with it ("Replace…" in the instrument box). The demo project has
a drum machine track ("Drum machine") with clips in the scenes "Groove" and
"Full".

![The drum machine](images/features-drum-machine.png)
*The pads and the pad editor of the drum machine.*

Each pad has a MIDI note. The default notes follow the General MIDI drum map:
pad 1 is C2 (note 36, the kick), pad 16 is D#3 (note 51). A pad plays a
sample or a synthesized voice: Kick, Snare, Clap, Closed hat, Open hat, Tom,
Rim, Cymbal or Noise.

The pad view (device panel of a drum track):

- Click a pad to play it and to select it. The pad plays on each track,
  also on a track that is not armed and while the transport stops. The
  height of the click gives the velocity: the top edge plays 127, the
  bottom edge 1. Shift+click plays 127. The note ends at the release. The
  editor of the selected pad shows on the right.
- A name that is too long for its pad ends with "…". Rest the pointer on the pad for the full name.
- Drop an audio file on a pad to load it as the sample of the pad. A pad
  that gets its first sample plays it to the end (Sustain 100 %).
- Right-click a pad: "Mute", "Solo", "Load sample…", "Clear sample", "Copy pad",
  "Paste pad" (all parameters except the note, and the sample), "Voice" and "Map mute and solo".
- "Load kit…" and "Save kit…" load and save all pads as a kit file
  (`.sounderkit`). The demo folder has a kit of CC0 samples:
  `demo/drums.sounderkit`. These buttons and the MIDI routes are in the title row of the box. In a
  narrow window they have their own row under it.
- A note that no pad plays shows next to "Save kit…" for a short time, for example "E7: no pad".
- The factory presets "Industrial kit", "Hardcore kit", "Electro kit" and
  "Acoustic-ish kit" load the kits in `demo/kits`: the pad values and the
  samples of all pads. The samples load in the background.
- One drum machine plays all MIDI clips of its track, in the Session view and in the
  arrangement. A change of a pad, a mute or a solo acts on all of them, whatever clip is open in the
  editor. Two drum tracks have two drum machines: a mute on one track does not change the other.
- A pad lights in yellow for a short time when it plays: from any clip of the track, from the
  arrangement, the keys, a MIDI device, note repeat or a click. The light shows the real hits, at the
  time when you hear them: a muted pad, a note that the chance drops and a pad without a
  sample do not light. The step view, its row names and the keys of the piano roll have the
  same light. A frozen track plays its audio, so its pads do not light. The mute of the track does
  not change the lights.
- A small mark at the bottom right of a pad tells which clips use it. A dot: the clip that is open
  in the clip editor. A ring: only other clips of the track. No mark: no clip has a note for the pad.
- To play the pads with the computer keyboard, select the drum track and press
  `Z` one time: the `A` key plays C2 (pad 1).

The pad editor shows the sound of the selected pad and its controls:

- The row at the top has "▶" (play the pad), the name, the voice, "M" (mute), "S" (solo) and
  "Load sample…". "⇄" next to the name tries samples of the browser on the pad (see
  "Hot-swap" in the section of the browser). The step view and the device panel have the
  same selected pad.
- The two pictures show one hit of the pad with the velocity 100, from the left to the right. The
  upper picture is the waveform. The lower picture is the spectrogram: low frequencies are at the
  bottom, high frequencies at the top, and a strong color is a loud part. The numbers at the bottom are
  seconds.
- The pictures show what you hear: all pad parameters, the effects of the pad and the volume of the drum
  machine. They follow each change after a moment. A mute, a solo and a send do not change them.
- The numbers at the top right are the length and the peak level. A quiet waveform shows larger: "× 2",
  "× 8" or "× 32" before them tells how much. A picture has at most 8 seconds.
- A line moves over the pictures when the pad plays.
- A plugin in the chain of the pad is not in the pictures. The text "Without …" names it.
- Drop a sample on the pictures to load it. A pad with the voice "Sample" and no sample shows
  "Load sample…" there.
- Drag the handles on the pictures to shape the sound:
  - The strip at the top shows the whole sample. Its two handles are the start and the end of the part that
    plays. The part that does not play is dim: drag the handle back to get it again. With Reverse, the strip
    shows the sample backward, so the start is always at the left. A synthesized voice has no strip.
  - "A" on the waveform is the attack, "D" the decay and "R" the release. The thin line is the level of
    the envelope. Drag a handle past the right edge for a longer time: the picture follows after the release.
  - The line on the spectrogram is the filter cutoff. It shows only while a filter is on.
  - Hold Shift for fine steps. Double-click a handle for the default value. One drag is one undo step.
  - A handle that does nothing now does not show, for example "R" of a one-shot sample.
- The controls are in groups: Level, Sound, Drive, Pitch envelope, Envelope, Filter, Velocity, Kit (the volume of
  all pads), Sample, Shape (the envelope as a picture: drag its points) and Routing.
- A dim control has no effect now, for example Cutoff while the filter is off. Hold the pointer on it to
  read the reason. You can still set it.
- "Effects" below the pictures has "+ Effect" and a button for each effect of the pad. Click the button
  to go to the controls of the effect.
- In a narrow window, the pads are small, and the pictures can be above the controls.

Pad parameters:

| Parameter          | Function                                                     |
|--------------------|--------------------------------------------------------------|
| Note               | The MIDI note that plays the pad.                            |
| Voice              | "Sample" or a synthesized voice.                             |
| Tune               | The pitch in semitones (−24 to +24).                         |
| Start, End         | The part of the sample that plays. With Reverse, they count from the end of the sample. The order does not matter: the pad plays the part between the two. With the same value the pad is silent. A change acts on the next hit. |
| Pitch envelope     | The pitch at the start of a hit in semitones (−48 to +48), added to Tune. More than 0: the pitch falls, less than 0: it rises. 0: no pitch envelope. |
| Pitch envelope time | The time until the pitch is at Tune (5 ms to 2 s).          |
| Attack, Decay, Sustain, Release | The envelope of the level.                      |
| Tone               | The sound of a synthesized voice, for example the click of the kick or the noise of the snare. |
| Filter, Cutoff, Resonance | A low-pass, high-pass or band-pass filter.            |
| Drive              | Saturation before the filter.                                |
| Level, Pan         | The level in dB and the pan of the pad.                      |
| Send, Send to      | A send from the pad to a return track (Return 1 to 8).        |
| Output             | "Main" (the instrument output) or "Pad chain" (the effects of the pad, then the instrument output). |
| Reverse            | Play the sample backward.                                    |
| Velocity to level, Velocity to filter | How much the velocity changes the level and the cutoff. |
| Choke              | A group from 1 to 8. A pad stops the other pads of its group. The default kit has the hats in group 1: a closed hat stops the open hat. |
| Mode               | One-shot (the note end has no effect) or Gate (the note end starts the release). |

Pad chains: each pad can have its own effects. Click "+ Effect" below the
pictures to add one: the Output of the pad changes to "Pad chain". The
controls of the effects are below the pad editor. The pad chain output
goes to the drum track, through its effects, volume and mute. Projects of
earlier versions with a pad output to a return track open with a pad chain
that has a copy of the effects of that return track.

Mute and solo of a pad:

- Right-click a pad → "Mute" stops its notes. "Solo" plays only the pads with a
  solo. More than one pad can have a solo. A pad with a mute and a solo is silent. The same
  entries are in the right-click menu of a row name in the step view.
- A muted pad has an "M", a pad with a solo an "S". All silent pads and rows are
  dim, also the pads that are silent because another pad has a solo.
- "Clear all mutes and solos" in the same menu plays all pads again.
- A hit that sounds fades out in about 5 ms. The effects of a pad chain let
  their echo end. A pad that plays again starts with its next hit. A silent
  pad does not choke other pads.
- A click on a silent pad or on its row name still plays it, so you can test the
  sound. The notes of clips, the keys and MIDI devices follow the mute.
- You can edit the steps of a silent row.
- Each change is one undo step. The project, a track preset and a copied pad keep the mutes. A
  kit and a drum machine preset do not: a new kit starts with all pads on.
- **Exports, freezes and bounces follow the mutes and the solos.** The export window
  and the text after the export name the tracks with muted or soloed pads.
- The mute and the solo of a pad are parameters ("Pad 3 Mute"). "Map mute and solo" in the
  pad menu connects a MIDI controller. An automation lane of the
  parameter shows "On" and "Off". The marks show the state that you set, not the value of
  a lane.

The drum machine has 32 voices for all pads. A new note of a pad stops the
old note of that pad in 3 ms. The Volume parameter is the output level of
the drum machine (default −6 dB).

### Step view

A MIDI clip on a drum track opens in the step view in the "Clip" tab. A
click on "+ 4 bars" in an empty slot of the drum track (or "New clip"
in the slot menu) makes an empty clip with the length of the line and opens it. "Steps" and "Piano
roll" above the editor change the view. Both views edit the same notes.

![The step view of a drum clip](images/features-step-view.png)
*The step view of a drum clip.*

The pads are on the left of the steps (pad 1 at the bottom left). Each pad
shows its number and its name. A name that is too long ends with "…": the hover
text gives the full name. A header row above the steps names the columns: "Row" (the pad names),
"Len" (the length of the row in steps) and the step numbers at each beat.

- Right-click the name of a row for "Mute" and "Solo" of its pad (see "Drum
  machine") and for the row tools.
- Click a pad or the name of a row to play the pad and to select its row.
  The note ends at the release, so note repeat stops too. The selected row
  has a blue name, and the lane under the steps shows it.
- Drop a sample from the browser or the file manager on a pad to load it.
- The row above the steps names the track and its drum machine, for example
  "3 Kit B · Drum machine". The pads belong to this track.
- The pads and the row names light for each clip of the track that plays, and the pads have the
  marks of the clips that use them (see "Drum machine").
- While another clip of the track plays, the same row tells it, for example "Playing: Verse
  beat · scene 2". Click this text to open that clip. The green border of the step that plays shows only for
  the open clip.
- The pad parameters, the kit buttons and the pad chains stay in the
  "Devices" tab.

The steps:

- A clip longer than one bar has pages. "Page" sets the bars of a page: 1, 2 or
  4, or "Auto" (the most bars that fit). The steps are at least 14 points wide.
- The bar buttons show the pages: the bars of the page have a frame, a bar with
  steps has an orange line. Click a bar to show its page.
- With "Follow" on, the page turns with the song. A page that you select stays
  until the song goes to the next page. A page does not turn while you hold a
  mouse button.
- "Used rows" shows only the pads with steps in this clip and the selected pad.
  Click a pad at the left to add its row. A row that you clear stays until you turn
  "Used rows" off and on.
- Each row is a pad (pad 1 at the bottom), each column a step. The view
  starts at the bottom rows. Scroll for the other rows.
- Click a step to set it or to clear it. A new step gets the velocity of the
  "Velocity" field in the toolbar.
- Drag over the steps to set them. A drag that starts on a set step clears steps.
  The drag stays in the row where it starts, so a hand that moves up or down does
  not change another pad. A step that is already set keeps its values. One drag is
  one undo step. Esc cancels it.
- Shift+click a step: accent (velocity 127) on or off. An accent has a white
  border.
- Alt+drag a step up or down: change its velocity. The step shows the value
  while you drag.
- Right-click a step: Velocity, Nudge (a delay of 0 to 45 % of a step),
  Chance (25, 50, 75 or 100 %: the note plays at each pass by chance) and
  Ratchet (1 to 4 notes in the step).
- The lane under the steps shows one value of the selected row as bars. The
  menu at its left selects the value: "Velocity", "Pitch", "Pan" or "Decay".
  Click or drag in the lane to set the value of a step. Drag across more steps to draw
  a line, for example a crescendo. Double-click a step to reset its value (a
  velocity gets the value of the "Velocity" field).
- Pitch, pan and decay change one hit, not the pad. The pitch goes from -24 to
  +24 semitones. The pan goes from 100 left to 100 right and adds to the pan of the pad.
  The decay multiplies the decay of the pad, from × 0.25 to × 4. In the middle of the
  lane the hit has the sound of the pad.
- A step with a change has a small mark at its bottom: left for the pitch,
  middle for the pan, right for the decay. The hover text gives the values.
- A hit takes its values at its start: a later hit does not change a hit
  that still sounds. All notes of a ratchet have the values of the step.
- Only the drum machine uses these values, and only the step view of a drum
  track has the lane. Another instrument ignores them, but the notes keep
  them. An arpeggiator makes new notes without them. A MIDI file has no place for them: an
  export drops them.
- While the clip plays, the column of the step that plays is lighter and has
  a green border.
- A click that sets a step also plays the pad. The setting "Play steps on
  click" turns this off. While the song or a Session clip plays, also during a recording and its
  count-in, the click is silent: the pattern plays the step at its place. A click on a pad or on
  the name of a row plays at all times.

The toolbar and the menus:

- Step: the step length, 1/32 to 1/4. Steps: 16, 32, 48 or 64 steps. A change
  keeps the steps and changes the clip length.
- Drag the handle at the right end of the last page to change the number of
  steps in steps of 4 (4 to 64, a longer clip keeps its length as the limit). The new steps repeat the pattern.
- Swing: the delay of each second step (0 to 50 % of a step).
- "Pattern ⏷": "Copy pattern" and "Paste pattern" (all pads, also into a
  clip of another drum track), "Clear pattern", "Double" (two times the steps,
  the new steps are a copy) and "Halve" (keep the first half).
- Right-click a row name for the row menu: "Copy row", "Paste row", "Clear
  row", "Shift left", "Shift right", "Fill every 2", "Fill every 3", "Fill
  every 4", "Random" (each step with the chance in the field next to it) and
  "Euclid…" (hits spread as evenly as possible, with a rotation). New steps
  get the velocity of the "Velocity" field.
- The number next to a row name is the length of the row. A shorter row
  repeats its first steps (polymeter). The repeats are darker: change them
  in the first steps of the row.

Note repeat: click "Note repeat 1/16" under the pads. Then hold a pad, a key of
the computer keyboard or a key of a MIDI keyboard: the note plays again at
each step. While the transport stops, the repeats start at the press. The
step length of the view sets the rate (for example "Note repeat 1/32" with 1/32
steps). Only one track repeats at a time. The repeat is not part of the
project. A recording keeps the repeats like played notes. A click on a pad
also records when the track records (a slot, the arrangement, the overdub,
"Capture MIDI" or the step input). Console: `noterepeat <TRACK> <GRID|off>`.

In the Session view, a slot with a MIDI clip shows a small picture of its
content at the bottom: the steps of each used pad on a drum track, else the
notes.

"Slice to drum track" (right-click an audio clip in the Arrangement view)
opens the new drum track and its clip in the "Clip" tab.

## 9. Effects and plugins

Each track, each return track and the master track has a device chain. The
signal goes through the devices from left to right, before the channel
(volume, pan, mute, solo). On a MIDI track, the MIDI effects come first,
then the instrument, then the audio effects.

![The device chain of the master](images/guide-effects-chain.png)
*The device chain of the master track.*

MIDI effects ("+ Add effect" → "MIDI effects", only on MIDI tracks):

| Effect      | Function |
|-------------|----------|
| Arpeggiator | Plays the held notes one after the other: style, rate, octaves, gate, swing, retrigger, hold and a pattern of up to 16 steps (see [MIDI effects](#midi-effects)). |
| Chord       | Adds up to five voices at fixed intervals (−24 to +24 semitones), each with its velocity, and a strum. |
| Scale       | Moves each note to a key of a scale from the list or of your own keys, and moves notes along the scale. |
| Note length | Gives each note a fixed length: a note value (1/32 to 1 bar) times the gate (5 to 200 %), or a time (5 ms to 5 s). |
| Velocity    | Changes the velocities with a curve that you draw, a range (low, high) and a random part. |
| Random      | Changes the pitch by chance: chance, range and interval in semitones, direction. "Late" gives each note a small random delay. |

| Device     | Parameters                                                              |
|------------|-------------------------------------------------------------------------|
| EQ         | Up to 8 points on a picture: frequency, gain, Q, type and state of each point, output gain (see [EQ](#eq)). |
| Compressor | Threshold, ratio, attack, release, knee, makeup gain, lookahead, mix, detector (peak or RMS), auto release, side-chain filter. Side-chain (see [Compressor and Glue compressor](#compressor-and-glue-compressor)). |
| Delay      | Sync (off, 1/16 to 1 bar), triplet, free time, right time, feedback, ping-pong, width, low cut and high cut in the feedback, character, drive, modulation, diffusion, reverse, freeze, ducking, mix (see [Delay](#delay)). |
| Reverb     | Type (Classic, Room, Hall, Plate, Ambience), decay time, size, pre-delay, diffusion, modulation, balance of early reflections and tail, damping, low decay, low cut, high cut, ducking, freeze, width, mix (see [Reverb](#reverb)). |
| Filter     | Type (low-pass, high-pass, band-pass, notch, two combs, vowel), slope (12 or 24 dB/octave), cutoff, resonance, drive, mix (see [Filter and Auto filter](#filter-and-auto-filter)). |
| Auto filter | The types, the slope, the cutoff, the resonance and the drive of the Filter. An LFO (amount in octaves, shape, free rate or sync, phase of the right side) and an envelope follower (amount, attack, release) move the cutoff. Mix (see [Filter and Auto filter](#filter-and-auto-filter)). |
| Gate       | Threshold, return, range, attack, hold, release, side-chain filter. Side-chain (see [Gate, Limiter and Clipper](#gate-limiter-and-clipper)). |
| Glue compressor | A bus compressor: threshold, ratio (2:1, 4:1, 10:1), attack (0.01 ms to 30 ms), release (0.1 s to 1.2 s, or Auto), makeup, range, soft clip, mix, knee, detector (peak or RMS), side-chain filter. Side-chain (see [Compressor and Glue compressor](#compressor-and-glue-compressor)). |
| Multiband dynamics | Three bands (low and high split). Each band has a threshold and a ratio down, a threshold and a ratio up, a gain, and its part of the attack and the release. Attack, release, up limit, up floor, amount and output for all bands (see [Multiband dynamics](#multiband-dynamics)). |
| Limiter    | Gain, ceiling, release, lookahead, true peak. No sample goes above the ceiling. The lookahead is the latency of the device. With **True peak** on, the limiter also finds the peaks between the samples (4 times oversampling, as the loudness meter): the true peak stays under the ceiling, and the ceiling shows "dBTP". The mode adds 6 frames of latency. The "Mastering chain" and "Safe master" presets have it on. The panel shows the peaks that are cut and the loudness of the output (see [Gate, Limiter and Clipper](#gate-limiter-and-clipper)). |
| Clipper    | Gain (before the clip), ceiling, knee (0 % is a hard clip, 100 % a soft curve), oversampling (2x or 4x), mix. It cuts the peaks of a kick, a drum bus or a master. The panel shows the curve with handles, the peaks that are cut and a clip meter (see [Gate, Limiter and Clipper](#gate-limiter-and-clipper)). |
| Saturator  | Drive, curve (soft, tape, hard, fold, tube, diode, fuzz or a free one that you draw), tone before and after the curve, DC filter, output, mix (see [Saturator and Redux](#saturator-and-redux)). It runs at twice the sample rate, so it has a latency of 15 frames. Below 100 % mix, the dry part has the same delay as the wet part. |
| Overdrive  | A band before the drive (low, high), drive, tone, output, mix. Latency 15 frames. The dry part has the same delay as the wet part. |
| Distortion | Up to 4 bands on a picture. Each band has a type, drive, shape, bias, filter, gate, dynamics, feedback, width, level, pan and mix. Input, output, mix and oversampling (2x or 4x) for the device. Latency 15 frames (see [Distortion](#distortion)). For one simple drive, use the Overdrive. |
| Redux      | Bits (1 to 16), sample rate (200 Hz to 48 kHz), jitter, high cut before and after the steps, dither, mix (see [Saturator and Redux](#saturator-and-redux)). |
| Chorus-ensemble | Mode (chorus, ensemble, vibrato), voices (Auto or 1 to 8), shape (sine, triangle), rate, amount, spread of the right side, delay, feedback, width, mix (see [Chorus, Phaser and Auto pan](#chorus-phaser-and-auto-pan)). |
| Phaser-flanger | Mode (phaser, flanger), stages (2 to 12), center, feedback, shape of the LFO, rate or sync, amount, spread of the right side, mix (see [Chorus, Phaser and Auto pan](#chorus-phaser-and-auto-pan)). |
| Auto pan   | Amount, shape (seven shapes or one that you draw with up to 16 points), free rate or sync, phase of the right side (180° pans, 0° is a tremolo), offset, soften (see [Chorus, Phaser and Auto pan](#chorus-phaser-and-auto-pan)). |
| Filter delay | Three echoes: line 1 takes the left side, line 2 the mono sum, line 3 the right side. Each line has sync or time, a filter (type, frequency, Q), feedback, pan and volume (the lowest volume turns the line off). Dry level (see [Grain delay and Filter delay](#grain-delay-and-filter-delay)). |
| Grain delay | Sync or time, spray (a random delay), number of grains (2, 4, 8), frequency (grains in each second), pitch (−24 to +24 semitones), random pitch, reverse, spread, feedback, mix (see [Grain delay and Filter delay](#grain-delay-and-filter-delay)). |
| Time shaper | Plays the last one or two bars again with another time: tape stop, brake, half-time, reverse, stutter, scratch or a curve that you draw. A gate and a volume curve that you draw. It follows the song position (see [Beat repeat and Time shaper](#beat-repeat-and-time-shaper)). |
| Beat repeat | Repeats short parts on the tempo grid: interval, offset, grid (also triplets), gate, chance, variation, hold, decay, pitch decay, mode (mix, insert, gate), volume, and a filter for the repeats (see [Beat repeat and Time shaper](#beat-repeat-and-time-shaper)). |
| Vocoder    | The input is the modulator. The carrier is the side-chain, noise, or a saw at the pitch of the input. Bands (8 to 32) with a gain for each one, low and high band, width, formant shift, spread, consonants (noise or voice), gate, freeze, attack, release, gain, mix (see [Vocoder](#vocoder)). |
| Utility    | Gain, pan, stereo width (0 is mono), channels (left, right, swapped, mid, side), polarity of each side, mono bass, DC filter (see [Utility](#utility)). |
| Spectrum   | Shows the spectrum of the signal as curves and as a spectrogram. It does not change the signal (see [Spectrum](#spectrum)). |
| Tuner      | Shows the note, the cents and the frequency of the signal. Reference pitch for A4 (415 to 466 Hz). It can mute the output while you tune (see [Tuner](#tuner)). |
| Loudness meter | Shows the loudness over the time, the range and the true peak. It does not change the signal (see [Loudness meter](#loudness-meter)). |

The device panel at the bottom of the window shows the devices of one
channel as compact boxes, side by side. Each box has a title bar and knobs in
sections. The built-in devices have fixed sections, for example "Band" and
"Output" for the overdrive. A plugin has the sections of its
parameter groups.

| Control            | Function                                                        |
|--------------------|-----------------------------------------------------------------|
| Channel (menu)     | In the title row of the detail area. Select the channel: a track, a return track or the master. At the start, the armed track or the first track. The color bar is the track color. The text after the menu shows the instrument (with its preset) and the number of effects. Each channel keeps its scroll position of the chain. |
| Chain strip        | A chain with two or more devices shows a row of small boxes under the title row: the power state (● on, ○ off), the name and the meter of each device. Click a box to select the device and scroll the chain to it. Drag a box onto another box to move the device there (Ctrl at the drop makes a copy). |
| + Add effect       | Add a device at the end of the chain. The large "+" at the end of the chain does the same. Its menu also has "Paste device" when you copied a device. |
| Search field       | The add menus for effects and instruments start with a search field. Type a part of the name to show only the items that have it. |
| Click on a box     | Select the device. The box gets a frame in the selection color. |
| Right-click on a box | The menu of the instrument or of the effect (see [Right-click menus](#right-click-menus)). |
| ▾ and ▸            | Collapse the box to its title bar and one row of its main knobs (for example the cutoff and the resonance of a filter, the threshold, the ratio and the makeup of a compressor, the first macros of a rack, or the favorites of a plugin), or show all knobs again. A click on the name of an effect does the same. A collapsed chain fits about six devices in a window of 1400 points. The project file keeps this state. |
| Scroll bar         | A chain that is wider than the panel shows a scroll bar at the bottom. Click a box of the chain strip to scroll to its device. |
| ✎ Notes            | In the instrument box: show the notes of a clip of the track in the "Clip" tab. |
| ⏻                  | Turn the device on or off. Off (bypass) lets the signal go around the device. The name of a device that is off is gray. |
| Name               | Drag the name to move the device (see below).                   |
| ✕                  | Remove the device.                                              |
| Knob               | Drag up or down to change a parameter in useful steps. Small ticks on the arc are marks: they hold the value for a short way (see [Steps and marks of the knobs](#steps-and-marks-of-the-knobs)). Shift + drag changes it in fine steps without marks. Ctrl + drag goes only from mark to mark. A double click sets the default value. A single click opens a text field: type the value and push Enter (Esc cancels). The value with its unit is below the knob. |
| Knob or slider, mouse wheel | Put the pointer on the control, wait for a moment (0.4 s), then turn the wheel: 1 % of the range for each step, with Shift 0.1 %. The value moves by at least one of its steps. The wheel on a knob or a slider stops at a mark on its way. A menu of steps moves by one step. One movement of the wheel is one undo step. A panel that scrolls under the pointer changes no value: move the pointer first. Settings → General → "The mouse wheel turns knobs" turns this off. |
| Menu               | Select a step of a stepped parameter.                           |
| Right-click on a knob or a menu | Type a value, set the default value, add the parameter to the favorites or remove it (plugins), MIDI learn, remove the MIDI connection. |
| Favorites          | A row of up to 8 parameters of a plugin above its sections. The project keeps the favorites. |
| Section menu, ◀ ▶  | A plugin with more than 24 parameters shows one section at a time. Select the section with the tabs or, for more than 6 sections, with the menu and the arrows. |

#### Steps and marks of the knobs

A drag and the wheel change a value in steps that you can hear. The text of a
knob has the digits of its step. The rules are the same for the knobs, the
sliders, the faders, the pan and the handles of the graphs.

| Values | Step | With Shift | Strong mark | Weak marks |
|--------|------|------------|-------------|------------|
| Percent | 1 % | 0.1 % | Default | 25, 50 and 75 %. Over 100 %: 50, 100 and 200 % |
| Percent with two directions (pan, amounts) | 1 % | 0.1 % | 0 | -50 and 50 % |
| Volume and gain | 0.5 dB | 0.1 dB | 0 dB | ±6 and ±12 dB |
| Threshold, range | 0.5 dB | 0.1 dB | Default | Each 6 dB |
| Ceiling, loudness target | 0.1 dB | 0.01 dB | Default | 0 and -1 |
| Frequency | 1 Hz, from 1 kHz three digits (1.25 kHz) | 10 times finer | Default | 100, 200 and 500 Hz, 1, 2, 5 and 10 kHz |
| Slow rate (LFO) | 0.01 Hz, from 1 Hz 0.1 Hz, from 10 Hz 1 Hz | 10 times finer | Default | 1 Hz |
| Time | 0.1 ms, from 10 ms 1 ms, from 1 s 0.01 s | 10 times finer | Default | 10 ms, 100 ms and 1 s |
| Semitones | 1 | 1 | 0 | ±12 and ±24 |
| Cents | 1 | 0.1 | 0 | ±50 |
| Octaves | 0.1 | 0.01 | 0 | Whole octaves |
| Ratio | 0.1, from 4 0.5 | 10 times finer | Default | 2, 4 and 8 |
| Q | 0.05 | 0.01 | Default | 0.7, 1 and 2 |
| Factor (stretch) | 0.05 | 0.01 | 1 x | 0.5 x and 2 x |
| Degrees | 1 | 0.1 | 0 or the default | 90, 180 and 270 |

- A mark holds the value for a short way of the pointer. Then the drag goes on
  without a jump. A bright tick shows that the value is on the mark. A small knob
  shows only the strong mark.
- A drag starts at the exact value. From 33.4 % the first step up is 34 %, and the
  first step down is 33 %. A click without a movement changes nothing.
- A typed value stays exact, and a double click sets the exact default value. Files,
  automation, MIDI, the console and agents also give exact values.
- The parameters of a plugin from another maker have no steps, and only the default
  value is a mark. Sounder does not know their units.
- Settings → General → "Marks hold a knob" turns the hold off. The steps stay.

What the boxes show:

| Display            | Function                                                        |
|--------------------|-----------------------------------------------------------------|
| Meter and % in the title bar | The output peak of the device over the last 30 ms, and its CPU load. Hold the pointer on it to see the peak in dB. |
| GR (dynamics)      | The gain reduction of the compressor, the gate, the glue compressor, the multiband dynamics (the band with the most reduction) and the limiter, from 0 to −24 dB. |
| Clip (clipper)     | The part of the peaks that the clip cuts, 0 to -24 dB. The bar falls slowly, so you can read short peaks. |
| Curve (EQ, filter) | The frequency response from 20 Hz to 20 kHz. The EQ curve goes from +18 dB to −18 dB (see [EQ](#eq)), the filter curve from +24 dB to −36 dB (see [Filter and Auto filter](#filter-and-auto-filter)). |
| Spectrum           | One device of the channel shows the spectrum of its output: a visible spectrum analyzer or tuner, else the first EQ, distortion, filter or auto filter that is on. An EQ or a distortion with an open large window comes before the others of its kind. |
| Envelope graph     | A section with attack, decay, sustain and release shows the shape of the envelope. The widths follow the knob positions. Drag the peak for the attack, the corner for the decay and the sustain, the end for the release. If the envelope has a curve parameter, drag up or down inside the shape. |
| Instrument title   | The MIDI activity mark (green when a note starts), the number of voices that play, the output meter and the CPU load. For a plugin, the number is the keys that are down: a plugin does not tell its voices. |

The track headers in the Session view and the Arrangement view, and the
mixer strips of MIDI tracks, also have the MIDI activity mark.

#### EQ

The EQ shows the sound on a picture, with a numbered handle for each point.
It can have 8 points. A new EQ has 5 flat points.

![The EQ](images/features-eq.png)
*The EQ with its points and the spectrum.*

| Action | Result |
|--------|--------|
| Double-click a free place of the picture, or click a "+" in the first row | Add a point. |
| Click a handle or its number in the first row | Select the point. Its controls are below the picture. |
| Drag a handle | Change the frequency and the gain. For a cut or a notch: the frequency and the Q. Shift: fine steps. One drag is one undo step. |
| Turn the wheel on a handle, or Alt + drag up and down | Change the Q (the width). Shift: fine steps. |
| Double-click a handle | Set the gain to 0 dB. For a cut or a notch: the default Q. |
| Right-click a handle | Select the type, turn the point on or off, or remove it. |
| Right-click a free place | Add a point, set 3 or 5 flat points, or select if a new EQ starts with 3 or 5 points. |
| "On" | Turn the point off and on to compare. A point that is off keeps its values. |
| "Listen" | Hold the button to hear only the range of the point. An export never has it. |
| "Remove" | Remove the point. Its automation stays. |
| "Large" | Open the EQ in a large window. The window stays open when you select another track. |

The types are bell, low shelf, high shelf, notch, low cut and high cut. The
cuts have a slope of 12, 24 or 48 dB for each octave.

While the pointer is on the EQ, these keys change the selected point: Left
and Right (a semitone), Up and Down (0.5 dB), Page Up and Page Down (the Q),
Enter (on or off) and Delete (remove). Shift gives fine steps. When the
pointer is not on the EQ, Delete removes the selected device.

The filled area is the spectrum after the EQ. The thin line is the spectrum
before the EQ. The soft area at the curve is the part of the selected point.

Each value is a parameter with the number of its point, for example "Point 3
gain". Automation, MIDI learn, macros and modulators can move all of them. In
an older project the bands Low, Mid 1, Mid 2 and High are the points 1 to 4.
The project has the same sound. If a modulator, a MIDI controller or a
mapped key of an older project moves a frequency, the points 1 to 4 of this EQ keep their old
frequency limits. The hint of the handle gives the limits.

#### Reverb

The Reverb has five types. A new Reverb is a Hall with a decay of 2 s.

![The reverb](images/features-reverb.png)
*The two pictures of the reverb.*

| Type | Sound |
|------|-------|
| Classic | The reverb of older projects. It has only Size, Damping, Width, Pre-delay and Mix. Size sets the decay time |
| Room | A small space with near walls, for drums and dry sounds |
| Hall | A large space with a smooth, long tail |
| Plate | Dense from the first moment, for vocals and snares |
| Ambience | A short space around a dry sound |

A Reverb of an older project is the type Classic and sounds the same. You can
select another type: the values stay, and the tail of the old type ends.

The left picture shows the time after a short click. The lines are the early
reflections (thick: left, thin: right). The area is the tail. At the handle "D"
the tail has lost 60 dB.
The lines "L" and "H" show the tail at 100 Hz and at 8 kHz. The bar at the
left edge is the level of the wet sound now, the bar at the right edge is the
ducking now.

| Action on the left picture | Result |
|--------|--------|
| Drag "D" left and right | Change the decay time (Classic: the size). |
| Drag "P" left and right | Change the pre-delay. |
| Drag "B" up and down | Change the balance: up is more tail, down is more early reflections. |
| Drag "B" left and right, turn the wheel, or Alt + drag the picture | Change the size of the room. |

The right picture shows the decay time over the frequency, as a factor of
Decay. The dotted line is the response of the two cuts, from 0 to -24 dB.

| Action on the right picture | Result |
|--------|--------|
| Drag "L" | Change the frequency and the decay of the low sound (Low freq, Low decay). |
| Drag "H" | Change the frequency and the decay of the high sound (High freq, Damping). |
| Drag "<" or ">" | Change the low cut or the high cut of the wet sound. At the edge the cut is off. |

On both pictures: Shift gives fine steps, a double-click on a handle sets its
default, and a right-click opens a menu with the types, Freeze and the
balance. One drag is one undo step. "Large" opens the Reverb in a large window.

While the pointer is on the Reverb, these keys work: Left and Right (the
decay, one semitone step), Up and Down (the mix, 5 %), Page Up and Page Down
(the pre-delay, 5 ms) and Enter (Freeze). Shift gives fine steps.

| Control | Function |
|---------|----------|
| Decay | The time in which the tail loses 60 dB, 0.1 s to 30 s |
| Size | The size of the room: the distance of the echoes. It does not change the decay time |
| Diffusion | More gives a softer and denser start of the tail |
| Modulation | Moves the tail a little, so it does not ring. It shortens the decay above 8 kHz |
| Balance | -100 % is only the early reflections, 100 % only the tail |
| Low decay, Low freq | The decay time under Low freq, as a factor of Decay |
| Damping, High freq | The high sound above High freq decays faster |
| Low cut, High cut | Filters of the wet sound. 20 Hz and 20 kHz are off |
| Ducking | The wet sound goes down while the input is loud, up to 24 dB |

**Freeze** holds the tail without an end. New sound gives only early
reflections. Play a chord, then click "Freeze". A tank without sound holds
silence: turn Freeze on after the sound starts. An export with Freeze on ends
after its tail time (2 s if you do not change it), and the held sound fades out
at the end of the tail (see [Projects and export](#11-projects-and-export)).

A long decay keeps its track awake until the tail is silent: with a decay of
30 s this takes about 90 s. The track needs the CPU in this time. A Classic
Reverb never sleeps.

#### Delay

The Delay repeats the sound. A new Delay has a time of 1/8 dotted and sounds
as in older versions. The Delays of older projects sound the same, with two
differences: a change of Ping-pong while the sound plays has a fade of 10 ms, so it
has no click. After a stop, and in the tail of an export, a long echo now plays to
its end: older versions cut it in the silence between two repeats.

![The delay](images/features-delay.png)
*The two pictures of the delay.*

The left picture shows the repeats of a short sound. The left side is over the
centre line, the right side is under it. Each repeat is a bar. A long bar is loud
(0 to -60 dB, with the Mix). A weak color is a dull sound. The thin line at the start is
the dry sound. With Sync on, the grid shows note values and bars at the tempo of
the song. With Sync off it shows the time. The bar at the left edge is the level
of the wet sound now, the bar at the right edge is the ducking now. Hold the pointer on a
bar: the hint gives its time, its level, its side and its frequencies.

| Action on the left picture | Result |
|--------|--------|
| Drag "T" left and right | Change the time. With Sync on it stops at the 12 note values. |
| Drag "T" up and down | Change the mix. |
| Drag "R" left and right | Change the time of the right side. It stops at simple ratios (50 % to 200 %). Shift: all values. |
| Drag "F" up and down | Change the feedback: the bar of the second repeat follows. |
| Turn the wheel | Change the feedback, 2 % for each step. |

The right picture shows the filter in the loop: curve "2" is the second
repeat, curve "5" is the fifth repeat. Drag "<" for the low cut and ">" for
the high cut.

On both pictures: Shift gives fine steps, a double-click on a handle sets its
default, and a right-click opens a menu with the note values, the character, the
switches and "Link the right time". One drag is one undo step. "Large" opens the
Delay in a large window.

While the pointer is on the Delay, these keys work: Left and Right (the next note
value, or the free time in semitone steps), Up and Down (the mix, 5 %), Page Up and
Page Down (the feedback, 5 %) and Enter (Freeze). Shift gives fine steps.

| Control | Function |
|---------|----------|
| Note menu, "3" | The note value. "3" makes a triplet of it |
| Tape, Digital | Tape: soft drive, wow and flutter, a time change bends the pitch. Digital: hard drive, an even modulation, a time change has no pitch bend |
| Ping-pong | The repeats go from side to side |
| Reverse | Each part of the sound comes back backwards. Modulation and Diffusion are off |
| Right time | The time of the right side, as a part of the left one. With a note value of 1/8, 150 % gives 1/8 on the left and 1/8 dotted on the right |
| Width | 0 % is a mono echo |
| Drive | Drives the loop. Loud sounds get quieter repeats, so a high feedback does not get louder |
| Modulation, Mod rate | Moves the time a little: the pitch of the repeats moves, up to 30 cents |
| Diffusion | Each repeat gets softer and wider than the one before. The beat stays. It needs a time of 40 ms or more |
| Ducking | The repeats go down while the input is loud, up to 24 dB |

**Freeze** holds the loop with no change. New sound does not go into it. Turn Freeze
on while the repeats sound: an empty loop holds silence. The controls of the loop
wait until Freeze is off. An export with Freeze on ends after its tail time (2 s if
you do not change it), and the repeats fade out at the end of the tail.

The repeats play to their end after you stop the song. A high feedback
keeps its track awake until nobody can hear the repeats (-120 dB): with 95 % and a
time of 50 ms this takes 15 s to 40 s, with a long time some minutes. The track needs the
CPU in this time.

#### Compressor and Glue compressor

The two compressors make the loud parts quieter. They have the same panel.

![The panel of the compressor](images/guide-effects-compressor.png)
*The compressor with the preset "Bass-safe bus" on the master.*

The left picture is the transfer curve: the output level over the input level.
The dashed line is a sound without a change. The light area is the knee. The
dot shows the level that the detector hears now. With Mix below 100 %, a
weak line shows the compressed sound alone.

| Handle | Parameter | Function |
|--------|-----------|----------|
| "T" | Threshold | Sound over this level gets quieter |
| "R" | Ratio | Drag down for more compression. The Glue compressor has the steps 2:1, 4:1 and 10:1 |
| "K" | Knee | The width of the soft start of the compression |

The right picture shows the last 5 seconds. The area is the level that the
detector hears. The line from the top is the gain reduction. The
dashed line is the threshold: its handle "T" changes the threshold too.

Drag a handle to change its value. Shift gives fine steps, and a double-click
sets the default. One drag is one undo step. Right-click a picture for "Reset
curve" and "Side-chain filter off". "Large" opens a large window. While the
pointer is on the panel, Left and Right change Threshold, Up and Down change
Ratio, Page Up and Page Down change Makeup, and Enter turns Listen on or off.

- **Peak** and **RMS**: the detector follows the peaks, or the mean level of
  10 ms. RMS reacts less to short peaks.
- **Auto release** (Compressor): after a short peak the gain comes back with
  Release. After a long loud part it comes back slower: 8 times Release. The Glue
  compressor has an automatic release as the step "Auto" of Release.
- **SC low cut** and **SC high cut**: the side-chain filter. Only the detector
  hears it, the sound itself does not change. With SC low cut at 150 Hz the
  kick and the bass do not make the other sounds go down. The filter also acts on
  the side-chain from another track. At 20 Hz and at 20 kHz the cuts are off.
- **Listen**: you hear what the detector hears, after the side-chain filter. The
  status bar shows "Listen: side-chain of …": a click on this text ends it. It also ends when you
  turn the device off, remove it or open another project. Listen is not a part of
  the project, so an export, a freeze and a preset never have it. A
  recording of the master output (resampling) records what you hear.

The knobs, the detector and the switches take automation, modulators and
MIDI learn. Lookahead is latency, so it takes no automation. In a new device all new functions are off,
and compressors of older projects sound the same.

#### Gate, Limiter and Clipper

These three devices show the last 5 seconds of their levels. Now is at the right
edge. Drag the dashed line at its handle to set the threshold or the ceiling.

Shift gives fine steps, and a double-click on a handle sets the default. One drag
is one undo step. Right-click a picture for "Reset levels". "Large" opens a
large window. While the pointer is on the panel, these keys work (with Shift in
fine steps):

| Keys | Gate | Limiter | Clipper |
|------|------|---------|---------|
| Up, Down | Threshold | Ceiling | Ceiling |
| Left, Right | Return | | Knee |
| Page Up, Page Down | Range | Gain | Gain |
| Enter | Listen on or off | Reset loudness | |

**Gate**

A gate makes the sound quiet while it is under a level.

![The panel of the gate](images/guide-effects-gate.png)
*The gate with the preset "Snare without kick" on a drum group.*

The area is the level that the detector hears. The line from the top is the gain
of the gate. The strip at the bottom shows when the gate is open. It is weak in the hold
time. The lamp at the top left shows the state now: Open, Holds or Closed.

The line over the picture tells what the gate hears in the last 3 seconds, and why it stays closed:

| Line | What to do |
|------|------------|
| "Closed: only -31.2 dB under 200 Hz. The gate opens at -20.0 dB." | The sound that the detector hears is too quiet. Click "Set threshold" |
| "Closed: nothing under 200 Hz in this sound. Move the SC cuts." | The side-chain filter removes the sound. Move SC low cut or SC high cut, or select "Side-chain filter off" in the menu of the picture |
| "Closed: the side-chain 2 Drums is silent." | Play the track of the side-chain |

**Set threshold** puts the threshold 8 dB under the loudest sound that the detector heard in the last
5 seconds. Play the song first.

| Handle | Parameter | Function |
|--------|-----------|----------|
| "T" | Threshold | Louder sound opens the gate |
| "C" | Return | The gate closes under this line. More distance to "T" stops a flutter |
| "R" | Range | The gain of the closed gate. -80 dB is silence, -10 dB makes the pauses only quieter |

- **Attack**: the time in which the gate opens. **Hold**: the time that it stays open
  after the level fell under "C". Each peak over "C" starts this time again. **Release**: the time in which the sound goes down.
- **SC low cut** and **SC high cut**: the side-chain filter. Only the detector hears
  it, the sound itself does not change. With SC low cut at 2 kHz a kick without a loud click
  does not open the gate of a snare. The filter also acts on the side-chain from
  another track. At 20 Hz and at 20 kHz the cuts are off.
- **Listen**: you hear what the detector hears, as in the
  [Compressor](#compressor-and-glue-compressor). Use it to find the cuts.
- The menu of the picture also has "Side-chain filter off".
- A gate of a project of version 0.6.2 or older keeps its old hold time, so the song sounds the same: peaks between
  "C" and "T" do not start the time again. For the new hold time, remove the gate and add a new one.

| Preset | Use |
|--------|-----|
| Tight drums | Drums: the time between the hits gets quieter |
| Side-chain chop | A pad with drums as its side-chain: the pad plays in the rhythm of the hits |
| Kick only | A drum loop: the kick stays. The detector hears only the sound under 200 Hz, so a voice or a lead does not open the gate |
| Snare without kick | A snare with other drums in its sound: a kick without a loud click gets quieter. Hi-hats open the gate too |
| Quiet voice pauses | A voice: the pauses get 14 dB quieter |

The first four presets make the sound 24 dB quieter while the gate is closed. If the sound stays quiet, read the
line over the picture and click "Set threshold".

**Limiter**

![The panel of the limiter](images/guide-effects-limiter.png)
*The limiter with the preset "Loud" on the master.*

The picture shows the level after Gain. The area is the output. The part over it in the
warning color is the sound that is gone. The dashed line with the handle "C" is
the ceiling.

Next to the picture is the loudness of the output of the limiter:

| Value | Meaning |
|-------|---------|
| Momentary | The loudness of the last 400 ms |
| Short-term | The loudness of the last 3 s |
| Integrated | The loudness since you opened the panel or clicked "Reset loudness", with the gates of EBU R 128 |
| Peak | The true peak: the highest peak in this time, also between the samples |

The limiter measures only while its panel is visible. Click "Reset loudness" and play the
part again to measure one part. For a loudness target and the loudness range, use the
Loudness device.

"True peak" and Lookahead change the latency, so they take no automation.

**Clipper**

![The panel of the clipper](images/guide-effects-clipper.png)
*The clipper with the preset "Drum bus" on the master.*

The left picture is the transfer curve: the output level over the input level, from
-48 dB to +12 dB. The weak line is the sound without the clip. In the light area the clip
bends or cuts the sound. The dot is the level of the input now. The right picture
shows the output and the part of the peaks that is gone, as in the limiter.

| Handle | Parameter | Function |
|--------|-----------|----------|
| "G" | Gain | The input level that comes to the ceiling. Drag it to the left for more gain |
| "C" | Ceiling | The highest sample of the output. The right picture has the same handle |
| "K" | Knee | The start of the bend. At the place of "G" the clip is hard |

- "Gain" brings the signal up into the clip. "Ceiling" is the highest sample
  of the output, at each setting of the mix. "Knee" bends the curve before the
  ceiling: 0 % cuts hard, higher values are softer and add less high
  harmonics.
- The ceiling is for the samples. The true peak between the samples can be
  higher: about 0.4 to 0.8 dB for a hard clip of a loud mix. For a master with
  a true peak under -1 dBTP, set the ceiling to -2 dB (the preset "Master"),
  or put a limiter with "True peak" after it.
- "2x" and "4x" set the oversampling. 2x has a latency of 15 frames, 4x has 22 frames and takes
  about two times the CPU. 4x helps with a soft knee. For a hard knee the
  difference is small.
- Presets: Kick, Hardcore kick, Drum bus, Master.

#### Filter and Auto filter

The two devices have the same filter. In the Auto filter, an LFO and the level of the input
move the cutoff.

![The panel of the filter](images/guide-effects-filter.png)
*The filter with the preset "Vowel O" on the drum bus.*

| Type | Sound |
|------|-------|
| Low-pass | It keeps the sound under the cutoff |
| High-pass | It keeps the sound over the cutoff |
| Band-pass | It keeps the sound around the cutoff |
| Notch | It removes the sound at the cutoff |
| Comb + | Peaks at the cutoff and at all its harmonics, as a string. The resonance is the length of the ring |
| Comb - | Peaks at the cutoff and at its odd harmonics: a hollow sound |
| Vowel | The peaks of a voice. The cutoff goes from A (20 Hz) through E, I and O to U (20 kHz) |

- **Slope**: the sound falls by 12 dB or by 24 dB for each octave from the cutoff. The combs
  and the vowel have no slope.
- **Cutoff** of a comb is its pitch. The lowest pitch is 40 Hz.
- **Drive** is a soft clip before the filter, up to 24 dB. The device takes half of the gain back. At 0 dB the
  drive is off and does not change the sound.
- A new type or a new slope fades in 10 ms. The Auto filter changes between its first four types at
  once if the slope is 12 dB and the drive is off, as in older versions.

The picture of the frequencies has the gain of the filter, the letters of the vowels, and
the spectrum of the output. The drive is not in the curve. Drag the handle "F" left and right for the cutoff, up and down
for the resonance. Shift gives fine steps, and a double-click sets the default
values. One drag is one undo step. Thin lines show the filter of now while a modulator, the
automation, the LFO or the envelope moves it. "Large" opens a large window. Right-click a
picture for its menu.

While the pointer is on the panel, these keys work (with Shift in fine steps):

| Keys | Function |
|------|----------|
| Left, Right | Cutoff, one semitone |
| Up, Down | Resonance |
| Page Up, Page Down | Drive |
| Enter | Slope 12 dB or 24 dB |

![The panel of the auto filter](images/guide-effects-autofilter.png)
*The auto filter with the preset "Wobble" on the drum bus.*

The right picture of the Auto filter is the movement of the cutoff in octaves, over one cycle of
the LFO. The strong line is the left side, the weak line the right side. The dots are
the LFO now. The bar at the right edge is the envelope now. For the shapes "S&H" and "Random" the line is
an example, and a horizontal line is the value now. At the bottom of the left picture, one
bar shows the range of the LFO and the bar under it the range of the envelope.

| Handle | Parameter | Function |
|--------|-----------|----------|
| "A" | LFO amount | How far the LFO moves the cutoff up and down |
| "P" | Phase | How far the LFO of the right side runs ahead |
| "E" | Env amount | How far a loud input moves the cutoff. Under 0 it moves the cutoff down |

- The two menus over the picture are the shape of the LFO and Sync. With Sync at "Free", the knob
  Rate sets the speed.
- For a wah, set the LFO amount to 0 and Env amount to a value over 0. With the type
  "Vowel", the device speaks.
- "No movement" in the menu sets both amounts to 0. "Reset movement" and "Reset filter" set the
  default values.
- In a song of an older version in which a modulator, a MIDI controller or a key moves the
  type, the device keeps its four old types. Then the movement stays the same.
- Presets of the Filter: Low-pass dark, High-pass thin, Band-pass radio, Resonant sweep, Steep low-pass,
  Dirty low-pass, Ringing comb, Hollow comb, Vowel O. Presets of the Auto filter: Slow sweep, Wah,
  Gated eighths, Wobble, Talking wah, Wide comb, Random steps.

#### Chorus, Phaser and Auto pan

These three devices have an LFO. Each panel shows one cycle of the LFO from left to right.
The strong line is the left side, the weak line the right side. The dots are the LFO now.

![The panel of the chorus-ensemble](images/guide-effects-chorus.png)
*The chorus-ensemble with the preset "String machine" on the drum bus.*

**Chorus-ensemble.** The left picture shows the voices over the time in milliseconds. The thick
line at the left is the dry sound. Each line with a dot is a voice with its delay now: up for the left side, down for the
right side. The height is the level. The right picture shows how far each delay moves.

- **Voices**: "Auto" has the number of the mode, 2 for the chorus and 3 for the ensemble. The numbers 1 to 8
  set the voices of each side. More voices sound wider and denser. The vibrato has one voice.
- **Shape**: with "Triangle", each voice has a constant detune, first up and then down.
- **Spread**: how far the voices of the right side run ahead. With 0 % both sides have the same voices.

![The panel of the phaser-flanger](images/guide-effects-phaser.png)
*The phaser-flanger with the preset "Slow phase" on the drum bus.*

**Phaser-flanger.** The left picture has the gain with its notches while the LFO is at 0, and thin
lines for the gain of now. The filled area is the spectrum of the output. The bar at the bottom is the
range of the LFO. The right picture shows the movement in octaves.

- **Stages**: each two stages of the phaser make one notch. The flanger is a short delay with many
  notches, so it has no stages.
- The two menus over the right picture are the shape of the LFO and Sync. The edges of the shapes "Saw
  up", "Saw down", "Square" and "S&H" take 3 ms, so they do not click.

![The panel of the auto pan](images/guide-effects-autopan.png)
*The auto pan with the preset "Trance gate" on the drum bus.*

**Auto pan.** The picture shows the level of each side in percent. A Phase of 180° moves the sound
from side to side, 0° is a tremolo. Offset is the place in the shape at which the cycle starts.
**Soften** is the time in which the level goes to a new value: it makes the edges of a gate round.

To draw a shape:

1. Click "Drawn", or right-click the picture and select "Draw this shape". The second way copies the
   present shape.
2. Double-click the picture to add a point. A shape has 1 to 16 points.
3. Drag a point to move it. It goes to the lines of "Grid 16" or "Grid 8". With "Grid free" or
   with Shift it moves without the grid.
4. Select the line between the points: "Corners", "Smooth" or "Steps". Steps make a gate.
5. Double-click a point to remove it, or press Delete while the pointer is on it.

After the last point, the line goes back to the first point. Two points at the same time make a jump.

| Device | Handle | Parameter |
|--------|--------|-----------|
| Chorus-ensemble | "D" | Delay (left and right) and Mix (up and down) |
| Phaser-flanger | "C" | Center (left and right) and Feedback (up and down) |
| All | "A" | Amount |
| Chorus-ensemble, Phaser-flanger | "S" | Spread |
| Auto pan | "P" | Phase |
| Auto pan | "O" | Offset |
| Auto pan | "1" to "16" | The time and the level of a point |

Shift gives fine steps, and a double-click sets the default value. One drag is one undo step.
"Large" opens a large window. Right-click a picture for its menu.

While the pointer is on the panel, these keys work (with Shift in fine steps):

| Keys | Chorus-ensemble | Phaser-flanger | Auto pan |
|------|-----------------|----------------|----------|
| Left, Right | Delay | Center, one semitone | Phase, 5° |
| Up, Down | Amount | Feedback | Amount |
| Page Up, Page Down | Rate | Rate, or the note value in sync | Rate, or the note value in sync |
| Enter | Next mode | Phaser or flanger | Pan or tremolo |
| Delete | | | Remove the point under the pointer |

- A new mode, a new number of voices or stages, and a new shape fade in 10 ms.
- In a song of an older version in which something moves the mode, the stages or the shape (for example an
  automation lane or a modulator), the device changes them at once, as before. Such an auto pan keeps its seven old
  shapes. Use a new device to draw a shape.
- Presets of the Chorus-ensemble: Ensemble, Vibrato, Thick, Eight voices, String machine, Wide triangle. Presets of the
  Phaser-flanger: Flanger, Slow phase, Synced 1 bar, Random notches, Endless rise, Hollow flanger. Presets of the Auto pan:
  Tremolo, Ping eighths, Slow wide, Trance gate, Drawn pump, Round square.

#### Grain delay and Filter delay

The panels of these two delays show the repeats over the time, as the panel of the Delay does. The grid has
seconds, or note values when the time follows the tempo. The menu in the top row sets the note value. "Off" gives the time to the
knob Time.

![The panel of the grain delay](images/guide-effects-graindelay.png)
*The grain delay with the preset "Scattered pitches" on the drum bus.*

**Grain delay.** The device repeats the sound in short grains. In the left picture, time goes from left to right and
pitch from bottom to top. Each field is one repeat: its grains start and end in the field. The
lenses are the grains that play now: up is the left side, down is the right side. The dot in a grain is the
place that it plays. In a reversed grain the dot goes from right to left. The right picture shows the same grains from the left to
the right side, with their level. Each line there is one repeat.

- **Grains**: 2, 4 or 8 grains play at the same time. More grains sound smoother and denser.
- **Frequency** sets the length of the grains too: 20 Hz are grains of 50 ms.
- **Spray**, **Random** (pitch), **Reverse** and **Spread** (pan) are the random parts. Each grain gets its own values.
  The random values are the same in each export.

![The panel of the filter delay](images/guide-effects-filterdelay.png)
*The filter delay with the preset "Dark to bright" on the drum bus.*

**Filter delay.** The buttons "1", "2" and "3" select a line. The knobs, the note value and the filter type belong
to the selected line. The left picture has the repeats of all lines: up is the left side, down is the right side. The
selected line has the strong color. The bars at the left edge are the levels of the lines now. The right picture has the filter of the
selected line for the first repeat, and as a thin line for the fourth repeat. The filled area is the spectrum of the output.

- **Band**, **Low**, **High** and **Notch** are the filter types. The filter is in the feedback, so each repeat gets
  narrower, darker or thinner, or its hole gets wider.
- **Q**: a high value makes a narrow band or notch, and a peak at the edge of a low-pass or high-pass. The feedback
  stays stable with each value.

| Device | Handle | Parameter |
|--------|--------|-----------|
| Grain delay | "T" | Time or note value (left and right) and Pitch (up and down, in semitones) |
| Grain delay | "S" | Spray (left and right) and Random pitch (up and down) |
| Grain delay | "M" | Mix (up and down) and Spread (left and right) |
| Filter delay | "1", "2", "3" | Time or note value (left and right) and Volume (up and down) of a line. The handle selects the line |
| Filter delay | "P" | Pan of the selected line |
| Filter delay | "C" | Frequency (left and right) and Q (up and down) of the selected line |
| Both | "F" | Feedback |

Shift gives fine steps, and a double-click sets the default value. One drag is one undo step. The mouse wheel over
a picture changes the feedback. "Large" opens a large window. Right-click a picture for its menu.

While the pointer is on the panel, these keys work (with Shift in fine steps):

| Keys | Grain delay | Filter delay (selected line) |
|------|-------------|------------------------------|
| Left, Right | Time, or the note value in sync | Time, or the note value in sync |
| Up, Down | Pitch, one semitone | Volume, 1 dB |
| Page Up, Page Down | Feedback | Feedback |
| Enter | Next number of grains | Next line |

- A new time glides in 0.1 s in the filter delay. In the grain delay the next grains take it. A new number of grains starts
  grain by grain, and a new filter type fades in 10 ms.
- Presets of the Grain delay: Octave up, Shimmer, Cloud, Wide cloud, Reverse shimmer, Scattered pitches. Presets of the Filter
  delay: Three echoes, Telephone echo, Dark to bright, Three resonant tones, Hollow repeats.

#### Beat repeat and Time shaper

Both devices follow the song position and work only while the transport plays. An export has the sound of the
playback. Their latency is 0.

**Beat repeat** records a short part of its input and plays it again some times. The chance and the variation use a
fixed row of random numbers.

![The panel of beat repeat](images/guide-effects-beatrepeat.png)
*Beat repeat: the repeats of one interval, their chance and their filter.*

- The picture shows one interval. The upper boxes have the length and the level of each repeat, the first box is the
  part that the device records. The lower steps show the pitch. Weak boxes are the plan, strong boxes are what plays
  now. The vertical line is the place of now.
- The rail on the right side is the chance. The dot is the random number of this interval: under the top of the bar the
  repeats play. If they do not play, the picture shows "No repeats this time".

| Control | Function |
|---------|----------|
| Interval, "O" (Offset) | How often the repeats start, and where in the interval (in 1/16 notes). |
| Grid, "L" | The length of a repeat, 1/32 to 1/2. "Triplet" makes it two thirds as long. |
| "G" (Gate) | The time from the start to the end of the last repeat (in 1/16 notes). |
| "C" (Chance) | How often the repeats play. |
| Variation | How often the repeats have half or double the length of the grid. The picture shows the length of this time. |
| Hold | Repeats from the next line of the grid until you turn it off, without Chance and Gate. The last repeat plays to its end. Map Hold to a pad to play it. |
| "V" (Volume), "D" (Decay) | The level of the repeats, and how much quieter each next one is. |
| "P" (Pitch) | Each repeat plays lower by 0 to 12 semitones than the one before it, like a slower tape. |
| Mix, Insert, Gate | The repeats over the input, the repeats in the place of the input, or only the repeats. |
| Off, Band, Low, High, Notch, "F" | A filter for the repeats, with its frequency and its Q. The input has no filter. |

The wheel on the pictures changes the chance.

**Time shaper** keeps the last one or two bars of its input. The pattern tells how far back in time the output plays
at each place of the bar.

![The panel of the time shaper](images/guide-effects-timeshaper.png)
*Time shaper: the level of the last bar on the left, a drawn time curve and a volume curve.*

| Pattern | Function |
|---------|----------|
| Off | The input. The gate and the volume curve still work. |
| Tape stop, Brake | The tape gets slower until it stops: over the full pattern, or over its last quarter. |
| Half-time | The first half of the pattern plays at half speed, one octave lower. |
| Reverse 1/4, 1/8 | Each part plays the part before it backward. |
| Stutter 1/8, 1/16, 1/32 | Each group of four parts plays its first part four times. |
| Scratch | The tape moves back and forward. |
| Drawn | Your own curve. |

- The picture shows the pattern. The top is the sound now, the bottom is the full length back in time. The dot is the
  place that plays now. The left picture has the level of the input on the same axis: you see which part of the last
  bars the device reads. The filled area is the level of the gate and of the volume curve.
- "Length" is one or two bars. "Change" is the grid for a new pattern or curve: with "1/16", a pattern from a click, an
  automation lane, a clip envelope or a modulator starts on the next 1/16. Draw steps in an automation lane of
  "Pattern" to change patterns in the song.
- The gate menu cuts the sound on a grid from 1/4 to 1/32. "W" (Gate width) is the open part. "Smooth" is the length
  of the fades at the steps (3 ms by default): longer is softer, shorter is harder.

To draw a time curve:

1. Select a pattern that is near to your idea, and click "Draw this". The pattern becomes points.
2. Drag a point to move it. Double-click the picture to add a point (up to 16). Double-click a point, or press Delete on
   it, to remove it.
3. Click a point, and select the line after it: "Corners" (straight), "Smooth line" or "Steps". Without a selected
   point the buttons change all lines.
4. "Grid 1/16", "Grid 1/8" and "Grid free" set the grid. Shift moves a point without the grid.
5. The menu "x1" to "x16" sets how often the curve runs in the pattern. The points are in the first run.

A flat line plays at the normal speed. A line down plays slower, a steep line down plays backward, a line up plays
faster. A step down plays a part again. Two points at the same time make a step.

To draw a volume curve, click "Volume curve" to turn it on and "Volume" to see its points. It works with each pattern,
also with "Off": for a pump in each quarter note, a gate of your own, or repeats that fade. "Time" shows the points of the time curve again.

To keep your curves, save a preset of the device. The points are parameters: they work with undo, copy, A/B, macros and automation.

- The curve reads only the past. After the start of the play, after a jump and after each pass of the loop the device
  has no old audio: where the pattern asks for it, you hear the input. Thus the first quarter note of "Reverse 1/4" is
  the input. Start one bar earlier to hear the full pattern.
- The device works with tempo changes and with each time signature. Bars longer than 24 seconds play the input.
  When the transport stops, the input goes through.

The keys with the pointer on the panel:

| Keys | Beat repeat | Time shaper |
|------|-------------|-------------|
| Left, Right | Grid | Pattern |
| Up, Down | Gate | Mix |
| Page Up, Page Down | Chance | Gate width |
| Enter | Hold on or off | The points of the time or of the volume curve |
| Delete | | Removes the point under the pointer |

- The menu of the pictures (right-click) resets the parts of the device. "Large" opens the panel in a large window.
- Presets of Beat repeat: Stutter sixteenths, Roll 32nds, Random fills, Triplet roll, Dark fall, Changing lengths. Presets
  of the Time shaper: Tape stop, Brake, Half-time, Reverse, Stutter, Stutter gate, Scratch, Trance gate, Break fill, Pump,
  Rewind, Fading stutter.

#### Vocoder

The vocoder has two sounds. The **modulator** is the sound of the track with the device: a voice or drums. The **carrier** is the
sound that you hear, for example a pad. The device splits both into bands. The level of the modulator in each
band opens the same band of the carrier: thus the pad speaks.

![The panel of the vocoder](images/guide-effects-vocoder.png)
*The vocoder: the modulator and the carrier on the left, the bands with their gains on the right.*

To let a synth speak:

1. Put the vocoder on the track with the voice.
2. Click "Choose a track…" in the panel, select the track of the synth, and select "Post FX".
3. Turn on the mute of the synth track. With "Post FX" the vocoder still gets its sound, and you hear only the vocoder.
4. Play the voice and notes on the synth at the same time.

The card on the left has the level of both sounds, and tells in its last lines what is missing:

| Text | What to do |
|------|------------|
| No carrier: you hear nothing. | Select the track of a synth, or click "Noise" or "Pitch". |
| The carrier is silent. | Play notes on the source track, or start its clip. |
| The source is muted. | Its point is "Post mixer", after the mute. Select "Post FX", or turn the mute off. |
| The modulator is silent. | Play a voice or drums on the track of the vocoder. |

"Noise" and "Pitch" need no other track. "Noise" is a whisper. "Pitch" is a saw wave at the pitch of the modulator (60 Hz to 1 kHz), so
a voice keeps its melody.

The picture has the frequency from left to right:

- Filled bars: the level of the modulator in each band. Short lines: the level of the output, at the frequency of the carrier band.
- Strong lines: the gain of each band, from −36 dB (silence) to +12 dB. Drag over the bands to draw all gains in one movement: one
  undo step. Double-click a band to set it to 0 dB. "Bands" sets the number of bands (8, 16, 24, 32). The curve keeps its form.
- "L" and "H" are the lowest and the highest band.
- "F" is the formant shift, from −24 to +24 semitones. Up makes a small voice, down a large one. The notes of the carrier stay.
- "C" sets the consonants: up is louder, left and right is the frequency. A sound with much of its power over this frequency is a
  consonant (s, t, f). The handle gets a frame while the device hears one.
- "G" is the gate: a modulator under this level does not open the bands. Use it against noise and breath between the words. The bar at
  the right edge is the level of the modulator.

Shift makes fine steps, a double-click on a handle sets the default value. The wheel changes the width of the bands.

Consonants have no pitch, and a synth has little sound at high frequencies. Without help the words are hard to
understand. "+Noise" adds noise to the carrier at each consonant, "+Voice" takes the high part of the voice itself.

- "Freeze" holds the bands as they are now: a vowel stays, and you play the carrier through it. If a project starts with Freeze on,
  the device holds the first sound that it hears.
- "Spread" pans each second band to the left and the others to the right.
- "Attack" and "Release" are the times in which a band opens and closes. A long release makes words soft.
- For more of the dry voice, turn "Mix" down.
- The band gains are parameters ("Band gain 1" to "Band gain 32", from "Low" to "High"): they work with undo, copy, A/B, macros and automation.
- A new carrier or a new number of bands comes in a short fade (about 20 ms).

| Keys with the pointer on the panel | Function |
|------|----------|
| Left, Right | Formant shift, 1 semitone (with Shift 0.1) |
| Up, Down | Gain, 1 dB (with Shift 0.1) |
| Page Up, Page Down | Width of the bands |
| Enter | Freeze on or off |

- The menu of the picture (right-click) resets the parts of the device. "Large" opens the panel in a large window.
- Presets: Robot noise, Fine 32, Clear words, Small robot, Wide choir, Bright whisper. They need no other track. For the notes of a synth, click
  "Side-chain" after you load the preset and choose the track. "Init" has the carrier "Side-chain": it is silent until you choose a track.

#### Saturator and Redux

Shift gives fine steps, and a double-click on a handle sets the default. One drag
is one undo step. Right-click a picture for its menu. "Large" opens a
large window. While the pointer is on the panel, these keys work (with Shift in
fine steps):

| Keys | Saturator | Redux |
|------|-----------|-------|
| Up, Down | Output | Bits |
| Left, Right | Curve | Rate |
| Page Up, Page Down | Drive | Dither |
| Enter | DC filter on or off | |

**Saturator**

A saturator bends the sound with one curve. For bands, filters and dynamics, use the
[Distortion](#distortion).

![The panel of the saturator](images/guide-effects-saturator.png)
*The saturator with the preset "Drawn edge" on the drum bus.*

The left picture is the curve after the drive: the input goes from left to right, the
output from bottom to top. The thick part is the level now. The right picture is
the output level over the input level, from -48 dB to +12 dB. The weak line is the sound without
the curve. In the light area the drive brings the sound over 0 dB. The dot is the
level now.

| Handle | Parameter | Function |
|--------|-----------|----------|
| "D" | Drive | The input level that the drive brings to 0 dB. Drag it to the left for more drive |
| "O" | Output | The level of a full sample of the curve |

| Curve | Sound |
|-------|-------|
| Soft | A round clip that starts early |
| Tape | A round clip that keeps quiet sound |
| Hard | A clip with a corner |
| Fold | Loud peaks fold back |
| Tube | The upper half clips earlier: even harmonics, warm |
| Diode | The lower half gets much quieter: strong even harmonics |
| Fuzz | A steep clip with a small gap at quiet sound |
| Free | The curve that you draw |

- **Free curve**: click "Free" and drag the 8 points in the left picture up and down.
  With "Mirror" on, the point on the other side makes the opposite move. Turn it off for an uneven
  curve. "Draw this curve" in the menu sets the points to the present curve, so you can
  start from "Tube". "Reset the free curve" gives a straight line.
- **Tone before** and **Tone after** are tilts around 1 kHz: a value over 0 dB lifts the high
  sound and lowers the low sound by the same value. Tone before selects what the curve bends most. The menu
  item "Tone after takes Tone before back" sets the opposite value, so a quiet
  sound keeps its tone.
- **DC filter**: an uneven curve (Tube, Diode, or a free one) adds an offset to the sound. The
  filter removes it, under 10 Hz.
- In a song of an older version in which a modulator, a MIDI controller or a key moves the
  curve, the device keeps its four old curves. Then the movement stays the same.
- Presets: Warm, Hot, Fold, Tube warmth, Bright tape, Diode bass, Drawn edge.

**Redux**

Redux makes the sound rough: less bits and a lower sample rate.

![The panel of the redux](images/guide-effects-redux.png)
*The redux with the preset "Smooth 8-bit" on the drum bus.*

The left picture is a loud sine of 400 Hz after the device. The weak line is the sine before
it. Bits sets the height of the steps, Rate their length. The right picture is the
spectrum of the output with the gain of the two cuts. In the colored area, over half of
the rate, the sound folds back to lower pitches.

| Handle | Parameter | Function |
|--------|-----------|----------|
| "B" | Bits | Less bits give less and larger steps |
| Line with arrows | Rate | The line is at half of the rate |
| "1" | Cut before | The high cut before the steps: less sound folds back |
| "2" | Cut after | The high cut after the steps: it rounds the edges |

- **Cuts at half** sets both cuts to half of the rate. **Cuts off** sets both to 20 kHz: then
  they are off and do not change the sound.
- **Dither** adds noise before the rounding. Without it, a quiet sound ends in harsh steps
  and then in silence. With it, the sound fades into a soft noise. 100 % is noise of
  one step. Silence stays silence, and two exports have the same samples.
- Presets: 8-bit, Lo-fi, Crushed, Smooth 8-bit, Old sampler, Dark dust.

#### Multiband dynamics

This device divides the sound into three bands and compresses each band
alone. It works in two directions: loud sound gets quieter (compression down), and quiet
sound gets louder (compression up).

![The panel of the multiband dynamics](images/guide-effects-multiband.png)
*The preset "Dense and loud" on the master.*

The left picture shows the bands from 20 Hz to 20 kHz over the spectrum after
the device. The scale of the levels is the same for the spectrum, the
thresholds and the bars.

| On the picture | Parameter | Function |
|----------------|-----------|----------|
| Line between two bands | Low split, High split | Drag it to the left or to the right |
| "T" | Threshold | Sound of the band over this level gets quieter |
| "U" | Up threshold | Sound of the band under this level gets louder. It is weak while Up ratio is 1. It is never over "T" |
| Shaded areas | | Over "T" the band gets quieter. From "U" down to Up floor it gets louder |
| Bars at the right of a band | | The level of the band now, and next to it the way to the level after the gain change |
| Number under a band | | The gain change now in dB |

The right picture shows the last 5 seconds of the selected band. The area is its
level. The line is its gain change: under the middle line the band gets
quieter, over it louder.

Drag a handle to change its value. Shift gives fine steps, and a double-click
sets the default. One drag is one undo step. The wheel on "T" or "U" changes
the ratio, the wheel on a band changes its gain. Click a band, or
**Low**, **Mid** or **High**, to see its knobs. Right-click a band for
"Solo", "Copy this band to all bands" and "Reset band". "Large" opens a large
window. While the pointer is on the panel, Left and Right select a band, Up and
Down change its Threshold, Page Up and Page Down its Gain, and Enter turns its solo on or off.

The first row of knobs is for the selected band:

- **Threshold** and **Ratio**: the compression down. Ratio 1 is off.
- **Up thresh** and **Up ratio**: the compression up. With 4, a sound that is
  4 dB under the up threshold comes to 1 dB under it. Ratio 1 is off.
- **Attack** and **Release**: the times of the band as a part of "Attack all" and
  "Release all". 200 % is two times as long. The hint shows the time.
- **Gain**: the gain of the band after its compression.

The second row is for all bands:

- **Low split** and **High split**: the frequencies between the bands.
- **Attack all** and **Release all**: the time in which the gain goes down, and the
  time in which it comes back.
- **Up limit**: the most gain that quiet sound gets.
- **Up floor**: sound under this level gets no gain. Thus noise and silence stay
  quiet. If you hear noise between the notes, turn it up.
- **Amount**: the part of all gain changes. 0 % leaves only the gains of the
  bands. Use it to make a strong preset softer.
- **Output**: the gain after the bands.

**Solo** lets you hear only the selected band. The status bar shows it: a click on this text
ends it. It also ends when you turn the device off, remove it or open another
project. Only one band in the project can sound alone, also with the bands of a Distortion. The solo is not a part of the project, so an
export, a freeze and a preset never have it.

All knobs take automation, modulators and MIDI learn. In a new device the compression up is
off, and the devices of older projects sound the same.

#### Distortion

The Distortion divides the sound into 1 to 4 bands and gives each band its
own distortion. A new Distortion has 2 bands with a split at 150 Hz: the low
band is clean, the high band has a soft drive.

![The distortion](images/features-distortion.png)
*The bands of the distortion.*

| Action | Result |
|--------|--------|
| Double-click a band, or click "+" in the first row | Split the band into two bands with the same values. |
| Click a band, its handle or its number in the first row | Select the band. Its controls are below the picture. |
| Drag the handle of a band up and down | Change its level. Shift: fine steps. One drag is one undo step. |
| Turn the wheel on a band, or Alt + drag its handle | Change its drive. Shift: fine steps. |
| Double-click a handle | Set the level to 0 dB. |
| Drag a split line | Change the frequency between two bands. Two lines stay 1/3 octave apart. |
| Right-click a band | Select the type, set On, Mute or Solo, split the band here, copy it to all bands, or remove it. |
| Right-click a split line | Remove the line: the band above it joins the band below it. |
| Drag on the transfer curve | Up and down: the drive. Left and right: the bias. |
| Turn the wheel on the transfer curve | Change the shape. |
| Double-click the transfer curve | Set drive, shape and bias to their defaults. |
| "On" | Let the band through without a change (bypass), and turn it on again. |
| "Mute" | Silence the band. |
| "Solo" | Hear only the band. Click again to hear all bands. |
| "Drive", "Dynamics" (first row) | Show the page with the type, the drive and the filter, or the page with the gate, the dynamics, the feedback and the width. A wide large window shows both pages. |
| "Remove" | Remove the band. Its neighbor takes its range. |
| "2x", "4x" (first row) | Set the oversampling of all bands. See below. |
| "Large" | Open the Distortion in a large window. |

While the pointer is on the Distortion, these keys change the selected band:
Left and Right (select a band), Up and Down (the level, 0.5 dB), Page Up and
Page Down (the drive, 1 dB), Enter (On or bypass) and Delete (remove). Shift
gives fine steps.

| Type | Sound | Shape |
|------|-------|-------|
| Clean | No distortion | No effect |
| Soft | Warm and round | The lower half clips earlier |
| Tube | Warm, with even harmonics | The offset of the tube |
| Hard | Hard and bright | The width of the knee: 0 % is a hard clip |
| Fuzz | Dense. The end of a note breaks up | The dead zone around zero |
| Fold | Metallic: loud parts fold back | From a round fold to a sharp fold |
| Rectify | Fuzzy, up to one octave higher | How far the lower half turns up |
| Crush | Digital steps | Fewer steps |
| Cross | Thin and buzzy | The gap around zero |
| Slew | Dull and soft: fast changes become slow | Slower changes |

The bias moves the sound to one side of the curve and adds even harmonics.
The Distortion keeps the level of a band almost the same when you change the
drive. The filter of a band comes after its distortion.

A curve makes harmonics. The ones that are too high for the sample rate come
back as wrong tones (aliasing). The oversampling runs the curves at a higher
rate and removes most of these tones:

- "2x" is the default. It is enough for low sounds and for a low drive.
- "4x" helps with high notes and a lot of drive. For a tone of 8 kHz with a
  drive of 24 dB, the wrong tones are 16 dB to 26 dB lower with most types, and
  6 dB lower with Slew. Low notes with Soft, Tube or Rectify sound the same with 2x and 4x.
- "4x" cannot help when a loud, high tone goes into Fold with a very high
  drive, or when the feedback itself makes new tones.
- "4x" needs about twice the processor time of "2x". A band with the type
  Clean needs no more time.

The latency is the same with both: 15 frames. You can change the oversampling
while the song plays, without a click. Automation and modulators can change it
too. A project of an older version keeps 2x and sounds the same.

While a solo is on, the number of the band, its range on the picture and the
button have the color of a solo, and the status bar shows "Solo: band 2 of
Distortion". Click this text to end the solo from any view. The solo is not a
part of the project, has no undo step, and an export never has it. It ends
when you remove or bypass the Distortion, remove the band or open another
project.

The page "Dynamics":

| Control | Function |
|---------|----------|
| Gate | The band opens when the input of the device is louder than this level. -80 dB is off. |
| Amount | 100 % silences the parts under the threshold. -100 % silences the parts above it. |
| Release | The time in which the gate closes, 5 ms to 2 s. |
| Dynamics | To the left "Thick": quiet parts become louder. To the right "Sharp": attacks become louder and tails become shorter. 0 % is off. |
| Feedback | A part of the output goes back to the input of the band and rings, 0 % to 95 %. The sound ends some seconds after the input stops. |
| Freq | The tone at which the feedback rings, 16 Hz to 1024 Hz. |
| Spread | 0 % is a mono feedback. 100 % keeps left and right apart. -100 % sends each side to the other side. |
| Width | 0 % is mono, 100 % does not change the image, 200 % is wide. |

The gate, the dynamics and the feedback also work with the type "Clean".

On the picture, the area of a band shows its range, its filter and its
level. The bar at its bottom is the drive. The area at the back is the
spectrum after the device. The transfer curve shows the output for each
input level. Its thick part is the level now.

"Mix" is the mix of the band, "Mix all" the mix of the device. The dry sound
has the same delay and the same phase as the bands, so the low end stays full
at each mix. With one clean band and "Mix all" at 100 %, the output is the
input, 15 frames later.

Each value is a parameter with the number of its band, for example "Band 2
drive". A split or a removed band moves the values of the bands above it to
another number. Automation, controllers and modulators stay with the number:
a message tells it.

Each track header shows the instrument of the track:

- Session view: a small line under the track name ("Supernova", "Drum
  machine", "Synth"). An audio track shows "Audio", a group track "Group", a
  MIDI track without an instrument "No instrument".
- Arrangement view: the badge and the instrument after the track name, if
  they fit.
- Mixer: the badge and the instrument in the line under the name. A click on
  them shows the instrument in the device panel.

The badge is a short code in the accent color of the synth. You can read it
also when the name is too long for the header:

| Badge | Instrument |
|-------|------------|
| S2 | Synth (version 2) |
| S1 | Synth (classic) |
| SN | Supernova |
| MO | Mono |
| FM | FM6 |
| WS | Workstation |
| SK | Sketch |
| MD | MDRC |
| PT | Sounder Patch |
| DR | Drum machine |
| SM | Sampler |
| RK | Instrument rack |
| EX | External instrument |
| PL | Another plugin |
| MI | A MIDI track without an instrument |
| AU | An audio track |
| GR | A group track |

In the Session view the track name has the full width of the header. The
line under it has the instrument, the badge, and on a MIDI track the arm
button (●) and the MIDI activity mark.

Point at the instrument (or at the Arrangement header) to see the full
instrument name and the preset.

Keys for the selected device (a click outside the device panel ends the
selection, then the keys go to the views again):

| Keys     | Function                                                          |
|----------|-------------------------------------------------------------------|
| Delete   | Remove the device. For a selected instrument: remove the instrument. |
| Ctrl+D   | Put a copy of the device directly after it.                       |
| Ctrl+C   | Copy the device with its values (and the plugin state).           |
| Ctrl+X   | Cut the device: copy it and remove it.                            |
| Ctrl+V   | Paste the copied device after the selected device. Also in another chain or on another track. |

Move and copy devices with the mouse:

- Drag the name of a device to another box. The line in the box shows the
  new place: before the box (left half) or after it (right half).
- Drop it on the "+" at the end of the chain to move it to the end.
- Drop it on the instrument box to move it to the chain at the drop line, or
  on a drum pad to move it into the chain of the pad.
- Drop it on a track header in the Session view or the Arrangement view, on
  a clip slot of a track, or on a mixer strip (also of a return track or the
  master), to move it to the end of the chain of that channel.
- Hold Ctrl at the drop to make a copy. The device then stays in its place.
- A device that moves to another channel is a new device with the same values
  and plugin state. Its automation lanes and MIDI learn connections are
  removed. A move in the same chain keeps them.
- "Replace" with a device of the same kind (or the same plugin) keeps the
  values. For an instrument of the same kind, nothing changes.
- All these changes are undo steps.

- A value that you type can have a unit: `1.5k` or `1.5 kHz` is 1500 Hz,
  `250 ms` is 0.25 s.
- Amounts show percent, for example a mix of `70 %`. You can type `70 %`, `70` or
  `0.7`. A number up to 1 is a part: `1` is 100 %. For one percent, type `1 %`. For a
  range over 100 %, for example a width up to 200 %, `2` is 200 %.
- A rate under 10 Hz shows decimals, for example `0.30 Hz`.
- A gray parameter has no effect with the current settings. Examples: the
  delay time while "Sync" is not "Off", an LFO rate while the LFO sync is not
  "Free", a unison detune with one unison voice, the arpeggiator parameters
  while "Arp mode" is "Off", "Osc 2" parameters with one oscillator.

- A parameter change moves to the new value in 20 ms, so it has no zipper
  noise. A delay time change glides in 100 ms.
- A bypass change fades in 10 ms. A device that is off continues to process
  its input, so a reverb or delay tail continues when it comes back.
- On a return track, set the mix of a reverb or a delay to 100 % (only the
  effect signal). The dry signal comes from the tracks.
- The compressor lookahead delays the signal. The engine compensates the
  delay on all tracks, return tracks and the master. A change of the
  lookahead makes a new render graph.

### Racks

A rack holds chains in parallel. All chains get the same input, and the
rack adds their outputs. Three kinds:

![A rack with chains](images/features-racks.png)
*A rack with its macros and its chains.*

| Rack               | Where                           | Chains                                    |
|--------------------|---------------------------------|-------------------------------------------|
| Audio effect rack  | Audio effects                   | Audio effects. The Mix knob fades from the input (0 %) to the chains (100 %). A rack without chains lets the input pass. |
| MIDI effect rack   | MIDI effects (MIDI tracks only) | MIDI effects. A rack without chains plays no notes: click "+ Chain" first. |
| Instrument rack    | Instruments                     | An instrument and audio effects. The Mix knob is the output level. |

The instrument of a chain of an instrument rack: open the "Instrument" menu of
the chain. Choose Synth, Sounder Patch, Synth (classic), Sampler, or a CLAP or
VST3 instrument. Or drag an instrument or a preset from the browser onto the
instrument of the chain. A plugin in a chain has "Window" and "Parameters…"
buttons. A chain sampler has "Load sample…". A rack preset does not keep the
samples of the chain samplers and of the patches.

A Sounder Patch in a chain has the presets, the A/B compare, "Mutate", the
samples and the graph of a patch on a track (see "Sounder Patch"). "Open as a
tab" and "Large" give the graph more room. Right-click a knob of the patch to
map it to a macro, to automate it or to learn a MIDI control. Modulators of the
track can move it too.

Make a rack:

- Add "Audio effect rack", "MIDI effect rack" or "Instrument rack" from the
  browser or from the menus.
- Or select a device and press Ctrl+G (or right-click it → "Group into a
  rack"): the device goes into a new rack, in its first chain.

The rack box has the knobs on the left and the chains on the right:

- **Macros**: 8 knobs. To connect a knob in a chain to a macro, right-click
  the knob → "Map to macro" → the macro. One macro can control many
  parameters. "Macro mappings" shows each mapping with its range (the value
  at macro 0 % and at 100 %). Click ✕ to remove a mapping. Macros can be
  automated and learned like other knobs.
- **Chain select**: a value from 0 to 127. A chain plays only while the
  value is in its "Select" zone. Map it to a macro or automate it to change
  sounds.
- **Chain list**: click a chain name to show its devices below the list.
  Right-click the name to rename the chain. M mutes the chain, S solos it
  (then only the soloed chains play). Volume (dB) and Pan change the level and
  the place of the chain.
- **Keys** and **Velocity** (instrument and MIDI racks): a note goes only to
  the chains with the note in their key zone and the velocity in their
  velocity zone. Use two chains with keys C-1 to B3 and C4 to G9 for a split.
- "+ Chain" adds a chain. ✕ removes a chain with its devices.
- Under the list: the devices of the selected chain. In an instrument rack,
  the chain synth is first ("Instrument" changes it), with a row of the eight
  rack macros above its knobs. "+ Effect" adds a device at the end of the
  chain. Right-click a device for "Insert before", "Insert after" and "Remove".
- Drag the name of a device onto a device box of a chain, or onto "+ Effect",
  to move the device into the rack. Drag a device of a chain onto the track
  chain to move it out of the rack. Ctrl at the drop makes a copy.
- "Macro names" (folded under the chain list): type a name for each macro. The
  name shows on the macro knob and in the mappings. An empty field gives the
  name "Macro N" back.

The presets of a rack keep the chains, the devices and the macro mappings.
The factory presets are "Parallel compression", "Wide echoes" (audio),
"Chords on top" (MIDI), "Layered pad" and "Bass and lead split" (instrument).

A gate, a compressor or a vocoder in a rack chain (also in an instrument
rack or a drum pad chain) can have a side-chain input.

Limits: a chain of an instrument rack cannot have a drum machine, an external
instrument or another instrument rack. The meters of the devices in an
instrument rack do not show in the console `cpu` list.

### MIDI effects

A MIDI effect changes the notes before the instrument gets them. Each panel has two pictures. The
left one has the values of the effect with handles. The right one shows the notes of the last 4
seconds: a frame is a note that goes in, a bar is a note that comes out. High notes are at the top and
loud notes are strong. Now is at the right edge. The vertical lines are the beats while the song plays.

Drag a handle to change its value. Shift gives fine steps, and a double-click gives the default value
back. One drag is one undo step. The wheel over the left picture changes one value: its hint names it.
Right-click the picture for the menu. "Large" opens the panel in a large window. The keys work while
the pointer is on the panel (see the list of the keyboard shortcuts in the Help menu).

A note always ends: also if you change a value, turn the effect off, remove it or stop the song while
the note plays.

![The arpeggiator with a pattern](images/guide-midi-arpeggiator.png)
*An arpeggiator with rests, a tie and two jumps of an octave.*

**Arpeggiator.** The held notes play one after the other on the beat grid. "Style" sets the order: up,
down, up and down, random or as played. "Repeat" plays all held notes at each step: a note repeat for drum
pads (presets "Note repeat 16ths" and "Note repeat 32nds"). The top of the picture shows the notes of the steps in their
order. Without held notes it shows the example C E G. The bright column is the step that plays now.

Draw the pattern in the lower part: drag over the steps. The buttons over the picture select the value that
you draw:

- "Velocity": the part of the velocity of the key. A step at the bottom is a rest: it plays nothing, and the
  next step plays the next note of the order.
- "Transpose": the step plays up to 24 semitones higher or lower.
- "Tie": the step holds the note of the step before and plays no new one. The first step of the drag
  tells if the drag makes ties or takes them away.

"L" sets the number of steps (1 to 16) and "G" the gate. The menu moves the pattern by a step, turns it
around, doubles it or gives the steps random velocities. The knobs: "Rate" (1/32 to 1/4, also triplets),
"Octaves" (the order goes on in up to 4 octaves), "Gate" (the part of a step that a note plays), "Swing"
(each second step comes later, 0 to 75 % of a step), "Retrigger" (Off; Note: each new note starts the
order and the pattern again; Beat: they start again at each quarter note) and "Steps". "Hold" plays on after you release
the keys. The next chord takes the place of the last one. A stop of the song or a click on "Hold" ends the notes.

![The chord effect](images/guide-midi-chord.png)
*A minor ninth chord. The higher voices are softer.*

**Chord.** The numbers 1 to 5 are the added voices. The place of a voice over the keyboard is its interval, the
height is its velocity: the line in the middle is the velocity of the played key. A voice at the left
edge ("Off") adds nothing. The button on the left shows the name of the chord: click it to select one of 16
chords. The knobs "Shift" and "Velocity" are for the voice that you select with the buttons 1 to 5.
"Strum" is the time between the starts of two voices (up to 200 ms). "Strum from" starts with the lowest or
with the highest voice. The menu moves the lowest voice up an octave or the highest one down an octave.

![The scale effect](images/guide-midi-scale.png)
*C minor pentatonic. The lines show the key that each key goes to.*

**Scale.** The top row has the keys that you play, the bottom row the keys that sound. A line shows where each key
goes. "Scale" takes one of 13 scales from the list. Click a key of the top row to put it into the scale
or to take it out: the scale becomes your own. "Own" and "Scale" select one of the two. "R" is the root: the other
keys move with it. "Outside" tells what happens to a note that is not in the scale: it goes to the nearest key,
up, down, or it is mute (a cross). "Shift" moves all notes by keys of the scale: 2 gives a third above in the
key.

![The note length](images/guide-midi-length.png)
*A length in note values. The note of the short key is longer than its key.*

**Note length.** The picture shows what comes out for a short key and for a long one. With "Note", the length is a
note value ("Length") times the gate ("G"). It follows the tempo. With "Time", the length is a time ("T") from 5 ms to 5 s. "End with key" ends the
note when the key comes up, if that is before the end of the length.

![The velocity effect with a curve](images/guide-midi-velocity.png)
*A velocity curve. The dots are the last notes.*

**Velocity.** The picture shows the velocity that goes in from left to right and the one that comes out from
bottom to top. Drag over the curve to draw it. The dots are the last notes. "L" and "H" set the velocities for
the bottom and for the top of the curve. "Softer", "Louder" and "Contrast" bend the curve, "Line" gives the straight
line back. "Random" makes each note louder or softer by up to this amount: the band around the curve.

![The random pitch](images/guide-midi-random.png)
*One note of four goes up by a fifth or by a ninth. The last notes are lit.*

**Random.** The bars show the chance of each change in semitones. The bar in the middle is no change.
"C" sets the chance and "R" the largest change. "Interval" is the distance between two possible
changes: 12 gives only octaves, 7 fifths, 1 all semitones. To stay in a key, put a Scale after it. "Late" gives each
note a random delay of up to 100 ms. The length of the note stays the same.

### Modulators

A modulator moves knobs without automation lanes. It sits in the device chain
of a track, a return track or the master, and the audio goes through it with
no change. Four kinds, in the browser under "Audio effects":

| Modulator          | Output                                                        |
|--------------------|---------------------------------------------------------------|
| LFO                | A wave: Shape (seven fixed shapes, or Drawn), Rate (Hz) or Sync (a note value), Phase. "Unipolar" gives 0 to 1 instead of -1 to 1. |
| Envelope follower  | The level of its input, or of its side-chain source, from 0 to 1. Gain, Floor, Attack, Release, Low cut, High cut. |
| Step modulator     | Up to 32 step values from -1 to 1. Sync or Rate gives the step length, Length the number of steps, Glide the slide to the next step, Swing the delay of each second step. |
| Random modulator   | A new random value at each cycle of Rate or Sync, or with each note. "Glide" slides between the values. Low and High set the range. |

A rate with a note value follows the tempo. While the transport plays, the
modulator follows the song position, if the notes do not start it again.

**The pictures.** Each modulator has a picture with handles. Drag a handle to
change its value. Shift gives fine steps, and a double-click gives the
default value back. One drag is one undo step. The wheel over a picture changes
"Soften" (LFO, random), the gain (envelope follower) or the step under the
pointer. Right-click the picture for the menu. "Large" opens the panel in a large window. The large window of the LFO
and of the step modulator also shows the output of the last 5 seconds. The keys work while
the pointer is on the panel (see the list of the keyboard shortcuts in the
Help menu).

![The LFO modulator with a drawn shape](images/guide-modulator-lfo.png)
*An LFO with a drawn shape. The dot is the output of now.*

**LFO.** The picture shows one cycle and a dot at the output of now. "R" sets
the speed: in sync it goes along the note values. "P" sets the place in the shape where the
cycle starts. The shape "Drawn" is your own shape from up to 16 points:

- To start from a fixed shape, right-click the picture → "Draw this shape".
  S&H and Random have no drawing.
- Double-click the picture to add a point. Drag a point to move it.
  Double-click a point to remove it.
- The menu has the line between the points (Corners, Smooth, Steps) and the
  grid. Shift moves a point without the grid. The large window has buttons for them.

"Soften" makes the edges of a shape round.

**Notes start the cycle again.** The LFO and the step modulator have
"Retrigger". Notes: each note of the track starts the cycle again. Once: each
note plays the cycle one time, then the output stays at the end of the cycle. A drawn shape
with Once is an envelope for any knob. After a note, the LFO waits for "Delay" and
comes in over the time "Fade in". Both work only with Retrigger. An audio track, a return track and
the master have no notes: nothing starts their modulators again.

![The envelope follower](images/guide-modulator-follower.png)
*An envelope follower. Left: the attack and the release. Right: the last 5 seconds.*

**Envelope follower.** The left picture shows how the output answers a loud
sound that starts and stops. "A" sets the attack and "R" the release. The right picture shows
the last 5 seconds: the area is the input after the cuts and the gain, the
line is the output. Set "G" (the gain) so that the loud parts come near 1. "F" is the
floor: an input under it counts as silence. "Low cut" and "High cut" change only what the
follower hears. For example, "High cut" 200 Hz follows only the kick of a drum loop.

![The step modulator](images/guide-modulator-steps.png)
*A step modulator with glide. The bright column is the step that plays now.*

**Step modulator.** Drag over the steps to draw their values. One drag can go over
many steps. The values go in steps of 5 %, with Shift in steps of 1 %. A
double-click gives a step its value of the start. The line shows the output
with the glide and the swing, as the targets get it. "L" sets the number of
steps and "R" the speed. The picture has 8, 16 or 32 columns. "Left" and "Right" move the
pattern by a step. "Reverse" and "Random" change the steps that play. The menu has "Double"
(play a copy of the pattern after it), "Invert" and "Set to 0".

![The random modulator](images/guide-modulator-random.png)
*A random modulator with a small range.*

**Random modulator.** The picture shows the output of the last 5 seconds.
"L" and "H" set the range of the values and "R" the speed. "Chance" sets how
often a new value comes: else the last value stays. With "By notes", each note
of the track gives a new value. "Soften" makes the jumps round.

In a song of an older version in which something moves the shape of an LFO or
the length of a step modulator, this device keeps its seven shapes or its 16
steps. Thus the song sounds the same.

Each modulator has a number in its name: "LFO 1", "LFO 2", "Step modulator 1".
The name and the color stay when you move or remove another modulator, and
the project keeps them. A new modulator or a copy gets the lowest free number.
A copy of a track keeps the names. All views, the console and the MCP server
show the same name. Eight modulators of a channel have different colors.

A synth has its own LFOs. On a knob of a synth, the modulation card and the
tooltip show a modulator of the device chain as "LFO 1 (chain)". If two
sources on one knob have the same color, the ring of the second one has gaps.
The small square in its card has a gap too.

Start from the knob:

- Right-click the knob → "New LFO on this knob" (on a list "New LFO on this
  list", on a switch "New LFO on this switch"). Sounder adds an LFO to the
  device chain, connects it to the knob with the depth 50 % and opens the
  modulation card. Drag the knob up or down to set the depth. The LFO and the
  connection are one undo step. "Edit LFO 1" in the card goes to the LFO.
- Or right-click the knob → "Modulate with" → a modulator of the same
  channel. A modulator that moves the knob already has a mark: a click shows
  its depth.

The items are in the menu of the knobs, the lists and the switches of the
devices and of the instrument. The item is disabled where a modulator cannot
move the control, and its hint gives the reason:

- An instrument in a rack chain: map the knob to a macro of the rack, then
  modulate the macro.
- A device in the chain of a drum pad.
- A MIDI effect: it works on the notes before the instrument.
- A control that changes the latency of the device (for example Lookahead and
  True peak), or that makes a new impulse (Convolution).

**Lists and switches.** A modulator moves a list from step to step. All steps
have the same width, and a step changes in the middle between two steps. A
list shows a bar for each modulator below it, with one cell for each step. The
colored cells are the steps that the modulator reaches, and the bright cell
is the step that plays now. Click a bar to open the modulation card. Put the
pointer on the list to read the steps, for example "LFO 1 +25 %: 1/32 to 1/8"
and "Plays now: 1/16". A button of a device panel, and a list in
the top row of a panel, shows a line at its lower edge in place of the bar: right-click it →
"Modulation…" to open the card. A new modulation of a switch has the depth 100 %,
because a smaller depth can be too small to reach the other step. The sources of a synth
(the Mod kit) move only knobs.

![The modulation card of an effect knob](images/guide-effects-modulator.png)
*A new LFO moves the cutoff of a filter. The card sets the depth.*

Start from the modulator:

- Click "Map" in the modulator box. A banner in the title row of the device
  panel shows "Mapping LFO 2: click a knob · Esc stops". The knobs that the
  modulator can move get a halo in its color. Click a knob: it becomes a
  target with the depth 50 %. A list and a switch work too. Then drag the knob up or down to set the depth,
  as for a route of a synth (see "Routes in the window" in "The Mod kit").
  Esc, a click on the banner or a second click on "Map" stops the map mode.
- Or click "+ Target" in the modulator box and select a parameter: the
  volume, the pan, a send, a knob of a device or of the instrument, or a
  rack macro. The list has a group for each device. Type in the search field
  to find a parameter by its device and its name, for example "filt cut".
  Enter adds the first one.

Find the knob of a target:

- Put the pointer on a target in the modulator box: its knob shows a halo.
- Click the name of the target: Sounder goes to the knob. It opens the page
  of the synth, unfolds the device box and scrolls the chain. For the volume,
  the pan and a send it shows the mixer.

Each target has a depth from -100 % to 100 %: the part of the knob range that
the full output moves. A negative depth moves the knob the other way. Click
the "Depth" button of the target, or the ring of the knob, to open the
modulation card with the depth, the range in the units of the knob, the
switches and "Remove". Alt+drag on the knob changes the
depth too. ✕ removes the target. A knob with a target shows a ring in the
color of the modulator (the range) and a dot (the value now). The knob itself keeps
its value: modulation does not change the project, and the unsaved mark does
not come from it. More modulators on one knob add their movements.

The modulation adds to the value of the knob, or to the value of its
automation lane while the lane plays. The volume moves on its dB scale, a
frequency on its log scale. The value stays in the range of the knob.

A side-chain without a compressor: put an envelope follower on the bass
track, set its side-chain (right-click the title → Side-chain) to the drum
track, add the target Volume with a negative amount.

**Directions.** "± Both directions" in the modulation card sets the polarity
of one target. On: the knob moves to both sides of its value. Off: it moves only
to the side of the depth. A new target uses the polarity of its modulator: an
LFO, a step modulator and a random modulator move to both sides, an envelope
follower and an LFO with the Polarity "Unipolar" to one side. The ring shows
the range.

**On and off.** The power button in the title of the modulator turns it off,
and "On" in the modulation card does the same. All its targets go back to their
values in 10 ms, without a click, and keep their depths. The box shows "Off", and
the rings are pale. A modulator that is off uses no CPU time for its movement.

Limits: a modulator moves only parameters of its own channel. A modulator
inside a rack chain does not run: put it in the chain of the track. The mute
and the crossfader cannot be modulated. A target of a removed device shows
"(gone)" and has no effect.

### Utility

The utility changes the level and the stereo picture of a sound. The left picture shows the sound: a
line up is mono, a line to a corner is only one side, a flat line is a sound that cancels in mono. The
bar under it shows the **correlation**: 1 is the same sound on both sides, 0 is nothing in common.
Under 0 the sound gets quiet in mono: the bar has the color of a warning. The right picture shows the
correlation for 8 bands of the frequency.

![The utility with its stereo picture](images/guide-utility.png)
*The utility: the sound of a full song, and the correlation of each band with mono bass.*

| Control      | Function |
|--------------|----------|
| Handle "W"   | The width: 0 % in the middle is mono, 200 % at the right end. |
| Handle "P"   | The pan. |
| Handle "B"   | The frequency of the mono bass (30 to 500 Hz). |
| Channels     | Stereo, Left or Right (one side on both), Swapped, Mid (the sum of the sides), Side (the difference). |
| Inv L, Inv R | Turn the polarity of one side of the input. |
| Bass mono    | The sound under the frequency "B" is the same on both sides. The sound over it keeps its places. |
| DC           | Removes a constant offset of the wave. |

The wheel over a picture changes the gain. Keys with the pointer on the panel: Left and Right for the
pan, Up and Down for the width, Page Up and Page Down for the gain, Enter to hear the sound in mono and
in stereo again. The right-click menu has "Bass mono under 120 Hz" and "Swap sides".

To work on mid and side separately, make an audio effect rack with two chains. Put a utility with the
preset "Mid only" first in one chain and a utility with "Side only" in the other. Both chains together give the
full sound. Then add an EQ or a compressor to one of them.

### Spectrum

The spectrum analyzer shows the level of each frequency. It does not change the sound. The pointer
shows the frequency, its nearest note and the level. "Strongest" tells the same for the loudest frequency.

![The spectrum analyzer in the large view](images/guide-spectrum.png)
*The spectrum analyzer in the large view: the curves of mid and side with hold, and the spectrogram.*

| Control    | Function |
|------------|----------|
| View       | Curve, Spectrogram (the last 8 seconds, now is at the top) or Both. |
| Channels   | Sum (one curve), Left and right, or Mid and side (two curves). |
| Hold       | A line at the highest level of each frequency. "Clear hold" in the right-click menu starts it again. |
| Freeze     | Stops the picture. The sound goes on. The project does not keep it. |
| Average    | Peaks (up at once, down slowly), Fast (0.3 s), Medium (1 s) or Slow (4 s). |
| Resolution | Normal, Fine or Finest. A finer one parts low notes, and follows the time more slowly. |
| Tilt, handle "T" | Makes the high frequencies higher in the picture, 0 to 6 dB for each octave around 1 kHz. A mix often looks flat with 3 to 4.5 dB. |
| Range      | The levels from the top (0 dB) to the bottom: 40 to 120 dB. |

**Compare two sounds**: right-click the picture and select "Keep this curve". The curve stays in the picture
with the name of its track, also in the analyzer of another track, until "Forget the kept curve" or
the end of the program.

Keys with the pointer on the panel: Left and Right for the tilt, Up and Down for the range, Page Up
and Page Down for the average, Enter for Freeze. The wheel changes the range.

One analyzer at a time gets the sound. If two of them are visible, click the picture of the one that
you want. An analyzer that is not visible uses almost no CPU time.

### Tuner

The tuner shows the nearest note in large letters, its error in cents (100 cents are one semitone) and
"too low", "in tune" (less than 5 cents) or "too high". The line shows the error over the last 10
seconds. The tuner finds one note at a time, from about 27 Hz: the lowest string of a bass with
5 strings. After the end of a note, it stays weak on the display for 2 seconds. "Large" makes the
note readable from a distance.

![The tuner](images/guide-tuner.png)
*The tuner with a note that is a little too low.*

- **Mute** (Enter) makes the output of the tuner silent while you tune. The tuner still hears its
  input. The mute ends when the tuner is not visible. The project and an export never have it.
- The buttons 415, 432, 440 and 442 and the knob "Reference" (415 to 466 Hz) set the pitch of A4. The
  wheel and Up and Down change it by small steps.

### Loudness meter

The loudness meter (Audio effects → Loudness meter) measures the signal at its
place in the chain. The audio goes through it with no change. It also measures while
its panel is not visible.

![The loudness meter](images/guide-effects-loudness.png)
*The loudness meter with the preset "Streaming -14".*

| Value          | Meaning |
|----------------|---------|
| Integrated     | The loudness since the reset, with the gates of EBU R 128. |
| To target      | The integrated loudness against the target. It has the color of a warning more than 1 LU over the target. |
| Short-term     | The loudness of the last 3 s. |
| Momentary      | The loudness of the last 400 ms. |
| Max short-term, Max momentary | The highest values since the reset. |
| Range          | The loudness range (LRA) since the reset, in LU. |
| True peak      | The highest peak since the reset, from a 4 times oversampled signal (dBTP). It has the color of a warning over the "Peak limit" (-1 dBTP by default). |
| Time           | The time of the measurement. The silence of a stopped song does not count. |

The picture shows the loudness over the time: the strong line is the short-term loudness, the area the
momentary loudness, the dashed line the target and the dotted line the integrated loudness. The menu
"History" selects 30 s, 2 min, 10 min or the whole measurement. Drag the handle "T" or use the
buttons -14, -16 and -23 for the target.

"Reset" (Enter) starts the measurement again. With "Start with song", each start of the song does
it. Keys with the pointer on the panel: Up and Down for the target, Page Up and Page Down for the peak
limit, Left and Right for the time of the history. The
presets set the target: "Streaming -14", "Broadcast -23", "Loud master -9".

The master strip of the Mixer view shows the integrated loudness and the true
peak of the master output (the rows "LUFS" and "dBTP") while the transport
plays. Each play start begins a new measure, and a click on the values starts it
again. The true peak is orange above -1 dBTP. The
master measure does not hear the metronome and the preview.

The rack preset "Mastering chain" (Audio effect rack) has an EQ, a glue
compressor, a gentle multiband compressor, a limiter with the ceiling -1 dB
and a loudness meter with the target -14 LUFS. Its macros: "Loudness" (the
gain into the limiter), "Glue" (the glue threshold) and "Air" (the high
shelf). Put it on the master, play the loudest part and turn "Loudness" until
the integrated value is near the target. The limiter ceiling is a sample
peak: the true peak can be some tenths of a dB higher.

### Convolution reverb

The convolution reverb plays the signal through an impulse: the sound of a
real room, a plate or a hall. The buttons "Room", "Plate" and "Hall" select a
factory space. To use a file, click "Load impulse…", or drag an audio file from
the browser on this button or on the picture. "Samples → impulses" in the
browser has the factory spaces as files. "✕" removes the file: the factory
space plays again. The impulse can be 10 s long at most.

![The convolution reverb](images/guide-effects-convolution.png)
*The convolution reverb before a reverb on a return track.*

The left picture shows the impulse. The left side goes up from the middle
line, the right side goes down. The strong part sounds, the weak part does not.
The bars at the sides show the wet level and the ducking while the song plays.

| Handle | Parameter | Function |
|--------|-----------|----------|
| "S" | Start | Cuts the first part of the impulse. The end stays |
| "E" | Length | Cuts the end of the impulse |
| "I" | Fade in | The impulse starts soft: the reverb swells up |
| "O" | Fade out | The impulse ends soft |
| "T" | Stretch | 0.5 to 2 times the length. Longer is a larger and darker space, shorter is a smaller and brighter one |

The right picture shows the tone of the wet sound:

| Handle | Parameters | Function |
|--------|------------|----------|
| "L" | Low gain, Low freq | The level under a frequency |
| "H" | High gain, High freq | The level above a frequency |
| "<", ">" | Low cut, High cut | Removes the low and the high sound. At the edge of the picture the cut is off |

Drag a handle to change its values. Shift gives fine steps, and a double-click
sets the default. One drag is one undo step. The mouse wheel on the left
picture changes Stretch. Right-click a picture for "Whole impulse" and "Flat
tone", which set the default values. "Large" opens a large window. While the
pointer is on the panel, Left and Right change Length, Up and Down change Wet,
and Page Up and Page Down change Pre-delay.

The other knobs:

- Pre-delay: 0 to 250 ms before the reverb.
- Dry and Wet: the levels. On a return track set Dry to 0 %.
- Width: 0 % is a mono reverb.
- Ducking: the wet sound goes down while the input is loud.

Space, Start, Length, the fades and Stretch make a new impulse. Sounder makes it
in the background, and the reverb changes to it without a gap: a tail that
sounds goes on. These parameters take no automation and no modulator. You can
map them to a MIDI controller or to a macro. All other parameters take automation and modulators.

The device delays its output by 512 frames, and Sounder compensates it like the
lookahead of a compressor. The project keeps the path of an impulse file. A
collect does not copy it. Reverbs of older projects sound the same.

### Play an instrument

The instrument box of a MIDI track has two rows under its title:

- The arm button (●), the monitor buttons (In, Auto, Off), the MIDI input
  (port and channel) and the MIDI output (port and channel). These are the
  same controls as with "Routing" in the mixer.
- A piano strip of two octaves from the octave of the computer keyboard (`Z`
  and `X` change it). Click a key to play the instrument of this track. The
  keys that play now are colored: the mouse key, and the computer keys while
  they play this track. The drum machine has no piano strip: its pads light.

![The keyboard of an instrument](images/guide-effects-play.png)
*The held notes show on the small keyboard, next to the picture of the sound.*

### Plugin folders

Settings → Plugins has two lists: "VST3 folders" and "CLAP folders".

![The tab Plugins of the settings](images/guide-plugins-folders.png)
*The two lists in Settings → Plugins.*

1. Click "Add folder…" in the list of your plugin type and select the folder.
   You can also type the path (`~` is your home folder) and press Enter.
2. Sounder searches the folder and its sub-folders at once. The top row shows the
   progress. The new plugins are in the browser when the search ends.

- Each line shows the folder and the number of plugins that Sounder uses from it.
- "✕" removes a folder of yours from the list. The files stay on the disk. The
  plugins leave the browser. A plugin of the open project that came from this folder
  stops and shows "missing". The project keeps its state and its values: add the
  folder again, and the plugin plays as before.
- The standard folders have a check box. Turn it off to leave a folder out.

| List | Standard folders |
|------|------------------|
| VST3 | The folders in the variable `VST3_PATH`. Linux: `~/.vst3`, `/usr/lib/vst3`, `/usr/local/lib/vst3`. Windows: `%COMMONPROGRAMFILES%\VST3`, `%LOCALAPPDATA%\Programs\Common\VST3`. |
| CLAP | The folders in the variable `CLAP_PATH`. Linux: `~/.clap`, `/usr/lib/clap`, `/usr/local/lib/clap`. macOS: `~/Library/Audio/Plug-Ins/CLAP`, `/Library/Audio/Plug-Ins/CLAP`. Windows: `%COMMONPROGRAMFILES%\CLAP`, `%LOCALAPPDATA%\Programs\Common\CLAP`. |

A line with "⚠" tells a problem:

| Text | Meaning |
|------|---------|
| The folder does not exist. | The folder was moved or its disk is not there. Correct this, then click "Scan all again". |
| Sounder cannot read the folder | The system does not let you read the folder. The text gives the reason. |
| No VST3 files in this folder. | The folder has no plugin of the type of the list. |
| 3 CLAP files in this folder. | A folder of yours loads only the type of its list. Click "Add to the CLAP folders" to load these files too. A standard folder loads both types. |
| 2 plugins not used | Another file has the same plugin, or the plugin is built into Sounder. |
| 4 .so files (VST2 plugins or libraries) | Sounder loads VST3 and CLAP, not VST2. On Windows, these are `.dll` files. |
| more than 200000 files | The search stopped. Select the folder of the plugins, not a full disk. |

- Sounder does not watch the folders. After you install a plugin in a folder of the
  list, click "Scan all again" or start Sounder again.
- The console command `pluginfolders` shows both lists. `--mcp`, `--console` and
  `--export` use the same folders. An AI agent cannot change them.

### CLAP plugins

Sounder hosts CLAP plugins: effects in a device chain and instruments on
MIDI tracks.

- The synths of Sounder are built in: they need no file. At the start,
  Sounder searches the CLAP folders and their sub-folders for `.clap` files:
  the standard folders and the folders that you add (see
  [Plugin folders](#plugin-folders)).
- Each file loads in a separate process during the search. A plugin that
  crashes or hangs (10 s) at load time does not stop Sounder: the file goes
  into the scan errors.
- The window opens before the search ends. Sounder starts with the plugins
  of the last search and searches the changed files in the background. The
  status bar shows the progress, for example "Plugins: 12 of 50 scanned".
  A plugin of the project that the last search did not find shows "waiting
  for the scan". It loads when the search ends. The result goes to the
  "Messages" window.
- During a scan, the browser shows a line with the progress and the file that
  Sounder reads now, for example "Plugin scan: 34 of 120 · Surge XT.clap".
- Settings → Plugins shows the plugin folders, the number of plugins and the
  list "Plugins that failed" with the reason for each file. "Scan again" reads
  one file again (for example after an update). "Scan all again" reads all
  files again. The console command `plugins` also lists the scan errors.
- The search keeps its results in `clap-scan.ron` in the cache folder. A file
  with the same size and modification time is not loaded again. "Rescan
  plugins" (or `rescan`) reads all files again.

In the window:

| Control                      | Function                                              |
|------------------------------|-------------------------------------------------------|
| + Add effect → Plugins       | Add a plugin effect at the end of the chain.          |
| + Track → Add instrument… → Plugins | Add a MIDI track with a plugin instrument. The keys play the new track. |
| Rescan plugins               | Search the plugin folders again (in both menus).      |
| Open window                  | Open the window of the plugin with its own controls (only for plugins with a window). The button is lit while the window is open. A click then brings the window to the front. See [The window of a plugin](#the-window-of-a-plugin). |
| Presets menu                 | Load a preset. The menu shows the factory presets, then your presets. |
| ◀ and ▶                      | Load the previous or the next preset of the list.     |
| Save…                        | Save the current plugin state as your preset. A preset with the same name is replaced. |
| missing (red)                | The plugin is not installed or did not load. Point to it for the reason. |
| Right-click → Run in own process | Run the plugin in a separate process. A crash or a hang of the plugin then does not stop Sounder. |
| own process · N dropouts     | The plugin runs in its own process. A dropout is a block that came too late. |
| crashed (red) and Restart    | The plugin process stopped. Click "Restart" to start it again with its last state. |
| CLAP or VST3 (gray)          | The format of the plugin, in the title row of the box. |
| ⚠ N (yellow)                 | The plugin process stopped N times since Sounder started. |
| Parameters…                  | Only for plugins with more than 64 parameters: a window with all parameters and a search field. |

- The device panel shows the parameters of a plugin like the parameters of
  a built-in device. Automation and MIDI learn work in the same way.
- The values show the unit of the plugin (for example `Hz`, `ms`, `dB`). A
  parameter whose range has a factor of 100 or more between its lowest and
  highest value (for example a cutoff from 20 Hz to 20 kHz) moves on a log scale.
- A plugin that gives sections (CLAP modules) shows each section with a
  header. Click the header to close or open the section. The Sounder synths
  give sections, for example "Oscillators", "Filter" and "LFO 1".
- A project that an older Sounder saved gets the units and the sections when
  the plugin starts.
- The project file keeps the plugin ID, the parameter list and the plugin
  state (CLAP state extension, as Base64 text). A save, an autosave and an
  export take the current state from the plugin.
- A project with a missing plugin opens. The plugin passes the signal
  through (an effect) or is silent (an instrument). A save keeps its state,
  so nothing is lost when the plugin comes back.
- A plugin adds 64 frames of latency (see "Plugin host"). The engine
  compensates it like the compressor lookahead.

#### The window of a plugin

Many plugins have a panel of their own. Sounder shows it in a separate window
over the main window. The title names the track and the plugin, for example
"Drums · Parrot".

![Sounder and the window of a plugin](images/readme-plugin-window.png)
*The window of a VST3 plugin (here Glitch2, not part of Sounder) over the Sounder window.*

- When you add a plugin, its window opens at once. To turn this off, clear
  "Open the window of a new plugin" in Settings → Plugins. A project that
  opens, an agent and the console open no window by themselves.
- To open the window later, click "Open window" in the box of the plugin, or
  the window icon at the right of the effect in a mixer strip. The right-click menu of
  the plugin has "Open plugin window" and "Close plugin window".
- CLAP and VST3 plugins show their windows in the same way. A plugin without a
  window has no button.
- A control in the window and the knob in Sounder have the same value. One
  drag in the window is one undo step. With "Automation" on, a drag also writes
  automation. A preset that you select in the window is one undo step in most
  plugins. The undo sets the parameters back. Data of the plugin that is not a
  parameter, for example the pattern of a sequencer, can stay.
- Drag a corner of the window to change its size, if the plugin permits it.
- The window closes with the plugin, with the project and with an undo of the
  insert. The plugin plays on when you close only the window. The window opens
  again at the same place until you close Sounder.
- A plugin in its own process shows its window too. If this plugin hangs or
  crashes, only its window closes. A plugin in the Sounder process that hangs
  stops the window of Sounder: use "Run in own process" for such a plugin.
- Space starts and stops the transport if the plugin does not take the key. Many
  plugins take all keys: click the main window first.
- Plugin windows work on Linux with X11, on Windows and on macOS. In a Wayland session they
  use XWayland.
- The plugin windows on macOS are new. Version 0.6.0 does not have them. One person tested them
  with real plugins on Apple silicon. If a window does not open, use the knobs and the presets, and send us a log (see [Logs](#logs)).
- On Windows, the window of a plugin in its own process does not stay over the main window:
  a click on the main window can cover it. It has its own button in the task bar.
- On macOS, the window of a plugin moves with the main window. The window of a plugin in its
  own process does not, and a click on the main window can cover it. It has no icon in the
  Dock: click "Open window" again to bring it to the front.

### VST3 plugins

Sounder also hosts VST3 plugins. They work like CLAP
plugins: the same menus, device panel, automation, presets and "Run in own
process".

- Sounder searches the VST3 folders and their sub-folders for `.vst3` bundles
  and files (see [Plugin folders](#plugin-folders)).
- VST3 on macOS is new. It does not work in version 0.6.0. One person tested it with real plugins on
  Apple silicon.
- On a Mac with Apple silicon, a plugin must have code for Apple silicon. A CLAP or VST3
  plugin that has only Intel code does not load, and the scan tells it. Install a universal
  version or a version for Apple silicon.
- The browser shows `[VST3]` after the name. Type `vst3` in the search field
  to see only the VST3 plugins. If a plugin is installed as CLAP and as VST3,
  the CLAP version comes first.
- The console command `plugins` shows the format of each plugin. The plugin ID
  of a VST3 plugin is its class ID (32 hexadecimal digits).
- `.vstpreset` files: click "Load .vstpreset…" or "Save .vstpreset…" in the
  box of the plugin, or type `vstpreset <DEVICE>|<TRACK> save <FILE>` or
  `vstpreset <DEVICE>|<TRACK> load <FILE>` in the console. A load is one undo
  step. This also works for a plugin in its own process.
- When you change a parameter in Sounder, the plugin controller also gets the
  value. The arrangement automation of the track, the return tracks and the
  master also goes to the controller while the transport plays. The clip
  envelopes of session clips go only to the audio part of the plugin. While
  the window of the plugin is open, the controller gets all values that play,
  also from clip envelopes and modulators.
- The sections of the device panel come from the units of the plugin
  (`IUnitInfo`), for example "Filter/Envelope".
- A VST3 plugin shows its own window on Linux (see [The window of a
  plugin](#the-window-of-a-plugin)).
- MIDI controllers (CC, pitch bend, channel pressure) go to the parameters
  that the plugin maps to them. Key pressure goes as a VST3 event. The MPE
  note bend goes as a tuning note expression and the MPE slide as a
  brightness note expression. The note ID of each note is its pitch.
- Side-chain: a VST3 effect with a second audio input (an aux bus) gets a
  "Side-chain" item in its right-click menu, like the compressor. Use the
  console command `sidechain <DEVICE> <TRACK> [TAP]` too. A plugin in its own
  process has no side-chain input yet.

Plugins in their own process:

- Use this for a plugin that is not stable. Right-click the device box (or
  the instrument box) and select "Run in own process". The project keeps
  the setting. The change is one undo step.
- The plugin then has more latency: one audio callback and one plugin block
  (about 12 ms at 48 kHz with 512 frames). The engine compensates it.
- If the plugin crashes or does not answer for 2 seconds, Sounder stops its
  process and shows "crashed" with the reason. The rest of the project
  continues to play: the effect passes its input, the instrument is silent.
- "Restart" starts the plugin again with its last state (Sounder copies the
  state every 5 seconds). If a parameter value made the crash, change the
  value before the restart, or click "Restart with defaults": the plugin
  then starts without its state and with the default value of each
  parameter. "Restart with defaults" is one undo step.
- If the plugin asks for a restart (for example for a new latency), Sounder
  starts its process again with the current state.
- An instrument plugin with an audio input gets the audio input of its track
  also in its own process.
- If the computer is busy, a block can come too late: a dropout. The device
  box shows the number. The first blocks after the start of the process can
  be late (7 blocks in a test). Many dropouts later make clicks: then use a
  larger block size in Settings.
- Console: `isolate <DEVICE>|<TRACK> on|off`,
  `restartplugin <DEVICE>|<TRACK> [defaults]`, `dropouts <DEVICE>|<TRACK>`.
  `fx` shows ", own process" for these devices.
- A change of the sample rate or a restart of the audio device starts all
  plugins again with their saved state.
- You can save while the song plays. The project keeps the values that you set
  (with a knob, a preset, MIDI learn or the plugin window). A value that only
  automation, a clip envelope or a modulator moves does not go into the project.
- Limits for plugins of other makers: if automation holds a moved value,
  Sounder loads the plugin a second time for a moment to make the saved state.
  A plugin with a long load time thus makes the save longer. If the second
  load fails, the plugin state has the moved values, but the parameter values
  of the project are correct and win when the project opens. If a plugin
  reports an automation value late or rounded, Sounder takes it as an edit
  in the plugin window.
- Each plugin gets the tempo, the song position, the time signature and the
  play state of the transport. Tempo-synced LFOs and arpeggiators use them.

Presets:

- A preset is a file with the state of a device. Presets work for all
  plugins that save a state, and for all built-in instruments and effects.
- Each device box has the preset bar: the presets menu, ◀ and ▶, "Save…".
  The browser shows all presets in the "Presets" section.
- Your presets are in `presets/<ID>/` in the data folder
  (`~/.local/share/sounder` on Linux). The ID is the plugin ID, or
  `builtin.<kind>` for a built-in device (for example `builtin.reverb`).
  Factory presets are in the `presets` folder next to the program.
- Each built-in device has factory presets, for example "Warm pad" and
  "Pluck" for the synth, "Drum punch" for the compressor, "Large hall" for
  the reverb, "Tight" for the drum machine. "Init" has the default values.
- A preset of a built-in device keeps the parameter values, not the samples
  of the sampler. A drum machine preset keeps the samples of its pads, with
  paths relative to the preset folder. A drum preset can also name a kit
  file (a `drumkit <PATH>` line in its state, relative to the preset
  folder): the load gives the values and the samples of the kit. A drum
  preset without samples (for example "Tight") keeps the samples of the pads.
- A preset load is one undo step. The preset name shows in the menu until
  Sounder stops.

Synth plugins of Sounder. They are part of the program: they are always in
the browser, and a project with them opens on each computer with Sounder.
Settings → Plugins shows a `.clap` file of one of these synths in a plugin
folder as "Not used".

| Plugin | Sound |
|--------|-------|
| Sketch | A small subtractive synth: one oscillator (saw, square, triangle, sine), a resonant low-pass filter, one envelope for the level and the filter, an LFO with tempo sync, poly, mono and legato play, unison (up to 4 voices for each note), glide and a chorus. 16 voices. The mod wheel adds vibrato. Pressure (aftertouch) opens the filter. Pitch bend uses "Bend range". |

| Mono | A monophonic synth of the analog type. See "Mono" below. |
| MDRC | A synth with the sound of a home computer chip of the early 1980s. See "MDRC" below. |
| Supernova | A polyphonic virtual analog synth with a supersaw. See "Supernova" below. |
| FM6 | A six-operator FM synth that reads SysEx voices. See "FM6" below. |
| Workstation | A sample-based synth with programs and combis. See "Workstation" below. |

More synth plugins come in the next versions (see the plan).

### Mono

Mono plays one note at a time. The signal goes from the oscillator mixer
through the drive and the filter to the amplifier.

![The panel of Mono](images/guide-synth-mono.png)
*The panel of Mono with its sequencer lane at the bottom.*

- **Oscillator mixer.** Set the level of each source:
  - "Saw". "Ultrasaw" adds two copies of the saw that move slowly against
    it. The sound becomes thick and moves. "Ultrasaw rate" sets the speed.
  - "Pulse" with "Pulse width" (0.5 is a square).
  - "Triangle" with "Metalizer": a wave folder. More metalizer gives more
    bright harmonics.
  - "Sub": a square or a sine, one or two octaves down.
  - "Noise": white noise.
- **Filter.** "Filter mode" selects low pass, band pass, high pass or notch
  (12 dB/octave). At a "Resonance" of about 0.96 and more, the filter
  oscillates: it makes a sine at the cutoff without an input. With
  "Key track" 1 this sine follows the keys. "Drive" adds distortion before the
  filter. "Brute factor" sends the filter output back to its input: the
  sound becomes rough.
- **Envelopes.** The filter envelope moves the cutoff ("Env amount", in
  octaves, also negative), the pulse width ("Env to width") and the metalizer
  ("Env to metal"). The amp envelope sets the level.
- **LFOs.** LFO 1 can move the pitch, the pulse width, the metalizer, the
  cutoff and the level. LFO 2 is the vibrato: "Vibrato" is always on,
  "Wheel to vibrato" adds depth with the mod wheel. Both LFOs can follow the
  tempo ("LFO sync").
- **Notes.** "Note priority" selects the key that plays when you hold more
  than one key: the last, the lowest or the highest. With "Legato" on, a new
  key that you press while you hold a key does not start the envelopes again.
  "Glide" sets the time of the pitch slide to a new note.
- **Arpeggiator.** "Arp mode" (up, down, up and down, random, order of the
  key presses) plays the held keys one after the other. "Arp rate" is a note
  value. When the transport plays, the steps follow the bars and beats.
  When the transport is stopped, the arpeggiator starts at the first key
  press at the project tempo. "Arp octaves" adds octaves, "Arp swing" moves
  each second step later, "Arp gate" sets the note length.
- Pressure (aftertouch) opens the filter ("Pressure to cutoff").

- **Filter 2.** The page "Filter 2" has a second filter with all filter
  types of the synths ("Low 12" to "Drawn", see Synth v2). "Filter 2 type"
  "Off" (the default) keeps the sound of one filter. "Filter routing":
  "Serial" sends filter 1 into filter 2, "Parallel" mixes both with "Filter
  balance" (0 is filter 1 only, 1 is filter 2 only). "Filter 2 cutoff",
  "resonance", "morph" (the SVF morph, the comb damping, the vowel), "Filter
  2 env" (the filter envelope in octaves) and "Filter 2 key track". The Mod
  kit can move the cutoff, the resonance, the morph and the balance.
- **Note sequencer.** The page "Seq" plays a note lane of the Mod kit.
  Click "Add a note lane": a lane of 16 steps comes in, and "Sequencer" goes
  on. Each step is a column:
  - The note: drag up or down. The value is the semitones from the key that
    you hold (double-click: 0).
  - The gate: click for a note or a rest. Drag left or right for the note
    length.
  - The velocity: drag up or down.
  - "S" (slide): the note glides into the next note without a new envelope
    start ("Seq slide" is the glide time).
  - "A" (accent): a louder note with more filter envelope ("Seq accent" is
    the amount).

  The lane has up to 64 steps (the steps field) and a step length (1/32,
  1/16, 1/8, 1/4, 1/16 T). With "On the bars", the steps follow the song
  position while the transport plays. Without it, the first key starts the
  lane at step 1. The sequencer plays while you hold a key: the key
  transposes the sequence. "Seq hold" lets the sequence play while the
  transport plays, also without a key (with the last key). The arpeggiator
  does not play while the sequencer is on. A frame marks the step that plays
  now, also in the folded row of step boxes. The lane is also a modulation
  source ("Lane 1"): its step values can move any target.

![Mono plays its note sequencer](images/guide-mono-steps.png)
*Mono plays its note sequencer: the frame is on the step that plays now.*

Mono has 32 factory presets. The presets "Kit …", "Seq Acid Line", "Seq Vowel Pulse" and "Dual Filter Lead" use the Mod kit. "Seq Acid Line" and "Seq Vowel Pulse" play the sequencer, "Dual Filter Lead" and "Seq Vowel Pulse" use filter 2. Mono has no audio input: a MIDI track gives
no audio to its instrument.

### MDRC

MDRC is a synth with the sound of a home computer chip of the early 1980s. One
chip has three oscillators, one filter and a volume with 16 steps. MDRC can
play up to eight chips. In the computer, a program changed the settings of this one chip many
times in each second: thus three oscillators played drums, chords and melodies together.
MDRC has the chip and also these fast changes.

Start with a preset: "Brick Stomp" is a bass, "Neon Needle" a lead, "Dusk Ladder" a fast minor
chord, "Wide Aurora" a pad and "Cellar Kick" a drum. The full list is at the end of this section.

MDRC models the behavior of the sound chips MOS 6581 and 8580, which were in
the Commodore 64 home computer. It is not a product of the owners of these
names, and they do not support it. The names belong to their owners.

- **Oscillators.** Each of the three oscillators has a wave: triangle, saw,
  pulse, noise, or two or more waves together. Two waves together do not add:
  they make a new, thinner sound. "Ring" and "sync" use the oscillator before
  (oscillator 1 uses oscillator 3). An oscillator with the wave "Off" is silent
  but can still be this source. With "key follow" off, the oscillator plays
  C3 for each key.
- **Envelopes.** Attack, decay, sustain and release have 16 steps each, with
  the times of the chip.
- **Filter.** "To filter" sends an oscillator through the filter. "Low pass",
  "Band pass" and "High pass" can be on together. If all three are off, you
  hear only the oscillators that do not go through the filter. "Velocity to
  cutoff" and "Key track" follow the newest note.
- **Chip.** The 6581 has a bent cutoff curve and more distortion. The 8580 is
  cleaner. "Character" changes the cutoff curve and the distortion from one 6581
  to another. "Volume" has 16 steps. With "Volume clicks" on, a step clicks as
  on the chip. "Computer output" is the soft filter at the output of the
  computer. "Noise floor" adds the noise of the chip: MDRC then sounds also
  without a note. "Envelope fault" makes some fast notes start late, as
  on the chip. "Clock" selects the clock of the PAL or the NTSC computer.
- **Voices.** "Voice mode" has four modes:

  | Mode | What plays |
  |------|------------|
  | Poly | Each note has its own chip with three oscillators. "Voices" is the highest number of notes. |
  | Three notes | One chip plays up to three notes. Each note has one oscillator, with the settings of oscillator 1. The notes share one filter. |
  | Mono | One chip plays one note. A key that you press while you hold another key does not start the envelopes again. |
  | Unison | One note plays on all "Voices" chips. "Unison detune" and "Width" spread them. |

- **Hard restart.** The chip closes the old envelope one or two frames before
  each note, so each note starts the same way. All notes are later by this
  time. "Frame clock" sets the length of a frame: 50 Hz is 20 ms.
- **Frame tables.** The music programs of the computer changed the chip 50 or 60
  times in one second. The four frame tables of MDRC do the same. See "Frame
  tables" below.
- **Modulation.** The page "Mod" has the Mod kit, as in Supernova and Mono.
- **High notes.** The chip cannot play above approximately 3.8 kHz (the key B7). A
  higher note plays one or two octaves lower.
- **Vibrato.** The vibrato starts "Vibrato delay" after the note. The mod wheel
  adds depth ("Wheel to vibrato").

**The page "Sound"** shows the sound while it plays:

![The page Sound of MDRC](images/guide-mdrc-sound.png)
*The page "Sound" while a note plays.*

- Each oscillator has a scope with two periods of its wave, from the newest note. Without
  a note, the scope shows the wave of the knobs in a dim color.
- The buttons `T`, `S`, `P` and `N` switch the waves on and off. The buttons "Filter",
  "Key", "Ring" and "Sync" are the switches of the oscillator. The number after "Ring" and
  "Sync" is the oscillator that they use.
- Drag the points of the envelope, or select the times in the menus `A`, `D`, `S` and `R`
  under it. The bar at the right edge is the level now.
- Drag the handle `F` in the curve of the filter: left and right for the cutoff, up and
  down for the resonance. The mark at the top shows the cutoff now, with the cutoff
  table and the modulation.
- The block "Chip" has a scope of the output and 8 lights: one for each chip that sounds.

![MDRC in the light theme](images/guide-mdrc-light.png)
*Three notes in the light theme: three lights are on.*

**The large window.** Click "Large" at the left of the preset header. The window has the page
"Sound" and under it the four frame tables, with larger knobs and pictures. Drag an edge or a
corner to change its size: the controls have four sizes, and the pictures fill the rest. The
window keeps its size, and it stays open when you select another track. Click "Large" again or
the cross to close it. To use a modulation source, drag it from the device panel onto a knob of the
window.

![The large window of MDRC](images/guide-mdrc-large.png)
*The large window: the sound, and all four tables on one time axis.*

**The tab.** Click "Open as a tab" over the devices. The panel then uses the largest controls
that fit. For more room, hide the clip area with "Hide" or close the browser.

![MDRC in a tab](images/guide-mdrc-tab.png)
*MDRC in the tab of the devices.*

A synth in a plugin process of its own has no live pictures: it shows the waves of the knobs.

**CPU.** Each chip that sounds costs CPU time. For less, use fewer "Voices",
"Three notes" or the 8580.

#### Frame tables

A frame table is a list of up to 64 steps. Each step stays for one frame of the
"Frame clock", or for more frames with a higher speed. The clock can also be a
note value of the project: then the steps follow the tempo.

| Table | What a step does | Examples |
|-------|------------------|----------|
| `wave` | Sets the waves of an oscillator: `T`, `S`, `P`, `N` (triangle, saw, pulse, noise), `-` (no wave) or `.` (the wave, the ring and the sync of the knobs). The letters `r`, `y`, `t` after it turn on ring, sync and the test bit. | `N`, `TP`, `Pr`, `.`, `-` |
| `pitch` | Moves the pitch in semitones (-48 to 48), plays a fixed key (0 to 127), or plays a held key. | `+7`, `-12`, `=36`, `k1` |
| `pulse` | Sets the pulse width (0 to 4095, 2048 is a square), or adds to it for a number of moves (1 to 255). | `=2048`, `+24*40` |
| `cutoff` | Sets the cutoff (0 to 2047), or adds to it. | `=1900`, `-60*8` |

Each table has these settings:

- **Speed**: the frames of one move, 1 to 16.
- **Loop**: the step that comes after the last one. Without a loop, the last step
  stays.
- **Release**: the step that plays when the note ends. The steps from there on
  do not play while you hold the key.
- **Oscillators**: which of the three oscillators follow the table. The cutoff table has
  no such setting. In the voice mode "Three notes", each note uses the setting of oscillator 1.

"Table start" selects when the tables start again: with "Each note", or with "First
note" only when no other key is down (in "Mono", "Unison" and "Three notes").

The steps `k1` to `k8` play the keys that you hold, from the lowest key. With fewer
keys, the count starts again. They work in the voice mode "Mono". Hold a chord, and one
chip plays it as a fast arpeggio. In the other modes, these steps play the note.

The value of a pulse or cutoff table replaces the knob. The Mod kit, "Key track"
and "Velocity to cutoff" add to it.

The page "Tables" of the panel is the editor of the tables:

![The page Tables of MDRC](images/guide-mdrc-tables.png)
*The wave table, with the pictures of the other tables at the right.*

- Select a table with its button. The button shows the number of steps.
- Click a free place or "+" to add a step. "−" removes the last one.
- In the wave table, click the waves and the switches of a step. "Knobs" is the step `.`. Drag
  sideways to change more steps.
- In the other tables, drag over the bars to draw the values, and over the row "Moves" to
  draw the numbers of moves. One drag is one undo step.
- Right-click a step to change its kind (for example a fixed key), to add or remove a
  step, or to put the loop (mark L) or the release (mark R) there.
- The text under the steps has the same form as in the console. Change it and press Enter.
- The thick frame around a step shows the step that plays. The thin frame shows the selected
  step.
- Drag the mark `L` or `R` to another step to move the loop or the release.
- The small pictures at the right show what the other tables do after the start of a held
  note, on one time axis. The numbers are frames. The dim part shows the passes of the loop. Click a picture to
  edit its table.
- The keys work while the pointer is on the steps:

  | Key | Change |
  |-----|--------|
  | Left, Right | Select a step. |
  | Up, Down | Change the value (Shift: the smallest step). In the wave table: select a button. |
  | Page Up, Page Down | One octave in the pitch table, one more or one less move in the pulse and the cutoff table. |
  | Enter | The next kind of the step. In the wave table: switch the button. |
  | Insert, Delete | Add a copy after the step, remove the step. |

You can also change the tables with the console or with an agent
(`synth_patch_write`, see section 17). In the console, the numbers of the steps
start at 1:

```
frametable 2                                 (show the tables of track 2)
frametable 2 pitch +0,+4,+7,+12 loop=1       (a fast major chord)
frametable 2 pulse =2048,+44*40,-44*40 loop=2 osc=1
frametable 2 pitch speed=2                   (change only the speed)
frametable 2 wave off
```

The project, the presets and the A/B compare keep the tables. A change is one undo step.

**Example: an arpeggio.** This makes a minor chord from one key.

1. Load the preset "Init" and open the page "Tables".
2. Select the pitch table. Write `+0,+3,+7,+12` into the text field and press Enter.
3. Hold a key: you hear the four tones one time, and the last tone stays.
4. Right-click step 1 and put the loop there. The tones now play again and again, and you hear
   them as one chord. For a major chord, use `+4` in place of `+3`.
5. Set the speed to 2 for a slower arpeggio. Or set the "Frame clock" to 1/32 and the speed to 2:
   each tone is then a sixteenth note in the tempo of the project.
6. Select the pulse table, write `=800,+30*50,-30*50` and put the loop on step 2. The pulse gets
   wide and thin, and the chord sounds alive.

In the console, the same sound is:

```
frametable 2 pitch +0,+3,+7,+12 loop=1 speed=2
frametable 2 pulse =800,+30*50,-30*50 loop=2
```

**Example: a drum.** A drum is a short note with a different wave and pitch in each frame.

1. Load the preset "Init". On the page "Sound", set "Sustain" of oscillator 1 to 0 and "Decay" to
   300 ms. Turn off "Filter" of oscillator 1.
2. Open the page "Tables". Write `N,TP,P,P,N` into the wave table: one frame of noise is the hit,
   three frames of pulse are the body, and the noise is the tail.
3. Write `=90,=50,=42,=36,=80` into the pitch table. A number with `=` is a fixed key, so each key
   of the keyboard plays the same drum. The body falls from `=50` to `=36`.
4. Leave the loop off in both tables: the last step stays until the end of the decay.
5. Change the drum. For a kick, use `N,T` and `=90,=60,=48,=40,=34,=31`. For a tom that follows the
   keys, use `+12,+7,+4,+2,+0` as the pitch. For a finer fall, set the "Frame clock" to 200 Hz and
   use more steps.

**Presets.** MDRC has "Init" and 67 sounds. The browser shows a description of each one.

| Category | Presets |
|----------|---------|
| Bass | Clay Bass, Brick Stomp, Rubber Anvil, Acid Thimble, Octave Mule, Peat Bog, Hollow Barrel, Deep Cistern, Wet Concrete |
| Lead | Square Comet, Torn Sync, Neon Needle, Paper Trumpet, Kite String, Tin Whistler, Ring Hornet, Twin Meteor, Stutter Kestrel |
| Arpeggio | Spinning Dime (major), Dawn Ladder (major), Dusk Ladder (minor), Seventh Stair (minor seventh), Chord Relay (major seventh with a bass note), Suspended Moth, Octave Hopper, Grid Walker, Key Carousel, Key Fountain |
| Pad and strings | Slow Kiln, Wide Aurora, Harbor Lights, Cold Attic, Fog Engine, Slow Tide, Paper Strings |
| Keys and pluck | Slow Shutter, Stone Slab, Violet Slab, Three Candles, Wax Piano, Chapel Toy, Quill Box, Quick Bead, Knuckle Marimba, Bent Wire |
| Bell | Ring Lantern, Iron Chime, Ice Marble, Clock Tower |
| Drums | Gravel Drum, Tin Boot, Cellar Kick, Crater Boom, Cardboard Snare, Gated Shed, Sand Hat, Loose Foil, Paper Clap, Oil Drum, Copper Cow, Photon Zap |
| Effects | Falling Elevator, Rising Kettle, Broken Modem, Small Reward, Storm Window, Paper Engine |

- One key plays a full chord with most of the arpeggios, with "Stone Slab" (major), "Violet Slab"
  and "Harbor Lights" (minor). "Key Carousel" and "Key Fountain" play the keys that you hold.
- "Octave Mule", "Stutter Kestrel", "Grid Walker" and "Key Fountain" play in the tempo of the
  project.
- "Wide Aurora", "Harbor Lights", "Peat Bog" and "Kite String" use the mode "Unison": they play one
  key at a time.
- Many sounds react to the mod wheel. In most of them it opens the filter. In "Ring Hornet" it
  moves the ring modulation, and in "Paper Engine" it is the speed of the motor.

### Supernova

Supernova is a polyphonic synth of the virtual analog type. Its main sound
is the supersaw: seven saws with a small detune against each other. The
signal goes from the two oscillators through the filter to the amplifier,
then through the chorus and the delay.

![The panel of Supernova](images/features-supernova.png)
*The panel of Supernova.*

- **Oscillator 1.** "Osc 1 wave" selects the wave. "Osc 1 control 1" and
  "Osc 1 control 2" change it:

  | Wave | Control 1 | Control 2 |
  |------|-----------|-----------|
  | Supersaw | The detune of the side saws. The first half of the control gives a small detune, the last part a strong detune. | The level of the six side saws against the center saw. |
  | Feedback | The output of the saw moves its own phase: more control gives a rougher sound. | Not used. |
  | Triangle mod | A fold of the triangle: more control gives more harmonics. | Not used. |
  | Noise | The color, from dark to white. | Not used. |
  | Square | The pulse width. | The LFO 1 amount on the pulse width (PWM). |
  | Saw | The detune of a second saw (up to half a semitone). | The level of the second saw. |

- **Oscillator 2.** "Osc 2 wave" is square, saw, triangle or noise. "Osc 2
  coarse" and "Osc 2 fine" set its pitch against oscillator 1. "Balance"
  mixes the two oscillators (0 is only oscillator 1). "Ring mod" adds the
  product of the two oscillators. "Cross mod" lets oscillator 2 change the
  frequency of oscillator 1. With "Osc 2 sync" on, oscillator 2 starts a new
  cycle with each cycle of oscillator 1 (hard sync): change "Osc 2 coarse"
  to change the sound, not the pitch.
- **Pitch envelope.** "Pitch env depth" (in semitones, also negative) moves
  the pitch at the note start and goes back in "Pitch env decay". "Pitch env
  target" selects oscillator 1, oscillator 2 or both.
- **Filter.** "Filter type" is low pass, band pass or high pass. "Filter
  slope" is 12 or 24 dB/octave. The filter envelope moves the cutoff ("Filter
  env", in octaves, also negative).
- **LFOs.** LFO 1 has a shape, a rate or a tempo sync, and a "LFO 1 fade":
  the time after the note start until LFO 1 has its full depth. It can move
  the pitch, the cutoff and the level. LFO 2 is a sine for the vibrato
  ("LFO 2 to pitch", and "Wheel to vibrato" with the mod wheel), the cutoff
  and the level.
- **Voices.** "Voices" sets the number of voices (4 to 16). "Voice mode" is
  poly, mono or legato. "Unison" plays up to 4 voices for each note with
  "Unison detune". "Glide" sets the time of the pitch slide.
- **Tone modes.** "Tone mode" is single, dual or split:
  - Dual plays each note on two layers, A and B.
  - Split plays the keys below "Split key" on layer B and the other keys on
    layer A. The split key is a MIDI note number (60 is the middle C).
  - Layer B is the same sound as layer A, with these changes: "B transpose",
    "B detune", "B osc 1 wave", "B cutoff" (in octaves) and "B level".
  - "Layer spread" puts layer A to the left and layer B to the right.
  - In the dual and split modes, each layer has half the voices.
- **Motion control.** Two motion sets record the movement of one parameter
  in a loop and play it again:
  1. Select the parameter in "Motion 1 target" (cutoff, resonance, the
     oscillator 1 controls, balance, filter envelope, LFO 1 to cutoff or
     cross mod) and the loop length in "Motion 1 length" (1 to 8 bars, at
     most 32 quarter notes).
  2. Set "Motion 1 mode" to "Record" and move the target parameter. The loop
     follows the bars and beats when the transport plays.
  3. Set "Motion 1 mode" to "Play". The recording now sets the parameter.
     "Off" gives the control back to the knob.

  A new record starts from the current value of the knob. The recordings are
  part of the plugin state: the project and the user presets keep them. A
  factory preset has no recording.
- **Arpeggiator.** The same as the arpeggiator of Mono ("Arp mode", "Arp
  rate", "Arp octaves", "Arp swing", "Arp gate"). It plays one note at a
  time through the tone mode.
- **Effects.** "Chorus type" is chorus or flanger. "Chorus mix" 0 turns the
  chorus off. The delay follows the tempo with "Delay sync", or uses "Delay
  time" with "Delay sync" off. "Delay mix" 0 turns the delay off.
- Pressure (aftertouch) opens the filter. Pitch bend uses "Bend range".
- **Wavetable oscillator.** The page "Wave" has a third oscillator that
  plays a wavetable. "Table mix" mixes it with oscillators 1 and 2: 0 is
  only oscillators 1 and 2 (the sound of older projects), 1 is only the
  table. "Table" selects a built-in table (Basic, Harmonics, Vocal, Pulse,
  Organ) or "User". "Table position" moves through the frames of the table.
  "Table coarse" and "Table fine" set the pitch. "Table unison" plays 1 to
  16 copies, "Table detune" spreads them (in cents) and "Table blend" sets
  the level of the outer copies against the center copies.
  - The user table: click "Factory" for one of the 28 factory tables,
    "Import…" for a WAV file, "Clip" for an audio clip of the project, or
    "Edit…" for the wavetable editor. The table goes into the plugin state:
    the project and the presets keep it. A new user table sets "Table" to
    "User" and "Table mix" to 1 if the mix was 0. "✕" removes the table.
  - A drag on the 3D view changes the position.
  - "Table position" and "Table mix" are Mod kit targets that move at each
    sample: a fast LFO on them gives no steps.
- **Inserts.** The page "Insert" has two effects in each voice after the
  filter, the inserts of Synth v2: soft, hard and tube drive, fold, crush,
  comb, frequency shift, ring, delay and formant. Each insert has "type",
  "amount", "freq", "key track", "feedback" and "mix". The amount, the
  frequency, the feedback and the mix are Mod kit targets.

Supernova has 44 factory presets: leads, pads, plucks, basses, arpeggios,
and dual and split sounds. The 6 presets "Kit …" use the Mod kit. "Table
Vocal Lead", "Table Glass Pad", "Hyper Table Saw" and "Fold Table Bass" use
the wavetable oscillator, "Fold Table Bass" and "Formant Drive Keys" use the
inserts.

### FM6

FM6 is a polyphonic FM synth with six operators. An operator is a sine
oscillator with its own envelope. A modulator changes the phase of the
operator below it: this makes the harmonics. A carrier goes to the output.
The algorithm sets which operators are modulators and which are carriers.

![The panel of FM6](images/guide-synth-fm6.png)
*The panel of FM6 with the operators and the matrix.*

- **Algorithm.** "Algorithm" has 32 steps. The step name shows the routing:
  "2>1" means operator 2 modulates operator 1, "6>5>4>3" is a chain, "fb6"
  is the feedback of operator 6 to itself, and "fb4>6" (algorithm 4) is a
  feedback loop from operator 4 to operator 6. The operators without ">" after
  them are carriers. "Feedback" (0 to 7) sets the feedback amount.
- **Operators.** Each operator has 21 parameters with the name "Op N ...":
  - "rate 1" to "rate 4" and "level 1" to "level 4" (0 to 99): the envelope.
    At the note start the envelope goes to level 1 with rate 1, then to
    level 2 and level 3. It stays at level 3 while you hold the key. After
    the key release it goes to level 4 with rate 4. A higher rate is faster.
    For a carrier, level 4 above 0 keeps the note on after the release.
    The page "Ops" shows the envelopes in a picture (see below).
  - "output level" (0 to 99): 8 steps are 6 dB. For a modulator, a higher
    level gives more harmonics.
  - "mode", "coarse" and "fine": in "Ratio" mode the frequency is the key
    frequency times the coarse value (0 is 0.5) times 1 + fine / 100. In
    "Fixed" mode the frequency does not follow the key: coarse 0 to 3 gives
    1, 10, 100 or 1000 Hz, and fine multiplies it by up to 9.8.
  - "detune" (-7 to 7): about one cent for each step.
  - "break point", "left depth", "right depth", "left curve" and "right
    curve": the keyboard level scaling. The level changes below and above the
    break point (C3 is the middle C, MIDI note 60). "-Lin" and "-Exp" make the
    level lower, "+Lin" and "+Exp" make it higher.
  - "rate scaling" (0 to 7): the envelope is faster on high keys.
  - "velocity sens" (0 to 7): the velocity changes the level.
  - "amp mod sens" (0 to 3): how much the LFO changes the level.
- **Picture of the envelopes.** The page "Ops" shows the envelopes of the 8
  operators. The line of the selected operator is strong, the other lines are
  weak. The height is the level in dB. The handles "1" to "3" are the ends of
  the first three stages, "4" is the end of the release. The bar between "3"
  and "4" is the time while you hold the key. Drag a handle up and down for the
  level, and left and right for the rate: a slower stage is wider. The width is
  not a time scale. The text at the handle tells the time of the stage for the
  middle C. Hold Shift for fine steps. Double-click a handle for the default
  values. The output level of the operator is not in the picture.
- **Pitch envelope.** "Pitch rate 1" to "Pitch rate 4" and "Pitch level 1" to
  "Pitch level 4". Level 50 is no pitch change, 0 and 99 are 4 octaves down
  and up.
- **LFO.** One LFO for all voices: "LFO wave" (triangle, saw down, saw up,
  square, sine, sample and hold), "LFO speed", "LFO delay" (the time before
  the LFO starts, then it fades in), "LFO pitch depth" with "Pitch mod sens",
  and "LFO amp depth" with the "amp mod sens" of each operator. With "LFO key
  sync" on, each note starts the LFO again. The mod wheel adds pitch depth
  ("Wheel to pitch") and amplitude depth ("Wheel to amp").
- **Other parameters.** "Osc key sync": the operators start at phase 0 with
  each note. "Transpose" (-24 to 24 semitones). "Voice mode" (poly, mono,
  legato) with "Glide". "Bend range" for the pitch bend. "Output" "12-bit"
  makes the output coarse, as a 12-bit converter does. FM6 has 16 voices.
- **Matrix routing (8 operators).** The page "Routing" shows the operators
  as a graph (the carriers in the bottom row, a modulator above the
  operators that it modulates, a loop for the feedback) and the matrix.
  - "Routing" "Algorithm" plays the algorithms with operators 1 to 6.
    Operators 7 and 8 do not play. A voice of a `.syx` file uses this
    routing.
  - "Routing" "Matrix" plays eight operators. A row of the matrix is the
    operator that gets the modulation, a column is the operator that gives
    it ("FM 3 to 1": operator 3 modulates operator 1). A cell on the
    diagonal is the feedback of the operator. The column "Out" sets the
    output level of each operator: an operator with an output above 0 is a
    carrier.
  - Drag a cell up or down to change its level. A double-click sets 0 or
    100 %. A right-click gives "Set to 0 %" and MIDI learn.
  - "Edit as matrix" copies the algorithm and its feedback into the matrix
    and switches to "Matrix". The sound stays the same.
- **Operator waves.** "Op N wave" is the sine or a built-in wavetable
  (Basic, Harmonics, Vocal, Pulse, Organ). "Op N shape" is the position in
  the table. A wave other than the sine works in both routings.
- **Mod kit.** FM6 has the Mod kit: LFO 1 is the LFO of FM6, LFO 2 to 8,
  Env 1 to 6 and the lanes are kit modulators. The targets are the output
  levels, the fine tune, the shapes, the matrix levels and the outputs of
  the operators. Drag a source chip onto a knob, or use the page "Mod".

![The page Ops of FM6 with the envelopes](images/guide-fm6-envelopes.png)
*The page "Ops" of FM6 with the envelopes of the operators.*

**SysEx voices.** The parameters of FM6 have the values and the steps of the
voice format of the reference synth. FM6 reads voice files (`.syx`) in this
format:

1. Add FM6 to a MIDI track and select the track in the device panel.
2. Click "Import .syx…" in the preset bar of FM6, and select a file. The file
   can have one voice or a bank of 32 voices.
3. Each voice becomes a user preset with the file name, the voice number and
   the voice name, for example "FM6 Factory 05 Glass Bell". FM6 loads the
   first voice. A wrong checksum gives a message, but the voices load.
4. Click "Export .syx…" to save the current voice as a single voice file.
   FM6 keeps the voice name of an imported voice.

In the console: `importsyx <TRACK> <FILE>` and `exportsyx <TRACK> <FILE>`.

FM6 has 32 factory presets and "Init" (one sine). The file
`presets/org.sounder.fm6/FM6 Factory.syx` has the 32 factory presets as a bank.
Use it to try the import. Sounder does not include voices of other people.
The presets "Matrix Bell 8" (eight operators), "Table Organ FM" (table
waves) and "Kit FM Growl" (a kit LFO on a matrix level) use the new
functions. A `.syx` file cannot keep them: "Export .syx…" saves operators 1
to 6 and the algorithm only.

### Workstation

Workstation is a sample-based synth. Its sounds come from multisamples:
recordings of an instrument at different keys (and for the piano, at two
velocities), and synthesized sounds. A program plays one or two multisamples
through a filter and envelopes. A combi plays up to 8 programs together.

![The panel of Workstation](images/guide-synth-workstation.png)
*The panel of Workstation with the programs and the zone map.*

**Multisamples.** "Osc 1 sample" and "Osc 2 sample" have 20 steps: Piano,
Strings, Cello, Trumpet, Horn, Flute, Harp, Marimba, Glockenspiel, Organ,
Bright Organ, Choir, Bell, Pick Bass, Saw, Square, Pulse, Sine, Noise and Drum
Kit. Each multisample has zones: a key range and a velocity range for each
file. A file plays at other keys with a changed pitch. Sustained sounds
(strings, brass, flute, organ, choir, waves) have a loop, so a held note does
not stop. "Drum Kit" has one drum on each key from C2 (36): kick, rim, snare,
clap, closed hat (42), open hat (46), crash (49) and ride (51).

**Sample zones (your samples).** The step "User" of "Osc 1 sample" and
"Osc 2 sample" plays the sample zones of the page "Zones". A zone is a
sample with a key range, a velocity range, a root key, a tune (cents), a
gain (dB), a loop (start and end frame, or none) and a round robin group.

- The map shows the keys from left to right and the velocity from the
  bottom up. Each zone is a box in the color of its group, with a dot at its
  root key. Click a zone to select it: its fields show under the map. Drag
  an edge of the selected zone to change its keys or velocities, or drag the
  zone to move it with its root. Each change, also a whole drag of a value, is one undo step.
- A box shows the waveform of its sample, from the start at the left to the
  end at the right. Of zones with the same keys and velocities, only the
  selected zone or the last zone shows its waveform. A file that Sounder
  cannot read gives a box without a waveform.
- Add zones: "Import…" (WAV files), drop WAV files from the file manager on
  the map, or drop a sample from the browser on the map. The new zones start
  at the key under the pointer. One file gets the keys an octave around its
  root: a note name in the file name ("Piano C4.wav") is the root, else the
  key. More files get one key each (a drum kit). "Clip" adds a zone with the
  audio of a clip of the project (at most 20 s): the project keeps this
  audio. The first zones set "Osc 1 sample" to "User".
- Velocity layers: zones with the same keys and velocity ranges side by
  side. Round robin: zones with the same keys and velocities in different
  groups. Each new note plays the next group.
- The plugin reads the files when it loads its state, not in the audio
  thread. A project file keeps the paths relative to its folder (also with
  `..`), like the audio clips. A preset file keeps them relative to the
  preset folder.

![The zone map of Workstation](images/guide-workstation-zones.png)
*The zone map of Workstation with four samples.*

**Filter types.** "Filter type" selects "Classic" (the low pass of the older
versions, the default) or one of the filter types of the synths ("Low 12" to
"Drawn", see Synth v2). "Filter morph" sets the morph of the types with a
morph.

**Mod kit.** The page "Mod" has the Mod kit (see Synth v2): LFO 2 to 8, Env
3 to 6 and the lanes of the kit, velocity, key, the mod wheel, the pitch
bend, the pressure and a random value per note. The routes move the levels,
the detune of oscillator 2, the cutoff, the resonance, the morph, the key
tracking, the LFO amounts, the level and the pan of the voices of the Edit
program (not of the factory programs of a combi). Env 1 is the amp envelope,
Env 2 the filter envelope, LFO 1 the LFO of the program.

**Program parameters.**

- **Oscillators.** "Oscillators": single (oscillator 1) or double (both).
  For each oscillator: the sample, the level, the octave (-2 to +2), and the
  transpose (oscillator 1) or the interval and the detune (oscillator 2).
- **Pitch envelope.** At the note start the pitch is "Pitch env start"
  semitones away from the key. It goes to the key in "Pitch env attack"
  seconds. After the key release it goes to "Pitch env release level" in
  "Pitch env release" seconds.
- **Filter.** A low-pass filter for each oscillator: "Cutoff", "Resonance",
  the filter envelope ("Filter attack", "decay", "sustain", "release") with
  "Filter env amount" in octaves, "Key tracking" (1: the cutoff follows the
  key), "Velocity to cutoff" (soft notes are darker), "Osc 2 cutoff" (the
  cutoff of oscillator 2 relative to oscillator 1) and "Pressure to cutoff"
  (aftertouch).
- **Amp.** The amp envelope ("Amp attack" to "Amp release"), "Velocity to
  level" (0: all velocities have the same level), "Key level scaling" (dB for
  each octave above C4), "Level" and "Pan".
- **LFO.** "LFO wave", "LFO rate", "LFO delay" (the LFO fades in during this
  time after the note start), "LFO to pitch" (vibrato in cents), "LFO to
  cutoff" and "Mod wheel to pitch" (more vibrato with the mod wheel).
  "Bend range" sets the pitch bend.
- **Effects.** "FX 1" and "FX 2", each with a type, a mix and two controls A
  and B, and "FX routing" (serial: effect 1 then effect 2, or parallel):

  | Type | A | B |
  |---|---|---|
  | Hall, Room | size | damping |
  | Delay | time (20 ms to 1.5 s) | feedback |
  | Chorus, Flanger, Ensemble | rate | depth |
  | Phaser | rate | feedback |
  | Exciter | frequency | drive |
  | Distortion | drive | tone |

- **Voices.** "Voices": 16, 24, 32, 48 or 64. A new note above the limit
  fades out the oldest released note (else the oldest note) in 3 ms.

**Combis.** Set "Mode" to "Combi". Then the 8 timbres play, and the program
parameters above are the "Edit" program. For each timbre ("T1" to "T8"):

- "program": Off, Edit, or one of the 32 factory programs.
- "key low" and "key high": the key zone (a split).
- "velocity low" and "velocity high": the velocity zone (for example a soft
  and a loud sound).
- "channel": Any, or a MIDI channel 1 to 16. Sounder sends all notes of a
  track on channel 1. Other hosts and MIDI files can use more channels.
- "transpose" (-24 to 24 semitones), "level" and "pan".

A note plays on all timbres whose zones and channel match it. In combi mode
the effects of the plugin are the effects of the combi: the effects of the
programs do not play.

**Presets.** Workstation has "Init", 32 programs, 10 combis (the names
start with "Combi") and 2 presets with sample zones from the demo folder:
"Demo Drum Kit" (8 drums from C2 (36), two round robin snares, two velocity
layers of the closed hat) and "Vocal Chop Keys" (3 vocal samples on C3 to C6
through the "Vowel" filter with a kit LFO on the morph). Load them in the
preset bar of the device panel.

**Samples.** The samples are in `plugins/Workstation.samples` next to the
program (in the package and after `scripts/build-plugins.sh`). If
Workstation does not find this folder, it uses the `samples` folder of its
source code. Without samples, Workstation plays silence. The samples are CC0
recordings of the VSCO 2 Community Edition and synthesized sounds, not the
samples of the reference synth (`crates/sounder-workstation/samples/SOURCES.md`).
All Workstation instances share one copy of the samples: about 34 MB of memory.

Test plugins: the workspace has two CLAP test plugins (a gain effect with 16
frames of latency and a sine instrument). To try them:

```sh
cargo build -p sounder-test-plugins
mkdir -p /tmp/clap && cp target/debug/libsounder_test_plugins.so /tmp/clap/sounder-test.clap
CLAP_PATH=/tmp/clap cargo run --release
```

## 10. Automation

An automation lane changes one parameter of a track over time: the volume,
the pan, the mute, a send, a parameter of an effect device on the track, or a
parameter of the instrument. A parameter that changes the latency (the
lookahead of the compressor) has no automation.

![Automation lanes in the Arrangement view](images/features-automation.png)
*Automation lanes under the clips of the tracks.*

Add automation, for example a fade of the volume:

1. In the Arrangement view, right-click a track header and click "Add automation…". The
   button "A" in the header and Ctrl+Alt+A (for the selected track) do the same.
2. Click "Volume". A lane shows under the clips of the track. It has a mark for two seconds.
3. Double-click the lane where the fade starts, then lower where it ends. The line between
   the two points is the fade.

The same with a range: Shift+drag on the lane, right-click it, "Ramp down". "Ramp up" is a fade in.

The window "Add automation" finds each parameter of the track:

- Type a part of the name, of the device or of the section: "cut", "reverb mix". Up and Down
  select, Enter adds the lane, Tab goes to the next part, Esc or a click outside closes the window.
- "Usual" shows the knob that you moved last ("Last moved"), the mixer and the main parameters of
  each device with a plain word, for example "Cutoff brightness". A plugin shows its favorites, or
  its first knobs if it has no favorites.
- The other parts at the left show all parameters: the mixer, the instrument, each effect. A device in a
  rack chain stands under its rack. A Distortion shows only its bands that run, and an EQ only its
  points. Add the band or the point first. A parameter with a lane, a mapping, a macro or a modulator stays.
- Each row shows the value of now. "Show" marks a parameter that has a lane already: a click
  goes to the lane.
- A frozen track has only the mixer part. The effects in drum pad chains have no automation. The
  window tells you when this is so, and when the Session plays, because lanes do not play then.

![The window Add automation](images/guide-automation-add.png)
*The text "cut" finds the cutoff parameters.*

From a knob: right-click a knob, a fader or a send in any view, "Add automation". Sounder opens the
Arrangement at the new lane. "Show automation" goes to the lane that exists. A knob that cannot have
automation tells the reason.

The return tracks and the master have lanes too: click "Mixer lanes" in the toolbar, then right-click
their row or click its "A". The master has a crossfader lane.

Arrangement lanes (Arrangement view):

- A new lane starts as a flat line at the value that the parameter has now (for the volume,
  the fader value). "✕" in the lane header removes the lane. A lane is at least 30 points high, also
  under a low track.
- The lane header has two lines: the device ("Filter 2", "Mixer" or the instrument), then the
  parameter with its value at the play position. Hold the pointer on it to see the full name.
  With a large interface text and a low lane, the header has one line with the name.
- Click a lane header to go to the knob: the devices of the track open, and the knob lights for a
  moment. The volume, the pan, the mute, the sends and the crossfader light in the mixer.
- "▾" at the first lane folds all lanes of the track into a thin strip, for example "3 lanes". Click the
  strip to show them again. The track menu has "Hide automation lanes" and "Show automation lanes". The
  return tracks and the master have the same. Folded lanes keep their points and play. "Add automation"
  and "Show automation" unfold the lanes. The project file keeps the fold (format version 30). A fold is
  not an undo step.
- The left edge of the lane shows the top, middle and bottom values.
  Hold the pointer on the line or on a point: a label shows the time and the
  value. The label also shows while a point moves.
- Double-click a lane to add a point. Drag a point to move it. Double-click a
  point (or right-click it, "Delete point") to remove it. The positions snap
  to the grid of the view.
- Between two points, the value moves in a straight line or in a curve. Alt
  and a vertical drag on a segment bends it. Right-click a point: "Curve" sets
  the curve of the segment after the point, "Straight line" removes it. The
  mute and the stepped parameters (for example the filter type) hold each
  value until the next point.
- Ctrl+click points to select them. Shift and a drag on the lane select the
  points in a range. Drag a selected point to move all selected points.
  Delete removes them.
- "✏ Draw" in the toolbar: a drag on a lane draws points on the snap grid.
- Shapes: Shift+drag on a lane to select a time range (on the grid), then right-click the
  lane. "Ramp up" and "Ramp down" draw one line over the range. In "Shape", "Saw", "Triangle", "Sine",
  "Square" and "Pump" repeat with one cycle for each step of the Snap (one beat with the snap
  off). "Pump" drops at the start of each cycle and comes back, like a side-chain compressor.
  The menu shows the values that the shape uses: the lowest and the highest value of the lane in the
  range. A flat lane gives the bottom of the scale and its value. A shape writes normal points in one undo
  step. The values outside the range do not change. The clip envelopes have the same menu.
- "Scale the values" in the same menu makes the selected points deeper or flatter (25 to
  200 %) from the top, the middle or the bottom value. "Stretch the points" makes them × 0.5 to × 2 as
  long: the first point stays. With a range and no selected points, both use the points
  inside the range.
- The faders and the pan controls of the mixer show the automation value
  while a lane plays. A red frame marks an automated fader.
- The lanes play while the arrangement plays. While the Session grid plays, no
  lane plays, also not on the returns and the master: see [What plays](#what-plays).

![The shapes for a range of an automation lane](images/guide-automation-shape.png)
*The menu "Shape" for a time range on the volume lane of the track "Hats".*

Clip envelopes (clip editor of a slot or of a timeline clip):

- Click the button after "Clip envelope" to find the parameter. The window is the same as for
  "Add automation": type a part of a name, for example "cut", and press Enter. Esc changes nothing.
  "Usual" starts with "In this clip": the parameters with points in the clip. A "●" marks them.
- Edit the points as on an arrangement lane. The value
  next to the button is the envelope value at the play position, or the value
  of the track. An empty envelope shows the value of the track as a dashed line.
- The positions are from the clip start. The envelope of a slot clip repeats
  with each pass of a looped clip. The envelope of a timeline clip runs over
  the whole clip on the timeline and does not repeat.
- While the clip plays, its envelopes replace the arrangement lanes of the
  track. After the end of a timeline clip, the lanes of the track play again.
- Click "Envelope" in the clip header to show the clip envelopes of a timeline
  clip: under the notes of a MIDI clip, under the warp view of an audio clip.

![A clip envelope under the notes](images/guide-automation-envelope.png)
*The clip envelope of the cutoff under the notes of a clip.*

Override:

- A manual change of a parameter with an arrangement lane (with the mouse,
  in the console or from a MIDI controller) turns that lane off. The lane is
  gray, with "lane off" in the header. This applies to the lanes of the tracks, the return
  tracks, the master and the crossfader.
- "Re-enable automation" in the transport bar turns all these lanes on again,
  also the clip envelopes that a recording turned off.

Automation recording ("● Automation" in the transport bar):

1. Push "● Automation".
2. Play, and change a parameter: move a fader or a slider, or turn a MIDI
   controller that MIDI learn connects to the parameter.
3. The changes write points into the arrangement lane of the track, the
   return track or the master. If a session clip plays on the track, they
   write into the clip envelope of its slot, at the position that the clip
   plays (a looped clip repeats from its loop start).
4. While you change a parameter, your value plays. 0.4 s after the last
   change, or when the transport stops, the lane plays again.

Touch and latch: while the recording is on, a button next to "● Automation"
shows the mode. Click it to change the mode.

- Touch (the default): the recording ends 0.4 s after your last change.
- Latch: your last value stays after you let go. It writes over the old
  points until the transport stops (or until you turn the recording off).
  The points after the stop position stay. The clip envelopes of session
  slots always use the touch mode.

- The new points replace the old points between two changes. The curve
  before your first change stays.
- When the touch ends, a point keeps your last value up to the end of the
  touch. Then the line goes to the next old point.
- A device inside a rack has its own lane, as a device of the chain. A
  device in a drum pad chain cannot have a lane.
- All changes of one control in a short time are one undo step.

## 11. Projects and export

A project file has the extension `.sounder`. It is RON text: you can read
it in a text editor.

- The file keeps the tracks, the timeline clips, the clip slots, the scenes,
  the MIDI clips, the devices, the automation, the mixer and the transport
  settings (tempo, time signature, loop, metronome, launch grid, warp).
- The file also keeps the MIDI learn connections, the key mappings and the [notes](#notes). The mappings of the
  [buttons of the program](#buttons-of-the-program) are in the settings.
- The file does not keep the audio, the undo history or the play position.
- Each audio clip and each drum or sampler sample keeps the path of its
  file. A file in the project folder (or in a folder below it) gets a
  relative path. A file next to the project folder (they share a folder under
  the root, on Windows also the drive) gets a relative path with `..`, for
  example `../audio/kick.wav`. A relative path has the separator `/` on each
  system. Move the project folder and the folder of the
  samples together, and the project opens on another computer. Other files
  get an absolute path.
- A project can use the sounds of Sounder (`demo`, `impulses`, `presets`, `plugins`) after their folder
  is gone, for example after an update or on another computer. Sounder then uses the same sounds of
  the program that runs and tells you. The next save keeps the new place.
- The first fields are `format: "sounder-project"` and `version: 1`. A newer
  Sounder reads older versions. An older Sounder does not open a newer version.
- A project file with a number that is not finite (`NaN`, `inf` or `-inf`)
  does not open. Sounder never writes these values. The error names the line:
  change the value to a number in a text editor and open the file again.
- Sounder writes a project file into a temporary file first, then renames it.
  A crash during a save never damages the project file.

The File menu (in the window) and the shortcuts:

![The File menu](images/guide-project-file-menu.png)
*The File menu.*

| Item                | Shortcut     | Function |
|---------------------|--------------|----------|
| New from template   |              | Start a new project from a template. See "Templates" below. |
| New                 | Ctrl+N       | Start a new project: from the template "Default" if it exists, else empty. |
| Open…               | Ctrl+O       | Open a project file. |
| Open packed project… |             | Open a project that a person sent as one ZIP file. See "Packed projects" below. |
| Open recent         |              | Open one of the last 8 projects. |
| Save                | Ctrl+S       | Save the project. A project without a file asks for a file. |
| Save as…            | Ctrl+Shift+S | Save the project to a new file. |
| Collect and save…   |              | Copy all audio files (also of the take lanes, the samples, the zones of the Workstation, the impulse files and the originals of frozen tracks) into the `audio` folder next to the new project file, then save. The source files do not change. |
| Pack into one file… |              | Write the project and all its audio files into one ZIP file. See "Packed projects" below. |
| Save as template…   |              | Save the project as a template. See "Templates" below. |
| Versions…           |              | List the versions of the project and open one as a copy. See "Versions" below. |
| Export…             | Ctrl+Shift+R | Render the mix, the stems or the session clips to WAV, FLAC or MP3. |

- The window title shows the project name. `*` shows unsaved changes.
- While an export runs, the export window shows the progress and a "Cancel"
  button. "Cancel" stops the export after the current block and removes the
  unfinished file.
- Before New, New from template, Open and the close of the window, Sounder
  asks about unsaved changes: "Save", "Do not save" or "Cancel".
- An opened project shows at once. Its audio clips are grey with "loading…"
  until their audio comes. You can play, edit and save in this time: the
  clips keep their files. A clip of a missing file shows "file is missing".
- If a file of the project is missing, the window "Missing files" shows it.
  Its clips are silent. "Relink…" uses another file for all clips of the
  missing file. "Skip" keeps the clips silent; a save keeps their paths.

Autosave and recovery:

- Every 30 seconds, Sounder writes the project into an autosave file if it
  has unsaved changes: `<project>.sounder.autosave` next to the project file,
  or `autosave/untitled.sounder` in the data folder for a project without a
  file. The data folder is `$XDG_DATA_HOME/sounder` (default
  `~/.local/share/sounder`) on Linux, `~/Library/Application Support/Sounder`
  on macOS and `%LOCALAPPDATA%\Sounder` on Windows. A worker thread writes
  the autosave, so a big project does not stop the window.
- A clean stop deletes the autosave file. After a crash, the next start
  finds it and asks: "Recover" or "Delete the autosave". In the console, type
  `recover` or `discard`.
- A recovered project has unsaved changes until you save it.
- A lock file `<autosave>.lock` next to the autosave file names the Sounder
  that writes the autosave. A second Sounder with the same project does not
  ask "Recover?". It tells "The project is open in another Sounder" and offers
  "Open a copy" (a copy without a file: a save asks for a new file) or "Open
  it here too" (both windows then save to the same file). After a crash, the
  lock file stays, but its program does not run: the next start offers the
  recovery.
- If the system stops Sounder, unsaved changes go into the autosave first and no
  question shows: at a log off, a restart or a shutdown, with "Quit" in the application
  menu on macOS (Cmd+Q), with a closed terminal, and with a stop signal on Linux and
  macOS. The next start offers the recovery. Windows gives a program about 5 seconds: if
  the autosave needs longer, the last autosave stays.

Packed projects:

A packed project is one ZIP file with a project and all its audio files. Use it to send a project
to another person, to move it to another computer or to keep it. It is a normal `.zip` file: each
system opens it without Sounder, and mail and chat programs accept it.

![The window "Packed project"](images/guide-packed-project.png)
*The window "Packed project".*

To pack the open project:

1. Click File → "Pack into one file…". The window shows the number and the size of the audio
   files, the missing files and the plugins that the other computer needs.
2. Click "Choose the file…" and give a name. If audio files are missing, the button is "Pack
   without the missing files…".
3. The window shows the progress. "Cancel" stops the work and leaves no file.

Sounder packs the project as it is in the window, also with unsaved changes. The project, its file
and the audio files do not change. Before the file gets its name, Sounder reads it again and checks
each part.

To open a packed project:

1. Click File → "Open packed project…" and choose the ZIP file.
2. Choose a folder. The project gets a new folder there, with the name of the project. If the name
   exists, the new folder gets a number (`Song 2`). No existing file changes.
3. Sounder opens the project from the new folder.

What is in the file:

```text
Song/Song.sounder        the project
Song/audio/kick.wav      the audio files, byte for byte
```

- All audio files of the project are in it: clips, take lanes, clip slots, samples, drum kits, zones of the
  Workstation, impulse files, and the files of the originals of frozen tracks. Two files with the
  same name get different names (`kick-2.wav`).
- The whole project file is in it, with things that you do not hear: your text notes, the names of your last
  edits, the names of all tracks and clips, muted parts, and the names of the MIDI ports of
  your mappings. Read the notes before you send the file.
- The paths of your computer are not in it. Paths to the audio files are relative. If a note or a
  name has a path with your home folder, the user name becomes `~`.
- Plugins of other makers and their files are not in it. The window names the plugins that the
  project needs. Install them on the other computer. The synths of Sounder need nothing.
- The saved settings of a plugin of another maker are in it without a change. If they have a path of
  your computer, the window tells the name of the plugin before you write the file.
- The versions of the project, renders and exports are not in it.

A packed project can come from a person that you do not know. Sounder takes only the project file and the audio
files of the project out of it, runs nothing and writes only into the new folder. It refuses a file with unsafe
names or links, with more than 10 000 files, or with unpacked files that are much larger than the ZIP
file (1 GB and 20 times its size). If the file is damaged or a part is missing, a message tells it and no folder stays.

The opened project is a new project with its own [versions](#11-projects-and-export): your project and
the project of the other person do not mix in the archive.

File names:

- A name that Sounder makes from a name in the project (exports, voices of a SysEx
  file, copies of "Collect", templates) is correct on Linux, macOS and Windows: `/ \ : * ? " < > |` become
  `_` or `-`, and a name that Windows keeps for a device gets a `_` (`CON` becomes `CON_`).
- On Windows, a save or an export with such a name in the path gives a message. Files
  with these names still open on Linux and macOS.

Versions:

Sounder keeps versions of all your projects in one archive: the folder `archive` in the data
folder. The archive is not next to the project, so it stays when you delete or move the project
folder. A version has the project only, not the audio files.

Sounder writes a version:

- when you save, and when you open a project (the state before your work),
- when you close Sounder, start a new project or open another one. After "Do not save", the
  version has the mark "Close, not saved",
- after each 15 minutes of work with changes,
- before "Replace the arrangement", before you delete tracks (one version for a series of deletes)
  and before the first change of an agent task,
- before the first save of a file from an older Sounder: the file as it was,
- when you delete the autosave after a crash,
- when you ask for it: type a name and click "Keep a version now".

If nothing changed since the last version, Sounder writes no new one. An export from the command line
writes no versions. The console and the MCP server write them as the window does.

File → "Versions…" shows the list, the newest first:

- "This project" shows the versions of the open project. The project keeps its versions when you
  rename, move or copy its file, or save it under a new name. "All projects" shows all versions.
- Click a version: Sounder reads it and tells if it is good and which of its audio files are missing.
- "Open as copy" opens the version as a project without a file: a save asks for a place. The
  project file and the versions do not change.
- "Set the name" gives the version a name. "Delete…" removes it, after a question.
- The last row shows the size of the archive and its limit (500 MB if you do not change it).
  "Open the folder" shows the files. "Empty…" deletes all versions of all projects, after a question.
  The next save or close writes a new version of the open project.

Sounder removes old versions by itself:

- All versions of today and of the last 24 hours stay.
- Then one version stays for each day of the last two weeks, and all versions with the mark "not saved".
- Then one version stays for each week.
- Over the size limit, the oldest versions go away first.
- A version with a name stays until you delete it. The newest version of each project stays too.

If something goes wrong:

- Sounder reads each version back after the write and compares it. If a version cannot be written (a
  full disk, a folder without write access), a message tells it one time. The save of the
  project itself is done.
- If a project or an autosave does not open, a window offers the newest good version. Sounder does
  not change or delete the damaged file. If you save to its name, the damaged file first gets
  the name `<file>.unreadable`. An autosave that does not open gets such a name too.
- A version is a gzip file with the text of the project. Without Sounder, each program for gzip files
  gives back a project file (`.sounder`). Its audio paths are relative to the old project folder.
- Older versions of Sounder kept copies in the folder `<project>.sounder.backups` next to the project,
  and copies from before "Replace the arrangement" in the `autosave` folder of the data folder.
  The window shows them too ("older Sounder"). Sounder writes no new ones there and does not
  delete the old ones. You can delete them yourself.

Templates:

- A template is a project file in the `templates` folder of the data folder.
  "Save as template…" asks for a name and saves the project there. The
  project keeps its own file.
- "New from template" lists the templates. The new project has the tracks,
  the devices, the clips and the settings of the template, and no file: a
  save asks for a new file.
- The template with the name "Default" (the check box "Use it for each new
  project" in the window) is the start of each new project (Ctrl+N). Without
  project files on the command line, Sounder also starts with it instead of
  the demo. To stop this, delete `templates/Default.sounder` in the data
  folder.

Export:

![The window Export](images/features-export.png)
*The export window with its settings.*

- The export renders offline, through its own engine, faster than real time
  (about 20 times for the demo). It does not use the audio device and does
  not stop the playback.
- The export uses one thread for each processor core. The export window, the
  notice and `--export` show the thread count, for example "4 threads". The
  mix renders its tracks on all threads. Stems and session clips render one
  file on each thread at a time. The files are the same with any thread
  count.
- File type: WAV, FLAC (lossless compression) or MP3 (lossy compression). The
  file dialog gives the extension.
- Formats: 16-bit, 24-bit and 32-bit float. FLAC has only 16-bit and 24-bit.
  Integer formats clip at full scale.
- Dither: "TPDF dither" adds low noise (one step of the last bit) before the
  rounding to 16 or 24 bits. Use it for the last export of a mix to 16 bits.
  The dither is the same in each export of the same project.
- Range: the arrangement (from bar 1 to the end of the last clip), the loop
  range, or bars ("Bars 5 to 8" renders from the start of bar 5 to the end of
  bar 8). The tail continues after the range, for the end of the reverb and
  the delay. At the range end, the clips stop. Clip slots do not play.
- A range sounds like this part of the full song: a note that started before the
  range plays on, and the reverbs and delays have the sound from before the range.
  For this, the export plays the song from 4 seconds before the range, or from the
  start of the longest note that sounds there, and does not write this part. This
  takes the time of a longer export. The file still has only the range and its tail.
- A sound without an end, for example a reverb with Freeze, still plays at the end of
  the tail. Then the last second of the tail fades out (the second half of a tail
  shorter than 2 seconds). A tail that is silent at its end does not change. An
  export with a tail of 0 has no fade: use it for loops.
- Files:
  - The mix: one file.
  - Stems: one file for each track, `<name>-<NN>-<track>.wav` next to the mix
    file. A stem has its track only, with its effects, its sends and the
    return tracks that it feeds. The master volume and pan apply. The master
    effects and the limiter do not apply. Thus the stems add up to the mix if
    the master has no effects and the limiter does not reduce the level.
  - Session clips: one file for each clip of the Session view,
    `<name>-<track>-S<scene>-<clip>.wav`. The clip plays one time from its
    start on its track, with the effects, the sends and the return tracks of
    the track, as a stem. The file has the length of the clip plus the tail.
    The range is not used. The clip envelopes and the follow actions do not
    apply.
- The export loads all audio into memory, also files that stream from disk.
  A FLAC file stays in memory until the end of the export: about 4 bytes for
  each sample (2 MB for one minute of stereo at 48 kHz).
- MP3: the window shows "Bit rate", "Sample rate", "Title", "Artist" and
  "Album" in place of "Format" and "Dither".
  - Bit rate: 128, 192, 256 or 320 kbps with a constant bit rate (CBR), or V0
    (about 245 kbps) and V2 (about 190 kbps) with a variable bit rate (VBR).
    320 is the default and gives the best quality.
  - Sample rate: 44.1 kHz (the default) or 48 kHz. The export renders at this
    rate, also when the audio device runs at another rate.
  - Tags (ID3v2.3): the title (empty gives the project name), the artist, the
    album, the tempo of the project (BPM) and the key of the project scale (for
    example `Am`). Empty values give no tag. Stems and session clips get their
    file name as the title.
  - The file has joint stereo and a LAME/Xing header with the encoder delay
    and the padding. Players that read this header (foobar2000, mpv, VLC,
    browsers and Sounder) play the file with the exact length of the range,
    without a gap at the start or the end.
  - MP3 takes the float samples: it needs no dither. The decoded MP3 has peaks
    above the peaks of the WAV: about 0.5 dB at 320 kbps, more at low bit
    rates. A mix with a true peak of -1.3 dBTP gives -0.8 dBTP at 320 kbps
    and a little clipping at 128 kbps. For 128 kbps, set the limiter ceiling
    to -2 dBTP or lower.
  - The export decodes the MP3 and measures it. The message gives the
    loudness and the true peak of the decoded MP3 and the true peak before
    the encoder. When the encoder puts the true peak over -1 dBTP and over
    the true peak of the mix, the message gives a warning with a margin.
  - The margin (0 to 6 dB, in the export window, `margin=` in the console,
    `--mp3-margin` on the command line) sends the mix lower into the
    encoder. The true peak and the loudness of the MP3 go down by about the
    margin. WAV and FLAC files do not change.
- Loudness target ("Loudness: Target" in the export window, `lufs=-9 tp=-1`
  in the console, `--lufs -9 --true-peak -1` on the command line): the export
  brings the mix to this loudness.
  - Sounder renders the mix, measures it, and writes the file with one constant
    gain. No limiter and no other effect works on the mix. The dither comes
    after the gain.
  - The target is -36 to -3 LUFS. The true peak limit is -12 to 0 dBTP (the
    default is -1). If both are not possible, the true peak limit wins. The
    message then tells how many dB are missing. To get louder, put a clipper
    or a limiter on the master.
  - WAV, FLAC and MP3 have the target. For an MP3 the limit is for the decoded
    file: Sounder measures it and encodes again with less gain if necessary.
    The margin has no effect then.
  - Stems get the gain of the mix, so they still add up to the mix. A single
    stem can go over 0 dBFS: the message gives a warning, and 32-bit float WAV
    files keep the peaks.
  - Session clips have no target. A silent mix, or a mix under 0.4 seconds,
    gets no gain.
  - During the export, a temporary file next to the export keeps the render (8
    bytes for each frame, about 23 MB for each minute at 48 kHz).
- Loudness: at the end of a mix export, the message and the export window give
  the integrated loudness (LUFS) and the true peak (dBTP) of the file.
  Streaming services play at about -14 LUFS. Keep the true peak under -1
  dBTP: lossy encoders can clip above it. The value is orange above -1 dBTP.
- The file: the export window shows "File: <name>" with the name of the
  project in the project folder (a project without a file: the recordings
  folder, `Sounder/Recordings` in the home folder). "Export" writes it at
  once. A file that exists stays: the new file gets a number, for example
  `song 2.wav`. "Choose a file…" opens the file dialog for another folder or
  name. After the export, "Last export: <name>" and "Show in folder" (it opens
  the file manager) show in the window.
- MIDI: "MIDI file…" in the export window writes the MIDI clips of the
  arrangement as one standard MIDI file (type 1): one track with the tempo map
  and the time signatures, then one track for each MIDI track. Loops repeat as
  they play. Audio tracks and session clips are not in the file.

## 12. Settings

Click "Settings" in the status bar (or press Ctrl+,) to open the Settings
window. Its settings are in seven tabs. Each change applies at once: it changes
the running program and writes the settings file. A number field applies when its
drag ends, the cache folder when you leave its field. "Defaults" sets the default
settings of the open tab. The other tabs keep their settings. On the tab "Plugins",
it removes your plugin folders from the lists.

Tab "Audio":

| Setting                  | Function                                                       |
|--------------------------|----------------------------------------------------------------|
| Output device            | The audio output. "System default" follows the default device of the system. |
| Block size               | The number of frames for each audio callback. A small block gives less latency and more CPU load. |
| Sample rate              | The output sample rate. A rate that the device does not support gives the default rate. |
| Input device (recording) | The audio input for the arrangement recording.                 |
| Worker threads           | The threads that process the tracks with the audio thread. 0 processes all tracks on the audio thread. The default is the number of physical cores less one. Each worker keeps to its own core. Sounder uses the workers only while the project needs more than half of each block, so a light project costs one core at most. |
| Real-time priority       | On (default): Sounder asks the system for real-time priority for the audio thread and the worker threads. |
| Stream from disk above   | Audio files longer than this stream from disk.                 |
| Cue output               | The browser preview plays on the outputs 3 and 4 (headphones), not in the master. The field is the cue volume in dB. The output device needs 4 or more channels: with 2 channels the preview stays in the master. The master strip of the Mixer view shows "Cue" with the volume while the cue output is on. |
| Browser preview          | "Preview at equal loudness" (on by default): all browser previews have the same loudness (see [Browser](#browser)). Off: each file plays with its own level. |
| Show the listening time after | After this time with sound and without a break of 5 minutes, the time shows next to "Dim": off, 45, 60 (default) or 90 minutes (see [Monitor](#monitor-dim-mono-and-ref)). |

Tab "MIDI":

| Setting                  | Function                                                       |
|--------------------------|----------------------------------------------------------------|
| MIDI inputs, MIDI outputs | The MIDI ports, the devices first. The MIDI window can also change them. The light of an input is on when MIDI comes in. |
| Connect a new MIDI device by itself | On (default): a keyboard plays when you plug it in. See [Connect a MIDI keyboard](#connect-a-midi-keyboard). |
| Follow the clock of      | The MIDI input with the external clock.                        |
| Controllers              | The control surfaces with their protocol and ports. |

Tab "Plugins": the VST3 folders, the CLAP folders and the plugin scan. See
[Plugin folders](#plugin-folders).

Tab "Appearance":

![The tab Appearance of the settings](images/guide-settings-appearance.png)
*The tab "Appearance" with the three themes.*

| Setting                  | Function                                                       |
|--------------------------|----------------------------------------------------------------|
| Theme                    | A click on a picture selects Dark, Light or High contrast (black background, white text, 1.5-point lines). |
| Accent color             | The color of the selections, the lines of the displays and the links: Blue (default), Teal, Green, Amber, Pink or Violet. Each color has a contrast of 4.5:1 in the three themes. |
| Moving lines             | The lines between the parts of the window move with the music: "Off", "Pulse" (default), "Breathing" or "Strobe", with a preview. See [Moving lines](#moving-lines). |
| Synth panels             | "Own look of each synth" (default): each synth has its colors and its knobs. The menu of a synth gives it the colors and the knobs of another synth. The controls keep their places. "The look of the window": all synth panels have the background and the accent color of the window. |
| Interface size           | The size of all controls and texts, 80 to 200 % in steps of 10 %. The keys are Ctrl+Alt+=, Ctrl+Alt+- and Ctrl+Alt+0 (100 %). |
| Text                     | "Larger text": all texts are 1.5 points larger. |
| Play frame rate          | The frames per second of the window while the transport plays: 60, 30 (default) or 20. A lower rate uses less CPU, and the play head and the meters move less smoothly. While the transport stops and nothing moves, the window draws one frame every 2 seconds. A note, a meter over the silence, a recording, a MIDI controller or an agent call shows at once. |
| Frame times              | "Show the frame rate in the info view" (default: off): the frames per second of the window and the time of one frame. |

#### Moving lines

While the music plays, the thin lines between the parts of the window change
their color with the beat. The borders of the panels, the lines in the bars, the
view tabs and the edges of the mixer strips move. Texts, knobs, meters, clips,
the grid of the timeline, frames of selections, menus, windows and the devices
stand still.

| Setting   | Function |
|-----------|----------|
| Off       | The lines keep the color of the theme. |
| Pulse     | The lines are bright on the beat, then the light falls. The first beat of a bar is the strongest. This is the default, with a low strength. |
| Breathing | A slow wave. It is the brightest at the start of a bar. |
| Strobe    | Short flashes on the beat. The first time, Sounder shows a warning. |
| Strength  | How far the color goes at the brightest moment, 10 to 100 % (default: 40 %). |
| Speed     | "Pulse" and "Strobe": "1/2 bar", "Beat" (default) or "1/2 beat". A bar with an odd number of beats has no half: "1/2 bar" then gives one light in each bar. "Breathing": "1 bar" or "2 bars" for one wave. |
| Color     | "Accent color", or "New color in each bar". |
| Loudness  | "Follow the loudness" (default: off): the level of the master sets the strength. A quiet part has a weak light. |

- The small picture under the modes shows the light at 120 BPM without music.
- The light follows what you hear: the grid of the Session or the arrangement,
  tempo changes, time signatures and the count-in, with the latency of the audio
  output. In 6/8, 9/8 and 12/8 a beat has three eighths.
- At the stop, the lines go back to the color of the theme in 0.3 seconds.
- During many quick jumps in the ruler, the lines stand still.

**Warning: flashing light can cause seizures in some people.** "Pulse" and
"Strobe" make 3 flashes in one second at most. At a fast tempo they leave out
beats. Use "Off" or "Breathing" if you or a person near you is sensitive to
flashing light.

Tab "Folders":

| Setting                  | Function                                                       |
|--------------------------|----------------------------------------------------------------|
| Browser folders          | Your folders with samples, kits and presets. The browser shows each folder as a section. "Add" (type the path) or "Choose…" adds a folder, "✕" removes it. |
| Cache folder             | The folder for cache files. Empty: a folder in the system temporary folder. Sounder uses a new folder at the next start. |

Tab "Agents":

| Setting                  | Function                                                       |
|--------------------------|----------------------------------------------------------------|
| Agents                   | "Allow MCP connections" starts the server for AI agents, with the port and the token. "Allow the browser folders" lets agents use the browser folders too. The change applies at once (see [Use Sounder with an AI agent](#17-use-sounder-with-an-ai-agent)). |

Tab "General":

| Setting                  | Function                                                       |
|--------------------------|----------------------------------------------------------------|
| At start                 | The project that opens when the command line has no files: "Last project" (the default), "Default template", "Demo" or "Empty". Without a last project, the default template opens. Without a default template, the demo opens. A toast names the last project when it opens. |
| Warp new loops           | An imported loop gets warp with its tempo and follows the project tempo. |
| Bottom area              | "Devices and clip side by side": in a window wider than 1600 points, the clip editor and the devices show at the same time. |
| Space starts at          | "Play position" (default): Space is a pause, and the song continues from the last stop or your click. "Start marker ▶": a stop does not move the mark in the ruler, and Space plays the same part again. See [Start marker](#start-marker). |
| Clip editor              | "Open the clip after a slot recording" and "Play steps on click" (a click that sets a step in the step view plays the pad, but not while the song plays). |
| Browser                  | "Mark the heard sounds" (on by default): a "✓" at each row of the browser that you heard in this run. |
| Notes                    | "Show the last work in Notes" (on by default): the window "Notes" (F3) shows the last 5 edits before the last save. |
| Mouse wheel              | "The mouse wheel turns knobs" (on by default): the wheel turns the knob, the slider or the handle of a graph under the pointer. Off: the wheel only scrolls. |
| Knobs                    | "Marks hold a knob" (on by default): a drag stops for a short way at the default value and at useful values. See [Steps and marks of the knobs](#steps-and-marks-of-the-knobs). |
| New versions             | "Check for a new version at the start" (off until you answer the question of the first start): at most one request to GitHub each day. See [Check for a new version](#check-for-a-new-version). |

- A change of the output device, the block size, the sample rate or the
  worker threads starts the audio output again. The transport continues at
  the same position.
- The settings file is `$XDG_CONFIG_HOME/sounder/settings.ron` (default
  `~/.config/sounder/settings.ron`) on Linux,
  `~/Library/Application Support/Sounder/settings.ron` on macOS and
  `%APPDATA%\Sounder\settings.ron` on Windows. It is RON text.
- The settings file also keeps the size, the position and the state of the
  main window and of the browser window (`window`, `browser_window_state`).
  Delete these lines to open the window maximized again.
- The view of each project comes back when you open it again: the zoom and the
  scroll position of the Arrangement, the view tab, the selected track, and the tab
  and the states of the detail area. Sounder saves the view when you open another
  project, save with a new name or close the window. It is not in the project file:
  the file is `project_views.ron` in `$XDG_STATE_HOME/sounder` (default
  `~/.local/state/sounder`) on Linux and in the data folder on macOS and Windows.
  It keeps the last 100 projects. A project that you moved to another folder, a
  new project and the demo open with "Fit". You can delete the file.
- A command line flag changes a setting for one start only (see
  [Console mode and command line](#14-console-mode-and-command-line)).

Worker threads:

- With worker threads, the tracks process at the same time on several
  processor cores. The output is the same as with one thread, to the bit.
- More threads help with many tracks on a quiet system. A measurement with
  32 tracks (each with an EQ, a compressor and a reverb) gave 0.6 ms instead
  of 2.0 ms for a block of 512 frames.
- On a busy system, other programs can stop a worker thread for a short
  time. Then the audio thread waits, and the output can have gaps
  (underruns). Then try a smaller number. "Use N" sets the suggested number
  for your processor, which is also the default.
- A track with a CLAP plugin always processes on the audio thread.
- If the sound server stops the output without an error, Sounder opens the output again
  after about one second. The playback goes on at the same position.

Real-time priority:

- With real-time priority, other programs cannot stop the audio thread and
  the worker threads. This gives fewer gaps on a busy system.
- On Linux, Sounder asks the system directly. If the system refuses (a normal user on
  most Linux systems), Sounder asks RTKit, the real-time service of the
  desktop. If both refuse, the threads keep their normal priority and the
  log shows one warning.
- On Windows, the threads go into the class "Pro Audio" of the system.
- On macOS, the system always gives the audio thread real-time priority. The setting changes
  only the worker threads.
- On Linux, a real-time thread must pause regularly. If a thread runs longer than
  0.1 s without a pause, Sounder gives all threads their normal priority
  back and the log shows a warning. Example: an output device that never
  waits, like `alsa:null`, or a hang in a plugin in the Sounder process.
- The console command `info` shows the state, for example
  `Real-time: on (audio thread: yes, workers: 3 of 3)`.
- A change of the setting reaches the audio thread at the next start of the audio output.

### CPU load

- The status bar shows the engine load of the last half second, for
  example "CPU 8 % · workers 3 × 12 %". The first number is the audio
  thread: its processing time as a part of the audio time. At 100 %, the
  output has gaps. The second part is the number of worker threads and the
  mean load of one worker, or "workers idle" while the audio thread does the
  work alone. Hold the pointer on the text to see the peak.
- **The warning at the top right.** From a peak of 80 % it shows "CPU 85 %" in
  orange. When the mean of 0.5 s is 100 % or more, or after 3 underruns in 2 s,
  it shows "Overloaded 126 % · Fix…" in red. A warning stays for 2 s after its
  cause. The CPU text of the status bar has the same color.
- **"Fix…"** (a click on the warning or on "Underruns" in the status bar) shows
  what helps:
  - the three tracks that use the most CPU, each with "Freeze" (MIDI tracks),
  - "Use N worker threads": the suggested number for your processor,
  - "Larger block size": the next size. If the device does not take it, the
    driver chooses the size and a message tells it,
  - "Stop all sound": the song, the held notes, the tails and the preview stop
    at once, and the audio output starts again,
  - in a debug build, the advice to use a release build.
- "Underruns" is red for 2 s after each new underrun.
- An overloaded engine gets each Play, Stop and position change, in their
  order, also if it cannot take them at once.
- While the transport stops and the engine has almost no work, the text is
  "CPU idle".
- Each channel strip of a track shows the load of the track (the mean of
  0.5 s). In the Arrangement view, the header of a track shows "CPU 12 %" from
  10 %. A click on it opens a menu with "Freeze to audio". The track needs the
  default height or more.
- Each device box and the instrument box show their own load (see
  [Effects and plugins](#9-effects-and-plugins)). The instrument load
  includes the clips of the track.
- In the console, `cpu` shows the same values, and for each device its load,
  its output peak and the gain reduction.

![The window Make the song lighter](images/guide-settings-cpu.png)
*A click on "Fix…" shows the tracks with the largest load.*

## 13. Keyboard shortcuts

Open the menu **Help → Keyboard shortcuts** to see all keys and mouse gestures on one page, the cheat sheet:

- The group of the active view comes first. It has the mark "this view".
- Type words into the search field to find a function, a key or a word of the details. "✕" shows all keys again.
- Point at a line to read the details.
- Move the window or change its size. The number of columns follows the width. The window can stay open while you
  work: the keys go to the program, and only the search field takes letters.

![The cheat sheet of the keyboard shortcuts](images/guide-shortcuts-sheet.png)
*The cheat sheet in the Arrangement view.*

The menu Help also opens the Help window, the user guide of your version in the browser of the system, and "What's new".
"Check for a new version" asks GitHub, and the Help window shows the answer.

Press F1 (or click "Help" in the status bar) to see the keys with longer texts.
The Help window opens at the right half of the window. It has a tab for each part of the window (Global, Session,
Arrangement, Clip editor, Device panel, Piano and others) and a tab with the
console commands. Type words into "Search" to filter the lists. Click the keys
of a global shortcut to run it. "Check now" at the top looks for a
[new version](#check-for-a-new-version). Press Ctrl+Shift+P to find any command by its
name (see [Command palette](#command-palette)).
Escape closes the floating window that opened last or that got the last click:
Keyboard shortcuts, Help, Messages, Settings, Undo history, Notes, Mappings and MIDI. After a click in
the views, Escape goes to the views again.
"Ctrl" is "Cmd" on macOS. The shortcuts do not work while a text field has
the focus. Ctrl+Shift+N also works there.

![The Help window](images/guide-help.png)
*The Help window with the groups and the search.*

| Keys           | Function                                         |
|----------------|--------------------------------------------------|
| Space          | Pause, or play from the same place or from your click. In the Session view: play the clips that played last, else the selected scene. See [What plays](#what-plays). |
| Shift+Space    | Go to the start of the section. A second press: to the start of the song. In the Session view: the same as Space. |
| Home           | Go to the start.                                 |
| Ctrl+R         | Session view: record into the selected cell. Other views: start or stop the arrangement recording. |
| Ctrl+Shift+A   | Turn the automation recording on or off.         |
| Ctrl+Alt+A     | Add automation to the selected track, return track or master. |
| Ctrl+Shift+P   | Open the command palette: find and run any command. |
| Ctrl+M         | Turn the metronome on or off.                    |
| Ctrl+L         | Turn the loop on or off.                         |
| Ctrl+Shift+D   | Hide or show the detail area (the devices or the clip editor). |
| Ctrl+Shift+L   | Loop this: the time selection or the selected clips of the Arrangement view, or the length of the selected slot clip in the Session view. |
| Tab            | Show the next main view: Session, Arrangement, Mixer (the clip editor with the keys: the next note). |
| Shift+Tab      | Switch the tab of the detail area: devices or clip (the clip editor with the keys: the previous note). |
| Ctrl+Tab, Ctrl+Shift+Tab | Go to the next or the previous view tab. |
| Ctrl+1 to Ctrl+8 | Go to the view tab with this number. At the start, Ctrl+1 to Ctrl+3 show the Session view, the Arrangement view and the Mixer. |
| Ctrl+9         | Go to the last view tab.                         |
| Ctrl+W         | Close the active view tab (a clip, device or agent tab). |
| Alt+4, Alt+5   | Show the clip editor, the devices in the detail area. |
| Ctrl+Shift+K   | Turn the computer keyboard piano on or off.      |
| Ctrl+Z         | Undo.                                            |
| Ctrl+Shift+Z, Ctrl+Y | Redo.                                      |
| Ctrl+N, Ctrl+O | New project, open a project.                     |
| Ctrl+S, Ctrl+Shift+S | Save, save as.                             |
| Ctrl+I         | Load audio files into new tracks.                |
| Ctrl+Shift+R   | Export the mix or the stems.                     |
| Ctrl+Alt+I     | Add an instrument after the selected track, in the same group. |
| Ctrl+T         | Add an audio track after the selected track, in the same group. |
| Ctrl+Shift+T   | Add the default MIDI track after the selected track, in the same group. |
| Ctrl+Shift+B   | Add a return track.                              |
| Ctrl+Shift+I   | Add a scene.                                     |
| Ctrl+.         | Stop all session clips.                          |
| Ctrl+Alt+B     | Show or hide the browser.                        |
| Ctrl+F         | Search in the browser.                           |
| Ctrl+B         | Back to the Arrangement: the session clips stop and the song plays. |
| Ctrl+= (or Ctrl++), Ctrl+- | Zoom in, zoom out on the timeline.   |
| Ctrl+Alt+=, Ctrl+Alt+- | Larger, smaller interface (all controls and texts). |
| Ctrl+Alt+0     | Interface size 100 %.                            |
| F11            | Full screen on or off.                           |
| Ctrl+,         | Open the Settings window.                        |
| F1             | Open the Help window with the keys and the console commands. |
| Ctrl+0, Ctrl+Shift+0 | Zoom to the full arrangement, zoom to the time selection or the selected clips. |
| Ctrl+Shift+C   | Capture MIDI: make clips of the notes that you played. |
| Ctrl+K         | Add a locator at the play position.              |
| Ctrl+Right, Ctrl+Left | Go to the next locator, to the previous locator. |
| Ctrl+Shift+Right, Ctrl+Shift+Left | Arrangement view: select the next or the previous clip of the track. |
| F4             | Run the last command again for the selected clip, track or device (see [Again](#again)). |
| Shift+F4       | Select the next clip or track and run the last command there. |
| Ctrl+Shift+M   | Open the window of the MIDI connections and key mappings. |
| Ctrl+H         | Open the undo history.                           |
| Ctrl+Shift+G   | Show or hide the agent panel.                    |
| F2             | Show or hide the info view.                      |
| Ctrl+Shift+N   | Park an idea: write a note with the place of your work (see [Notes](#notes)). |
| F3             | Open or close the window "Notes".                |
| Ctrl+Alt+Q     | Dim: the output is quieter, or not (see [Monitor](#monitor-dim-mono-and-ref)). |
| Ctrl+Alt+M     | Mono: hear the sum of left and right, or stereo. |
| Ctrl+Alt+R     | Hear the reference in place of the mix, or the mix. |
| Esc            | Stop the wait of MIDI learn or of a key mapping. |
| Delete         | Remove the selected device (see [Effects and plugins](#9-effects-and-plugins)). Else remove the selected track: in the Arrangement view only when no clip, time range, section or automation point is selected, in the Session view only when no slot is selected. |
| Ctrl+D, Ctrl+C, Ctrl+V | With a selected device: duplicate, copy, paste the device. |
| Ctrl+G     | With a selected device: put the device into a new rack. |

Keys with a key mapping (see [Mappings](#mappings-midi-learn-and-key-map))
go to their mapping first, before these shortcuts.

The menus show the same keys at the right side of their entries (see
[Right-click menus](#right-click-menus)).

The views have more keys: see [Session view](#4-session-view), [Arrangement view](#5-arrangement-view),
[Clip editor](#7-clip-editor) and the computer keyboard in
[MIDI, instruments and recording](#8-midi-instruments-and-recording). The
computer keyboard uses letters without Ctrl, so it does not conflict with the
shortcuts.

## 14. Console mode and command line

### Command line flags

| Flag                   | Function                                                   |
|------------------------|------------------------------------------------------------|
| `--list-devices`       | Show the output devices and stop. `*` marks the default device. |
| `--device <ID>`        | Use the output device with this ID, for example `alsa:default`. |
| `--block-size <FRAMES>`| Set the block size (16 to 8192 frames). Without this flag, the settings or the driver select the size. |
| `--sample-rate <HZ>`   | Set the output sample rate. Without this flag, the settings or the device select it. |
| `--threads <N>`        | Use N worker threads for the tracks (0 to 16, 0 = only the audio thread). Without this flag, the settings give the number (default: the physical cores less one). |
| `--cache-dir <PATH>`   | Set the folder for cache files of long audio files. Without this flag, the settings give the folder (default `sounder-cache` in the system temporary folder). |
| `--stream-threshold <SECONDS>` | Audio files longer than this stream from disk. Without this flag, the settings give the value (default 60 seconds). |
| `--console`            | Use text commands in the console. Without this flag, Sounder opens a window. |
| `--mcp`                | Run an MCP server for AI agents on the standard input and output, without a window (see [Use Sounder with an AI agent](#17-use-sounder-with-an-ai-agent)). The project starts empty. |
| `--no-audio`           | With `--mcp`: open no audio output. Renders work. Playback and audio file imports do not. |
| `--allow-path <PATH>`  | With `--mcp`: agents can also use the files in this folder. Give the flag again for more folders. |
| `<FILE>...`            | Open a project file (`.sounder`) and load audio files into new tracks at the start. Without files, the window opens what "At start" in the settings selects: the last project (the default), else the default template, else the demo project. `--mcp` and `--console` do not open the last project. If a file does not exist, Sounder gives an error and stops with the exit code 1. |
| `--export <PATH>`      | Render the project (or the demo) to this WAV, FLAC or MP3 file (from the extension) and stop. Sounder opens no audio device. |
| `--format <FORMAT>`    | The sample format of the export: `16`, `24` (the default) or `32f` (32-bit float). |
| `--range <RANGE>`      | The range of the export: `all` (the arrangement, the default), `loop`, or bars such as `5-8`. |
| `--dither`             | Add TPDF dither to 16-bit and 24-bit samples. |
| `--tail <SECONDS>`     | The time after the range for the end of the reverb and the delay. The default is 2 seconds. |
| `--stems`              | Export one file for each track instead of the mix. |
| `--bitrate <RATE>`     | The bit rate of an MP3 export: `128`, `192`, `256`, `320` (the default), `v0` or `v2`. |
| `--export-rate <HZ>`   | The sample rate of the export. The default is 48000 Hz. MP3 needs 44100 or 48000. |
| `--lufs <LUFS>`        | The loudness of the export, -36 to -3 LUFS, for example `--lufs -9`: one gain for the full file. |
| `--true-peak <DBTP>`   | The limit of the true peak for `--lufs`, -12 to 0 dBTP (the default is -1). It wins over the loudness. |
| `--mp3-margin <DB>`    | The margin of an MP3 export, 0 to 6 dB (the default is 0): the mix goes this much lower into the encoder, so the true peak of the MP3 stays under the limiter ceiling. |
| `--no-demo`            | Start without the last project and without the demo project. The default template opens if it exists, else the project is empty. |
| `--record-dir <PATH>`  | Set the folder for audio recordings. The default is `Sounder/Recordings` in the home folder. |
| `--input-device <ID>`  | Use this input device for audio recordings. Without this flag, Sounder uses the default input device. |

The flags change the settings for one start only. They do not change the
settings file (see [Settings](#12-settings)).

Example:

```sh
./sounder --list-devices
./sounder --device alsa:default --block-size 128 --threads 3
```

### Console commands

Audio edits, takes and recording settings: `warpmode`, `markers`, `marker`,
`detecttempo`, `transients`, `clipgain`, `transpose`, `reverse`, `fades`,
`seamfade`, `clipxfade`, `consolidate`, `slice`, `drums2midi`, `takes`,
`comp`, `deltake`, `countin`, `punch`, `extin`. Type `help` for the arguments.


Start Sounder with `--console` to use text commands instead of the window.

When Sounder starts, the transport is stopped at bar 1. The metronome is on.
The test tone is off. Type these commands in the console.

Example: the answers of the console to the commands `tempo 128`, `pos`, `scenes`, `undo` and
`quit`, with the demo project:

```text
Type `help` to see the commands.
Position:  1.1.000 (stopped)
Tempo:     128 BPM, 4/4
Loop:      1.1.000 to 20.1.000 (on)
Metronome: off
Selected scene: 1. Playing: none. Queued: none.
1   Intro             bars 4 auto   tempo -         sig -     follow -
2   Groove            bars 4 auto   tempo -         sig -     follow -
3   Full              bars 4 auto   tempo -         sig -     follow -
Undo: Tempo.
The project has unsaved changes. Type `save`, or `quit` again to stop without a save.
```

Transport:

| Command             | Function                                                   |
|---------------------|------------------------------------------------------------|
| `play`              | Start to play from the current position.                   |
| `stop`              | Stop. Type `stop` again to go to the start (bar 1).        |
| `goto <BAR>`        | Go to the start of a bar, for example `goto 5`.            |
| `pos`               | Show the position (bar.beat.tick), the tempo and the loop. |
| `tempo <BPM>`       | Set the tempo (20 to 999 BPM). The default is 120 BPM.     |
| `sig <N>/<D>`       | Set the time signature, for example `sig 6/8`.             |
| `loop <BAR> <BARS>` | Set the loop start and length in bars. This turns the loop on. |
| `loop on`, `loop off` | Turn the loop on or off.                                 |
| `metro on`, `metro off` | Turn the metronome on or off.                          |

Tracks:

| Command                   | Function                                                  |
|---------------------------|-----------------------------------------------------------|
| `load <PATH>`             | Load an audio file into a new track. The clip starts at bar 1. The path can have spaces. |
| `tracks`                  | Show the tracks: number, kind, arm state and number of clips. |
| `audiotrack [after <TRACK>]` | Add an empty audio track at the end, or after a track in its group. |
| `duptrack <TRACK>`        | Put a copy of a track with its clips and devices after it. The answer has its name, for example "Bass 2". |
| `grouptracks <TRACK>...`  | Put tracks into a new group track. |
| `ungroup <GROUP>`         | Remove a group track. Its tracks go to the output of the group. |
| `fold <GROUP> on\|off`    | Hide or show the tracks of a group. |
| `output <TRACK> master\|<TRACK>` | Send the output of a track to the master or to a track. |
| `input <TRACK> off\|<TRACK> [TAP]` | Set the audio input of a track. TAP is `pre`, `post` or `mixer` (default). |
| `input <TRACK> master` | Record the master output on the armed audio track (resampling). |
| `sidechain <DEVICE> off\|<TRACK> [TAP]` | Set the side-chain of a compressor, a gate, a glue compressor or a vocoder. |
| `trackdelay <TRACK> <MS>` | Set the track delay in milliseconds. |
| `xfade <TRACK> a\|b\|off` | Put a track on a side of the crossfader. |
| `crossfader <-1..1>`      | Move the crossfader. |
| `movetrack <TRACK> <POSITION>` | Move a track to a position (1 is the first). |
| `bounce\|freeze\|flatten <TRACK>` | Render the arrangement of a track into audio. |
| `bouncerange <TRACK,…> <BARS> [inplace] [notail]` | Render bars (for example `5-8`) of tracks into audio on a muted track below. With `inplace` the audio takes the place of the clips. |
| `unfreeze <TRACK>`        | Give back the original track of a frozen track. |
| `routing`                 | Show the routing of all tracks. |
| `rename <TRACK> <NAME>`   | Give a track a new name.                                  |
| `remove <TRACK>`          | Remove a track.                                           |

Timeline. `<CLIP>` is a clip ID like `c3` (`clips` shows them). `<POS>` is
`BAR`, `BAR.BEAT` or `BAR.BEAT.TICK`, for example `5` or `5.3`:

| Command                        | Function                                                 |
|--------------------------------|----------------------------------------------------------|
| `clips`                        | Show the timeline clips: ID, track, start, end, length and content. |
| `addclip <TRACK> <POS> <PATH>` | Load an audio file into a new clip on a track. The path can have spaces. |
| `move <CLIP> <POS> [TRACK]`    | Move a clip, also to another track.                      |
| `trim <CLIP> start\|end <POS>` | Move the start or the end of a clip.                     |
| `split <CLIP> <POS>`           | Split a clip in two.                                     |
| `dup <CLIP>`                   | Put a copy of a clip directly after it.                  |
| `copy <CLIP>`, `paste <TRACK> <POS>` | Copy a clip, and put the copy on a track.          |
| `delete <CLIP>`                | Remove a clip.                                           |
| `cliploop <CLIP> <BARS>`, `cliploop <CLIP> off` | Repeat the clip content for a number of bars, or play it one time. |
| `warp <CLIP> <BPM>`, `warp <CLIP> off` | Make an audio clip follow the tempo (BPM is the original tempo of the file), or not. |
| `undo`, `redo`                 | Undo the last edit, or do it again.                      |
| `loc [<POSITION> [NAME]]`, `locdel <N>`, `locname <N> <NAME>` | List, add, remove or rename locators. |
| `jump <N>\|next\|prev`        | Go to a locator.                                         |
| `tempopoint <POSITION> <BPM> [ramp]`, `tempodel <N>` | Add or remove a tempo point.     |
| `sigchange <POSITION> <N>/<D>`, `sigdel <N>` | Add or remove a time signature change.  |
| `tempomap`                     | Show the tempo points and the time signature changes.    |
| `capturemidi`                  | Make clips of the notes that you played with no recording. |
| `grooves`, `groove add\|del\|extract\|commit\|live …` | Show and edit the groove pool, commit a groove into a clip, set the live groove of a clip. |
| `curve <OWNER> <TARGET> <POINT> <CURVE>` | Bend the segment after an automation point (-0.95 to 0.95). |
| `dupclips`, `delclips`, `moveclips <BEATS> <ROWS>` with clips | Edit more than one clip. |
| `rec on`, `rec off`            | Start or stop the arrangement recording.                 |

Session. `<SCENE>` is a scene number from 1:

| Command                          | Function                                                    |
|----------------------------------|-------------------------------------------------------------|
| `session`                        | Show the clip slots: `>` plays, `*` is queued, `x` stops at the next grid step, `.` is stopped, `-` is empty. A `>` before a scene number marks the selected scene. |
| `launch <TRACK> <SCENE>`         | Press a clip slot. The launch mode of the slot gives the effect. |
| `release <TRACK> <SCENE>`        | Release a clip slot (stops gate and repeat slots).          |
| `scene [SCENE]`                  | Launch all clips of a scene, or of the selected scene.      |
| `selscene <SCENE>\|up\|down`     | Select a scene, or the scene above or below.                |
| `stopclip <TRACK>`, `stopclip all` | Stop the session clip of a track or of all tracks.        |
| `arrangement`                    | Stop all session clips and play the arrangement again.      |
| `quant <Q>`                      | Set the launch grid: `none`, `1/16`, `1/8`, `1/4`, `1`, `2` or `4` (bars). |
| `addscene [NAME]`                | Add a scene at the bottom.                                  |
| `insertscene <SCENE>`            | Insert an empty scene at a position.                        |
| `dupscene <SCENE>`               | Put a copy of a scene and its clips below it.               |
| `movescene <SCENE> <TO>`         | Move a scene and its clips to a position.                   |
| `removescene <SCENE>`            | Remove a scene and its clips.                               |
| `renamescene <SCENE> <NAME>`     | Give a scene a new name.                                    |
| `capture`                        | Make a new scene below the selected scene from the clips that play. |
| `scenes`                         | Show the scene settings and the clip launch settings.       |
| `scenelength <SCENE> <BARS>\|auto` | The length of a scene (1 to 128 bars): new clips and recordings get it. `auto`: its longest clip. |
| `scenerepeats <SCENE> <TIMES>`   | How many times a scene plays in order and in the song (1 to 32). |
| `playlines [SCENE]\|off`         | Play the scenes in order from a scene, or on from the scene that plays. `off`: end the order, the scene goes on in a loop. |
| `tosong all\|<SCENE> [end\|replace [nocopy]\|<BAR>]` | Copy all scenes or one scene into the arrangement: at the end (the default), at a bar, or in place of the arrangement. `replace` first keeps a version of the project and shows its time (`versions`). `nocopy`: replace without this copy. |
| `sectiontoscene <SECTION>`       | Make a scene from a section of the song (1 is the first section). |
| `scenetempo <SCENE> <BPM>\|off`  | The tempo that a launch of the scene sets.                  |
| `samplewarp <TRACK> on\|off\|<BPM>` | The first sample of a sampler follows the project tempo (on: its tempo from the name, the beat or the length). |
| `cue on\|off\|<DB>`              | The browser preview plays on the outputs 3 and 4 with a volume in dB. |
| `dim on\|off\|<DB>`              | Make the output quieter, or set how much (1 to 40 dB). The meters and an export do not change. |
| `mono on\|off`                  | Hear the sum of left and right on both sides. |
| `ref <FILE>`                     | Choose a reference: a WAV, FLAC or MP3 file of at most 12 minutes. |
| `ref on\|off`                   | Hear the reference in place of the mix, at the loudness of the mix. |
| `scenesig <SCENE> <N/D>\|off`    | The time signature that a launch of the scene sets.         |
| `scenefollow <SCENE> <A> [B] [CHANCE%] [TIME]\|off` | The follow action of a scene. `A` and `B`: `none`, `stop`, `again`, `previous`, `next`, `first`, `last`, `any`, `other`. `CHANCE%`: the chance of A, for example `75%` (default 100 %). `TIME`: bars (default 1, for example `0.25` or `2`) or `linked`. |
| `slotfollow <TRACK> <SCENE> <A> [B] [CHANCE%] [TIME]\|off` | The follow action of a slot clip. `linked` is the clip length. |
| `slotgrid <TRACK> <SCENE> <Q>\|global` | The launch grid of a slot clip.                       |
| `slotlegato <TRACK> <SCENE> on\|off` | Legato for a slot clip.                                 |
| `slotvelocity <TRACK> <SCENE> <PERCENT>` | How much the launch velocity sets the clip volume.   |
| `copyslot <TRACK> <SCENE>`, `pasteslot <TRACK> <SCENE>` | Copy a slot clip, put it into a slot.    |
| `dupslot <TRACK> <SCENE>`        | Put a copy of a slot clip into the next free slot under it. |
| `moveslot <TRACK> <SCENE> <TRACK> <SCENE> [copy]` | Move (or copy) a clip to another slot.          |
| `learnscene <SCENE>\|selected\|up\|down` | Connect the next MIDI button to a scene launch or the scene selection. |
| `loadslot <TRACK> <SCENE> <PATH>` | Load an audio file into a clip slot. It fills its line. The path can have spaces. |
| `slotmode <TRACK> <SCENE> <MODE>` | Set the launch mode: `trigger`, `gate`, `toggle` or `repeat`. |
| `slotloop <TRACK> <SCENE> on\|off\|fill\|free\|<N>` | `on`: repeat the slot clip (an audio clip fills its line). `off`: play it one time. `fill`: to the line end. `free`: with its own length, until a stop. `<N>`: this many times in each pass of the line. |

Mixer. `<CHANNEL>` is a track number (`2`), a return track (`r1`) or `master`:

| Command                          | Function                                           |
|----------------------------------|----------------------------------------------------|
| `mixer`                          | Show all channels: volume, pan, mute, solo, sends and devices. |
| `meters`                         | Show the peak, RMS and peak hold of all channels. The command resets the peak hold. |
| `gain <CHANNEL> <GAIN>`          | Set the volume (0 to 4), or in dB (`gain 2 -6db`, at most +12 dB). |
| `pan <CHANNEL> <PAN>`            | Set the pan: -1 is left, 0 is center, 1 is right.  |
| `mute <CHANNEL> on`, `off`       | Mute or unmute a channel.                          |
| `solo <CHANNEL> on`, `off`       | Solo a track or a return track.                    |
| `addreturn [NAME]`               | Add a return track.                                |
| `removereturn <RETURN>`          | Remove a return track and all sends to it.         |
| `send <TRACK> <RETURN> <GAIN> [pre\|post]` | Set a send level. The default is post-fader. `send 1 r1 0` turns the send off. |

Effects. `<DEVICE>` is a device number such as `d3`. `<KIND>` is one of
these names:

- Audio effects: `eq`, `filter`, `autofilter`, `compressor`, `glue`,
  `multiband`, `limiter`, `gate`, `clipper`, `saturator`, `overdrive`, `distortion`, `redux`, `chorus`,
  `phaser`, `autopan`, `delay`, `filterdelay`, `graindelay`, `beatrepeat`,
  `timeshaper`,
  `reverb`, `vocoder`, `utility`, `spectrum`, `tuner`.
- MIDI effects: `arp`, `chord`, `scale`, `length`, `velocity`, `random`.
- Racks: `audiorack`, `midirack`.


| Command                          | Function                                           |
|----------------------------------|----------------------------------------------------|
| `fx <CHANNEL>`                   | Show the device chain of a channel with all parameters and their numbers. |
| `addfx <CHANNEL> <KIND>`         | Add a device at the end of the chain.              |
| `rack <RACK>`                    | Show the chains, zones, devices and macro mappings of a rack. RACK is a rack device (`d5`) or a track with an instrument rack (`12`). |
| `addchain <RACK>`                | Add a chain. A chain of an instrument rack gets a synth. |
| `removechain <RACK> <CHAIN>`     | Remove a chain (from 1) with its devices.          |
| `chainfx <RACK> <CHAIN> <KIND>`  | Add a device at the end of a chain.                |
| `chaininst <TRACK> <CHAIN> synth\|classic\|patch\|sampler\|none\|<PLUGIN>` | Set the instrument of a chain of an instrument rack. PLUGIN is a plugin ID from `plugins`. |
| `chainsample <TRACK> <CHAIN> <PATH>` | Load an audio file into the sampler of a chain, or into the first empty sample that its Sounder Patch reads. |
| `chainzone <RACK> <CHAIN> keys\|vel\|sel <LOW> <HIGH>` | Set the key, velocity or selector zone of a chain (0 to 127). |
| `chainvol <RACK> <CHAIN> <DB>`   | Set the volume of a chain.                         |
| `macro <RACK> <M> <DEVICE> <N>`  | Connect macro M (1 to 8) to parameter N of a device in the rack. |
| `group <DEVICE>`                 | Put a device into a new rack at its place.         |
| `padfx <TRACK> <PAD> <KIND>`     | Add a device to the chain of a drum pad (from 1).  |
| `padmute <TRACK> <PAD> on\|off`   | Mute or unmute a drum pad (1 to 16). `mixer` shows the muted and soloed pads. |
| `padsolo <TRACK> <PAD> on\|off`   | Solo a drum pad: only the pads with a solo play.   |
| `padclear <TRACK>`               | Turn off all mutes and solos of the drum pads of a track. |
| `removefx <DEVICE>`              | Remove a device.                                   |
| `movefx <DEVICE> <POSITION>`     | Move a device to a position in its chain (from 1). |
| `movefxto <DEVICE> <CHANNEL>`    | Move a device to the end of the chain of another channel. |
| `dupfx <DEVICE>`                 | Put a copy of a device directly after it.          |
| `copyfx <DEVICE>`                | Copy a device with its values.                     |
| `pastefx <CHANNEL>`              | Add the copied device at the end of the chain of a channel. |
| `favorite <DEVICE> <N>`          | Add parameter N of a plugin device to its favorites, or remove it. |
| `bypass <DEVICE> on`, `off`      | Turn the bypass of a device on or off.             |
| `fxparam <DEVICE> <N> <VALUE>`   | Set parameter N, for example `fxparam d2 1 -24` or `fxparam d2 5 50 %`. A number is the stored value: for steps the number of the step from 0. An amount also takes a percent. |
| `learnfx <DEVICE> <N>`           | Connect the next MIDI controller to parameter N.   |
| `plugins`                        | Show the found plugins with their numbers and the files that did not load. |
| `pluginfolders`                  | Show the VST3 folders and the CLAP folders with the number of plugins and the problems. |
| `rescan`                         | Search the plugin folders again.                   |
| `addplugin <CHANNEL> <PLUGIN>`   | Add a plugin effect. PLUGIN is a number from `plugins` or a plugin ID. |
| `plugintrack <PLUGIN> [after <TRACK>]` | Add a MIDI track with a plugin instrument, at the end or after a track in its group. The keys play it. |
| `window <DEVICE>`, `window <TRACK>` | Open the window of a plugin effect or of a plugin instrument. |
| `isolate <DEVICE> on\|off`, `isolate <TRACK> on\|off` | Run a plugin in its own process, or in the Sounder process. |
| `restartplugin <DEVICE>`, `restartplugin <TRACK>` | Start a crashed plugin process again with the last state. Add `defaults` to start it with the default values and without the state. |
| `dropouts <DEVICE>`, `dropouts <TRACK>` | Show the number of late blocks (dropouts) of a plugin in its own process. |
| `presets <DEVICE>`, `presets <TRACK>` | Show the presets of an effect or of an instrument, with numbers. |
| `preset <DEVICE> <N>`, `preset <TRACK> <N>` | Load preset N of the list. |
| `savepreset <DEVICE> <NAME>`, `savepreset <TRACK> <NAME>` | Save the state of the device as your preset NAME. |
| `browse [WORDS]`                 | Show the browser entries that contain the words, with numbers. |
| `additem <N> <TRACK>`, `additem <N> new` | Put browser entry N on a track or on a new track. On a track, an instrument replaces the old one. |
| `previewitem <N>`                | Play a sample or the first sample of a kit once.  |
| `preview loudness on\|off`       | Play all previews at one loudness, or each file with its own level. |
| `stoppreview`                    | Stop the preview.                                  |
| `cand`                           | Show the candidates of the browser, with numbers.  |
| `cand add <N>`, `cand add <KEY>` | Add browser entry N, or the entry with a key (for example `sample:/kicks/a.wav`), to the candidates. |
| `cand del <C>`                   | Remove candidate C (its number in `cand`).         |
| `cand clear`                     | Remove all candidates.                             |
| `importsyx <TRACK> <FILE>` | Import a SysEx voice or a bank of 32 voices as FM6 presets. Load the first voice. |
| `exportsyx <TRACK> <FILE>` | Save the voice of the FM6 plugin of a track as a SysEx file. |

MIDI:

| Command                          | Function                                                  |
|----------------------------------|-----------------------------------------------------------|
| `miditrack synth\|classic\|patch\|sampler\|drums\|rack\|none [after <TRACK>]` | Add a MIDI track with an instrument (or none), at the end or after a track in its group. The keys (`note`, the MIDI inputs) play it. `classic` is the classic synth, `patch` a Sounder Patch. |
| `instrument <TRACK> synth\|classic\|patch\|sampler\|drums\|rack\|none` | Replace or remove the instrument of a MIDI track. |
| `patch <TRACK>\|<DEVICE> [COMMAND]` | Show or change the patch of a Sounder Patch instrument or effect: `kinds`, `add`, `remove`, `connect`, `disconnect`, `set`, `code`, `name`, `voicing`, `voices`, `knob`, `load`, `save`, `clear`, `arrange`, `panel`, `sample` (see "Sounder Patch"). |
| `convertsynth <TRACK>` | Change the classic synth of a track into the synth with the same settings. |
| `mididevices`                    | Show the MIDI input and output ports with their numbers.  |
| `midiin <N> [off]`               | Open MIDI input port N, or close it. `midiin off` closes all inputs. |
| `midiout <N> [off]`              | Open MIDI output port N, or close it. `midiout off` closes all outputs. |
| `keystrack <TRACK>`              | Let the keys (`note`, the MIDI inputs) play a MIDI track. It is not armed. |
| `arm <TRACK> on\|off`            | Arm a track for recording. More than one track can be armed. |
| `monitor <TRACK> in\|auto\|off`  | Play the input (MIDI or input channels) always, when armed (or when the keys play the track), or never. |
| `midiroute <TRACK> in all\|keyboard\|<N> [CH\|all\|mpe]` | Set the MIDI input port and channel of a track. `mpe`: an MPE controller. |
| `midiroute <TRACK> out off\|all\|<N> [CH\|mpe]` | Set the MIDI output port and channel of a track. `mpe`: a channel for each note. |
| `sendout <TRACK> on\|off`        | Send the MIDI of a track to all output ports on channel 1, or stop it. |
| `clock <N> on\|off`              | Send the MIDI clock to output port N.                     |
| `follow <N>\|off`                | Follow the MIDI clock of input port N.                    |
| `note <PITCH> [VEL]`             | Start a note on the computer keyboard input, for example `note 60 100`. |
| `noteoff <PITCH>`                | End a note on the computer keyboard input.                |
| `bend <VALUE>`                   | Send a pitch bend from −8192 to 8191.                     |
| `cc <N> <VALUE>`                 | Send controller N with a value (1: mod wheel, 64: sustain). |
| `overdub on\|off`                | Record the MIDI input of the armed tracks into the session clips that play. With no armed MIDI track, the keys track records. |
| `overdubclip <TRACK>:<SCENE>`    | Record the notes that you play into this MIDI clip only. The clip plays. The same command ends the overdub. |
| `record <TRACK> <SCENE> [BARS\|open]` | The same as `recslot`. `launch <TRACK> <SCENE>` ends the recording too. |
| `recquant <Q>`                   | Set the record quantization: `none`, `1/16`, `1/8`, `1/4`, `1`, `2` or `4`. |
| `params <TRACK>`                 | Show the instrument parameters with their numbers and ranges. |
| `param <TRACK> <N> <VALUE>`      | Set instrument parameter N, for example `param 10 4 800` (cutoff 800 Hz). It takes the same values as `fxparam`. |
| `sample <TRACK>[:<PAD>] <PATH>`  | Load a sample into the sampler of a track, or into a drum pad (1 to 16), for example `sample 11:3 snare.wav`. |
| `newclip <TRACK>:<SCENE> [BARS]` | Put an empty MIDI clip into a slot. Without BARS it has the length of its scene. |
| `captureslot <TRACK>:<SCENE>`    | Make a clip in an empty slot of the notes that you played on the track while the transport ran. |
| `recslot <TRACK>:<SCENE> [BARS\|open]` | Launch the scene and record MIDI into an empty slot, after a count-in from stop. It ends by itself after BARS, or after the length of the scene. `recslot` on the same slot ends it at the next bar. `open`: record without a length and without the scene. |
| `cancelrec <TRACK>`              | Cancel the slot recording of a track: no clip comes of it. |
| `kit <TRACK> <PATH>`             | Load a drum kit file into the drum machine of a track.    |
| `savekit <TRACK> <PATH>`         | Save the drum machine of a track as a kit file.           |
| `step <CLIP> <PAD> <STEP> [VEL]` | Set a step of a drum clip (velocity 0 clears it), for example `step 11:2 1 5`. |
| `steps <CLIP>`                   | Show the steps of a drum clip: `x` is a step, `X` an accent. |
| `noterepeat <TRACK> <GRID\|off>` | Repeat the held live notes of a track at each step of the grid (1/32 to 1/2) while the transport plays, or stop the repeat. |
| `totimeline <TRACK> <SCENE> <BAR> [TIMES]` | Copy the clip of a slot to the timeline.        |
| `learn <TRACK> <N>`, `learn off` | Connect the next MIDI controller to instrument parameter N, or stop the wait. |
| `learnbutton <BUTTON>`           | Connect the next MIDI button to a [button of the program](#buttons-of-the-program): `play`, `stop`, `playstop`, `record`, `start`, `loop`, `metro`, `tap`, `undo`, `up` or `down` (the track above or below). |
| `learned`                        | Show the MIDI learn connections.                          |

Key map and control (KEY is a key name such as `Q`, `5` or `F5`):

| Command                                   | Function                                         |
|-------------------------------------------|--------------------------------------------------|
| `mapkey <KEY> scene <SCENE>\|selected\|up\|down` | Connect a key to a scene launch or to the scene selection. |
| `mapkey <KEY> slot <TRACK> <SCENE>`       | Connect a key to the launch of a clip slot.      |
| `mapkey <KEY> mute\|solo <CHANNEL>`        | Connect a key to the mute or the solo of a channel. |
| `mapkey <KEY> fx <DEVICE> <N>`            | Connect a key to parameter N of a device: highest, then lowest value. |
| `mapkey <KEY> button <BUTTON>`            | Connect a key to a button of the program (see `learnbutton`). The window saves it in the settings. |
| `unmapkey <KEY>`                          | Remove the mappings of a key.                    |
| `keys`                                    | Show the key mappings.                           |
| `presskey <KEY>`                          | Act as if the key was pressed in the window.     |
| `tap`                                     | One tap of tap tempo.                            |
| `history`, `history <STEPS>`              | Show the undo history, or go back (`-2`) or forward (`1`) by steps. The list shows the number for each entry. |

Notes (CLIP is a timeline clip such as `c3`, or a slot `TRACK:SCENE` such as `10:2`.
POS is from the clip start: `1` is the clip start, `1.2` is its second beat):

| Command                              | Function                                         |
|--------------------------------------|--------------------------------------------------|
| `notes <CLIP>`                       | Show the notes of a MIDI clip with their numbers. |
| `addnote <CLIP> <POS> <TICKS> <PITCH> [VEL]` | Add a note. 960 ticks are one quarter note. |
| `delnote <CLIP> <N>`                 | Remove note N.                                   |
| `quantize <CLIP> <Q> [STRENGTH] [ends] [swing=S]` | Move the notes toward the grid Q. STRENGTH is 0 to 100 % (default 100). `ends` also moves the note ends. `swing=S` moves each second step later (0 to 100 %). |
| `legato <CLIP>`                  | Make each note end at the start of the next note.         |
| `humanize <CLIP> <TICKS> <VEL>`  | Move the notes and change the velocities by chance.       |
| `exportmidi <CLIP> <PATH>`       | Write the clip as a standard MIDI file.                   |
| `exportsong <PATH>`              | Write the MIDI clips of the arrangement as one MIDI file. A path in quotes is correct, as for `export`. |
| `transform <CLIP> <TOOL> [ARGS] [notes=N,N]` | Change all notes, or the notes with these numbers of `notes`. Tools: `scale <STEPS>`, `invert`, `reverse`, `stretch <FACTOR>`, `humanize <TICKS> <VEL> [LEN%]`, `strum <TICKS>`, `arp <TICKS> up\|down\|updown\|random`, `chop <PARTS>`, `join`, `ramp <FROM> <TO>`, `spread <FACTOR>`, `length <TICKS>`, `mute on\|off`, `chance <PERCENT>`, `velrange <N>`. For the drum machine: `pitchoffset <-24..24>`, `panoffset <-100..100>`, `decayoffset <-100..100>`. |
| `generate <CLIP> <KIND> [ARGS] [from=POS] [to=POS] [add]` | Fill the clip (or the range) with new notes. `euclid <STEPS> <PULSES> <ROTATION> <PITCH> <STEP>`, `chords <DEG,DEG> triad\|seventh [inv=N] [oct=N] [len=TICKS]`, `melody <STEP> <LOW> <HIGH> [rests=%] [seed=N]`, `bass <CHORD_CLIP> <STEP> [oct=N]`. `add` keeps the old notes. |
| `scale [<ROOT> <SCALE>\|off]`   | Show or set the project scale, for example `scale a minor`. |
| `midiloop <CLIP> <START> <END>`  | Set the loop of a MIDI clip, for example `midiloop 2:1 1.3 3`. |
| `cropclip <CLIP>`                | Remove the part before the loop start.                    |
| `duploop <CLIP>`                 | Copy the loop after the clip end.                         |
| `inserttime <CLIP> <POS> <TICKS>`, `deletetime …` | Insert silence, or remove time, in a MIDI clip. |

Automation (OWNER is a track such as `3`, a slot `TRACK:SCENE` or a timeline clip
`TRACK:cCLIP` (for example `3:c5`) for clip envelopes.
TARGET is `volume`, `pan`, `mute`, `send:r1`, `d3:2` (device d3, parameter 2) or `inst:4`
(instrument parameter 4). POS is on the timeline for a track, from the clip start for a slot):

| Command                              | Function                                         |
|--------------------------------------|--------------------------------------------------|
| `auto <OWNER>`                       | Show the lanes and their points.                 |
| `autopoint <OWNER> <TARGET> <POS> <VALUE>` | Add a point. A gain can be in dB (`-6db`). A device or instrument parameter takes the values of `fxparam`. The mute takes `on` or `off`. |
| `autodel <OWNER> <TARGET> <N>`       | Remove point N.                                  |
| `autoclear <OWNER> [TARGET]`         | Remove the points of one lane or of all lanes.   |
| `autorec on`, `autorec off`          | Turn the automation recording on or off.         |
| `reenable`                           | Turn on again the lanes that a manual change turned off. |

Test tone:

| Command        | Function                                                      |
|----------------|---------------------------------------------------------------|
| `freq <HZ>`    | Set the tone frequency (20 to 20000 Hz).                      |
| `vol <GAIN>`   | Set the tone volume (0 to 1), for example `vol 0.5`. `vol 0` turns the tone off. |
| `vol <DB>db`   | Set the tone volume in dB, for example `vol -12db`.           |

Project:

| Command                    | Function                                                  |
|----------------------------|-----------------------------------------------------------|
| `project`                  | Show the project file and tell if there are unsaved changes. |
| `note <TEXT>`              | Park an idea: add a text note. With numbers only (`note 60 100`), it plays a note. |
| `notes`                    | Show the text notes with their numbers, and the last work. |
| `notedone <N>`             | Set text note N to done.                                  |
| `notedel <N>`              | Remove text note N.                                       |
| `save`, `save <PATH>`      | Save the project, or save it to a new file. The path can have spaces. |
| `open <PATH>`              | Open a project file.                                      |
| `new`                      | Start a new project: from the template `Default` if it exists, else empty. |
| `templates`                | Show the project templates.                               |
| `savetrack <TRACK> <NAME>` | Save a track without its clips as a track preset. `additem` adds it from the browser list. |
| `savetemplate <NAME>`      | Save the project as a template. `Default` starts each new project. |
| `template <N>`             | Start a new project from template N.                      |
| `collect <PATH>`           | Copy all audio files into the `audio` folder next to PATH, then save to PATH. |
| `pack <PATH>`              | Write the project and all its audio files into one ZIP file. An existing file does not change: give another name. The work runs in the background. |
| `packanyway <PATH>`        | Do the same without the audio files that are missing.     |
| `unpack <PATH>`            | Make a project folder from a packed project, next to its file. The message tells the project file for `open`. |
| `export [wav\|flac\|mp3] [16\|24\|32f] [128\|192\|256\|320\|v0\|v2] [44.1k\|48k] [all\|loop\|A-B] [dither] [tail=SECONDS] [stems\|session] [title=T] [artist=A] [album=B] [margin=DB] [lufs=LUFS] [tp=DBTP] <PATH>` | Render to WAV, FLAC or MP3 (from the file type word or the extension of PATH). A bit rate or a sample rate word without a file type gives MP3. MP3 uses 320 kbps and 44.1 kHz if not set. The sample rate words are for MP3 only. WAV and FLAC files use the sample rate of the audio engine. Put a tag with spaces in quotes: `artist="The Band"`. Example: `export mp3 320 "song.mp3"`. The answer of an MP3 export gives the true peak of the decoded MP3. `margin=0.5` sends the mix 0.5 dB lower into the encoder (0 to 6 dB). `A-B` is a bar range, `dither` adds TPDF dither, `stems` makes one file for each track, `session` one file for each session clip. The defaults are 24-bit, all and a tail of 2 seconds. The export runs in the background. When the console input closes, Sounder waits for the end of the export. The `console` tool of an agent answers when the file is done. |
| `missing`                  | Show the files that the last load did not find.           |
| `relink <N> <PATH>`        | Use another file for missing file N.                      |
| `skip`                     | Forget the missing files. Their clips stay silent.        |
| `versions`, `versions all` | Show the versions of this project, or of all projects.    |
| `openversion <VERSION>`    | Open a version as a copy: its time in the list, for example `2026-12-17_18-30-05`. The project file does not change. |
| `keepversion <NAME>`       | Write a version now. It stays until you delete it in the window "Versions". |
| `recover`, `discard`       | Open or delete the autosave after a crash.                |

`quit` with unsaved changes gives a warning. A second `quit` stops without a save.

Other:

| Command        | Function                                                      |
|----------------|---------------------------------------------------------------|
| `peak`         | Show the output peak and the lowest limiter gain since the last `peak` command. |
| `info`         | Show the output device, the stream format, the underruns and the worker threads. |
| `cpu`          | Show the CPU load of the engine (mean and peak), of each track and of each device, with the device peaks and the gain reduction. |
| `devices`      | Show the output devices.                                      |
| `help`         | Show the list of commands.                                    |
| `quit`         | Stop Sounder. `Ctrl+D` also stops Sounder.                    |

## 15. Audio files, devices and transport

### Audio files

- Sounder reads WAV, AIFF, FLAC, MP3, OGG Vorbis, AAC (M4A, MP4) and ALAC files.
- The import converts each file to the sample rate of the audio device. It
  keeps at most two channels.
- A file shorter than the stream threshold stays in memory.
- A longer file goes into a cache file. The disk thread streams it from there.
  A second load of the same file uses the cache file and is fast.
- A clip without warp plays at the original speed of the file. A tempo
  change does not change the speed of the clip. Warp makes an audio clip
  follow the tempo (see [Arrangement view](#5-arrangement-view)).
- A jump to a far position in a long file (`goto`) can give up to about 10 ms
  of silence. The `tracks` command shows the number of missed samples.
- If the sample rate of the device changes, Sounder loads the files again at
  the new rate. The clip positions do not change.

### Audio device changes

- If the output device stops, Sounder tries to open it again every 2 seconds.
- If you selected a device (in the settings or with `--device`) and it is
  not available, Sounder uses the default device.
- If you did not select a device, Sounder follows the default device of the
  system. Sounder checks the default device every 2 seconds.
- After a device change, the transport continues at the same position with
  the same settings.

### Transport

![The transport bar](images/guide-window-transport.png)
*The transport bar. The Session grid plays.*

- The metronome clicks on each beat. The first beat of a bar has a higher and
  louder click.
- The beat is the note value of the time signature denominator. In 6/8, the
  metronome clicks on each eighth note.
- A change of the tempo or the time signature does not change the position in
  ticks.
- If the position is after the loop end when you turn the loop on, the
  transport plays on and does not wrap.

## 16. Troubleshooting

| Problem | Cause and fix |
|---------|---------------|
| "No audio output" in the status bar. | Sounder cannot open the output device. It tries again every 2 seconds. Select another device in the Settings, or close the program that uses the device. |
| Clicks or gaps in the sound, "Underruns" goes up. | The engine is too slow for the block size. Look at the CPU load. Click "Fix…" at the top right, or "Underruns". Use a larger block size. Use the default number of worker threads (Settings → Audio → "Use N"). On a busy system, try 0. Remove effects from tracks. |
| The window does not open ("cannot open the window"). | Sounder needs an X11 or Wayland session. Use `--console` without a display. |
| The file dialog does not open. | The XDG desktop portal is missing. Install `xdg-desktop-portal`, or drop the files on the window. |
| "Sounder does not find the demo" (or other parts). | The folders of the program are not next to it. Extract the full package again. On Linux, run its script `scripts/install-desktop.sh` (see [Install](#install)). |
| A loop is out of time after a tempo change. | Clips without warp play at their original speed. Turn on "Warp" for the clip and set its original tempo. |
| "Cannot open the window of …". | On Linux, plugin windows need an X server. In a Wayland session, install XWayland. Without it, use the knobs in the device panel. |
| The window of a plugin stays empty or black. | The plugin draws with OpenGL: update the graphics driver. If the plugin crashes, turn on "Run in own process" in its right-click menu. |
| Sounder ends at once when it loads a plugin in the console or as an MCP server. | Some plugins need an X display also without a window. Glitch 2 stops its process without one. Start Sounder in a desktop session, or give it a display with `Xvfb`. |
| A CLAP plugin is "missing". | The plugin file is not in a CLAP folder, or it did not load. Settings → Plugins shows the folders and the files that failed. Add the folder there with "Add folder…". |
| A VST3 plugin is "missing". | The bundle is not in a VST3 folder, or it has no binary for this system. Settings → Plugins shows the folders and the files that failed. Add the folder there with "Add folder…". |
| A file of a project is missing. | The "Missing files" window opens. Click "Relink…" and select the file. |
| The settings file has an error. | Sounder starts with the default settings and writes a warning to the log. Change a setting in the Settings window to write a new file. |
| An agent cannot connect to Sounder. | Settings → Agents shows the state of the server. "Cannot use the port" means that another program uses the port: set another port. Check the token in the agent configuration. |
| An agent gets "does not let agents use". | The file is outside the allowed folders. Save the project first, or allow the folder (Settings → Agents, or `--allow-path`). |

![The window Missing files](images/guide-trouble-missing.png)
*A sample of the project is missing. Its clip shows "file is missing".*

### Logs

The `RUST_LOG` environment variable sets the log level. The default level is
`info`.

```sh
RUST_LOG=debug ./sounder
RUST_LOG=sounder_engine=trace ./sounder
```

On macOS, open Terminal in the folder with `Sounder.app` and write the log to a file:

```sh
RUST_LOG=debug ./Sounder.app/Contents/MacOS/sounder 2> sounder.log
```

If a plugin does not load or its window does not open, do these steps:

1. Start Sounder with this command.
2. Scan the plugins again, then insert the plugin and open its window.
3. Close Sounder and add `sounder.log` to your
   [bug report](https://github.com/love2kick/sounder/issues).

The log shows each step of the load and of the window, also for a plugin in its own process.
It has the paths of files on your computer: read it before you send it.

## 17. Use Sounder with an AI agent

AI agents (for example Claude Code or Claude Desktop) can use Sounder through
the Model Context Protocol (MCP). The agent reads and changes the project,
plays it and renders it. An agent cannot hear: after a render it gets an
analysis of the sound.

### Connect an agent

There are two ways.

**Without a window.** The agent starts Sounder as a child process. For Claude
Code, type this command in a terminal:

```sh
claude mcp add sounder -- /path/to/sounder --mcp
```

Add `--no-audio` if the computer has no audio output, and `--allow-path <FOLDER>`
for a folder with your samples or projects. For other agents, use the same
command in their MCP configuration, for example:

```json
{ "mcpServers": { "sounder": { "command": "/path/to/sounder", "args": ["--mcp"] } } }
```

`--mcp` works on Linux and macOS. The Windows build has the mode too, but it
is not tested. On Windows, a plugin that writes text to the standard output
can break the connection: if the agent loses the connection, use the server
in the window.

**With the window.** You see what the agent does, and you can undo it.

![The tab Agents of the settings](images/mcp-settings.png)
*Settings → Agents with the MCP server.*

1. Open Settings → Agents.
2. Select "Allow MCP connections". Sounder makes a token and starts a server
   on `http://127.0.0.1:7343/mcp`. The server accepts connections only from
   this computer.
3. Click "Copy the command for Claude Code" and run the command in a
   terminal. It has the token:

   ```sh
   claude mcp add --transport http sounder http://127.0.0.1:7343/mcp --header "Authorization: Bearer <TOKEN>"
   ```

Click "Test connection" in Settings → Agents to send a test request with the
token. "New token" disconnects all agents that have the old token.

### Watch and control the agent

The status bar shows the agent while the server runs, for example "● Agent ·
3 calls". The text is white for one second after each call.
Click it, or press Ctrl+Shift+G, to open the agent panel at the right side:

![The agent panel](images/mcp-agent-panel.png)
*The agent panel with the calls of an agent.*

- The first line shows the agent program and the time of its last call.
- "Pause agent" blocks new tool calls. The agent gets the message that you
  paused it. Clear the box to let the agent continue.
- The list shows the last 20 tool calls, the newest first, with their time.
  A call that failed is red. Point to it for the reason.
- "Undo to here" on a call that changed the project puts back the project
  before that call. The steps after it are also undone. Redo (Ctrl+Shift+Z)
  brings them back. The button is off when the undo history no longer has the
  project before the call: the history keeps 200 steps, and a new or opened
  project clears it. Point to the button for the reason.

The undo history (Ctrl+H) shows agent calls in a row as one line.

### What an agent can do

Each tool answers in the same shape: `{"summary": "<one line>", "result":
{...}, "messages": [...]}`. The summary is always there. `result` is an
object: a list is in `result.items`. `messages` has the notices of Sounder
during the call. The description of each tool names the main fields of
`result`.

| Tool | Function |
|------|----------|
| `project_info` | Read the project: the `source` that plays (`arrangement` or `session`), tempo, tracks, devices, clips, scenes, undo history. The `kind` of a track is `midi`, `audio` or `group`. `audio_buffers` lists the decoded audio in memory: each buffer one time, with its file, the number of clips, slots and samples that use it (`uses`) and its size in MB. |
| `project_new`, `project_open`, `project_save` | Make, open and save projects. |
| `project_pack`, `project_unpack` | Write the project and all its audio files into one ZIP file, and make a project folder from such a file. An agent never replaces a file. |
| `versions_list`, `version_open` | List the versions of the open project or of a project file in an allowed folder, and open one as a copy. An agent cannot name or delete a version, or empty the archive. |
| `undo`, `redo` | Undo and redo. Each tool call is one undo step "Agent: <tool>". |
| `transport` | Play, stop, tempo, time signature, position, loop, metronome. |
| `track_add`, `track_remove`, `track_set` | Add and remove tracks. With `after`, the new track goes next to a track, in the same group (`in_group: false`: after the group). The answer has its `group`. Name, mute, solo, arm, volume, pan. With `pad`: the mute and the solo of a drum pad. |
| `track_preset_save`, `track_preset_load` | Save a track without its clips as a preset, and add the track of a preset (the key comes from `browser_search` with the category `tracks`). `messages` names the sends and connections that the project does not have. |
| `bounce_range` | Render a range (`5-8`, `loop`) of `tracks` to audio tracks below them. `in_place` removes the clips of the range, else the new track is muted. `tail` keeps the sound after the range. It runs in the background: read `rendering` in `project_info`. |
| `clip_create`, `notes_read`, `notes_write` | Make MIDI clips (in a slot, the default length is the length of the scene), and read and write their notes (times in beats). A note of a drum machine can have `pitch_offset`, `pan_offset` and `decay_offset`. |
| `notes_transform` | Change all notes of a clip or the notes with the given indices: transpose in the scale, invert, reverse, stretch, humanize, strum, arpeggiate, chop, join, velocity ramp and spread, length, mute, chance, velocity range, drum offset (pitch, pan or decay). |
| `notes_generate` | Fill a clip or a range with a Euclidean rhythm, chords or a melody in the project scale, or a bass line from the chords of another clip. |
| `scale_set` | Set or remove the project scale. |
| `clip_groove` | Play a MIDI clip with a groove of the groove pool (live groove), or remove it. |
| `scene_set` | Change a scene: `name`, `bars` (its length, 0 for its longest clip), `repeats` (how many times it plays in order and in the song), `tempo` (0 for none) and `signature` (`3/4`, or `off`). `project_info` gives the tempo and the time signature of each scene. |
| `sampler_warp` | Make a sample of a sampler follow the project tempo: `on` (the tempo from the file name, the beat or the length), `bpm` (the original tempo), `mode` (the warp mode), `on: false` for its own speed. `sample` selects a zone sample (1 is the first). |
| `clip_warp` | Turn warp of an audio clip or a session slot on or off, set the original tempo (`bpm`) or the length in bars (`bars`) and the warp mode. `quantize` ("1/4" to "1/32") with `strength` (0 to 100 %) puts the hits of a timeline clip on the grid. `project_info` gives `warp_bpm`, `warp_mode` and `warp` (one line for people) of each audio clip. |
| `track_input` | Set the input monitor of a track, record the master output on an audio track (resampling), or let a MIDI track play the notes of another MIDI track (`midi_from_track`). |
| `chain_instrument` | Set the instrument of a chain of an instrument rack. |
| `plugin_restart` | Start a crashed plugin process again, with the last state or the default values. |
| `scenes_to_arrangement` | Make the song from the scenes: one after the other into the arrangement, with repeats, locators and tempo. `scenes` selects some scenes, `tracks` only the clips of some tracks. `bar` is the place (without it: the end of the song), `replace: true` removes the arrangement first. Sounder keeps a version of the project from before: `copy` in the answer opens with `version_open`. |
| `section_to_scene` | Make a new scene from a section of the song, with one clip for each track. |
| `launch`, `stop_clips` | Launch and stop scenes and clips in the Session view. `in_order: true` plays the scenes in order, from `scene` on, and `in_order: false` ends the order. A launch makes the arrangement silent on all tracks. `transport` with `play` plays the arrangement again. |
| `browser_search`, `device_add`, `device_remove`, `device_bypass` | Find and add instruments, effects, presets, kits and samples. A preset for another instrument than the instrument of the track goes to a new track: the `preset` of the answer names the new track, and `note` tells it. |
| `candidates` | Show (`list`), `add`, `remove` or `clear` the candidates of the browser: `paths` of files in the allowed folders, or browser `keys`, at most 32. The person compares them with Shift+Right. It changes no project and makes no undo step. `in_browser` is false for a file outside the folders of the browser: it shows no row there. |
| `notes` | Show (`list`), `add` (`text`, `bar`, `track`), set to `done` or `remove` the text notes of the project (`note` is the number). They are not MIDI notes. Ask an agent to leave the findings of `mix_audit` as notes, then work through the list (F3). The tool makes no undo step. An agent cannot remove your open notes. |
| `params_read`, `param_set` | Read and set the parameters of a device or an instrument, with units (`800 Hz`, `-6 dB`, `50 %`). For an amount, the texts `50 %`, `50` and `0.5` are 50 %, and a number is the part (0.5). `idle` tells why a parameter does nothing now, for example of a Distortion band that does not run. For a Sounder Patch, `params_read` gives only the knobs that the patch uses, with their names (`Blur`, `Mix`). `param_set` takes these names. A value outside the range goes to the nearest limit, and `messages` tells the given value, the used value and the range. |
| `automation_read`, `automation_write` | Read and write automation points. A point of a device or instrument parameter takes the texts of `param_set` (`200 Hz`, a step name). `shape` writes a shape into a range: `{"kind": "pump", "from": 16, "to": 32, "cycle": 1, "low": "-12db", "high": "0db"}` (beats). The kinds are `ramp_up`, `ramp_down`, `saw`, `triangle`, `sine`, `square` and `pump`. Values outside the range go to the nearest limit, and one text in `messages` tells it. |
| `clip_stretch` | Stretch a timeline clip with its content by `factor` (0.5 is half as long). An audio clip without warp gets warp (`warp_turned_on`). |
| `section_move`, `section_duplicate`, `section_delete` | Move, copy or delete a section of the song (from a locator to the next one) with all tracks, automation and tempo points. `project_info` gives the `sections` with their numbers. `before` is the number of the section that comes after the place. |
| `synth_patch_read` | Read the full state of a synth as JSON: Synth v2, Supernova, Mono, MDRC, Sketch, FM6, Workstation or Sounder Patch (`track`), or a Sounder Patch effect (`device`). It gives each parameter with its name, unit and text value, the effect chain of Synth v2 in its order, the Mod kit routes by names and the kit LFOs, envelopes and lanes, the user wavetables (name, factory or not, frames, and the samples only with `samples`), the voice route by node names, the frame tables of MDRC, and the patch of a Sounder Patch with its module parameters by names. `only_changed` gives only the parameters that are not at their default. |
| `synth_patch_write` | Change a synth with a JSON patch in the shape of `synth_patch_read`. Only the given parts and parameters change. `params` can be an object such as `{"Filter 1 cutoff": "800 Hz"}`. Sounder checks the whole patch first and gives each error with its path (for example `mods.routes[1].target: No parameter`), and then nothing changes. All changes are one undo step. `dry_run` checks and lists the changes, but changes nothing. |
| `mod_route` | Add, change or remove one route of the Mod kit of a Synth v2, Supernova, Mono, MDRC, FM6 or Workstation by names: a source (`LFO 3`, `Env 4`, `Velocity`, `Macro 1`) to a target (`Filter 1 cutoff`, or `route 2` for the amount of route 2), with `amount`, `bipolar`, `curve` and `aux`. `settings` sets the kit LFO, envelope or lane of the source, for example `{"rate": 0.3, "shape": "sine"}`. The shape of `synth_patch_read` is also correct (`"mode": "Free"`, `points` as a list of objects). |
| `wavetable_make` | Make a wavetable on oscillator 1, 2 or 3 of a Synth v2, and make the oscillator play it. The sources: a `formula` of `x` (the phase) and `y` (the frame position), `harmonics` (one list of levels for each frame, or key frames with a `morph`), a `factory` table by name, an audio `clip` of the project (or a part of it with `start_seconds` and `seconds`), or an audio file (`path`) in an allowed folder. |
| `modulation_set` | Make a parameter a target of a modulator (add one with `device_add` and `effect:lfo`, `effect:follower`, `effect:steps` or `effect:randommod`), change the amount (-1 to 1) or remove it. `bipolar` sets if the parameter moves to both sides of its value. `device_bypass` turns a modulator off. `project_info` lists the targets of each modulator. |
| `render` | Render the song, a bar range, one track (`track`) or the session clips, and analyze the result. Options: `detail` (numbers for each bar and more, see below), `images` (a spectrogram and a loudness picture), `views` (the pictures to give: `spectrogram`, `loudness`, `low_end`, `stem_panel`), `stems` (one analysis for each track and return track). Sends progress messages, and stops when the agent cancels the call. |
| `analyze_file` | Analyze an audio file, with the same `detail`, `images` and `views` options (no `stem_panel`). `start_bar` gives the bar of the project where the file starts. The integrated loudness needs 0.4 s of sound. For a one-shot (a drum hit), use `momentary_max_lufs` (the loudest 400 ms) and the peak. `loudness_note` tells it. |
| `render_diff` | Render a range now and in a second state, and give the difference in loudness, true peak and each band in dB: the project some undo steps back (`undo_steps`) or with one device bypassed (`bypass_device`). A difference spectrogram shows where the sound is louder now (orange) or quieter now (blue). |
| `render_variants` | Compare 2 to 6 tries of one change in one call: a parameter value (`change: "param"` with `device` or `track`, `param` and `values`), a preset (`"preset"`, the preset keys in `values`), a device on and bypassed (`"bypass"`), a track volume (`"volume"`: fader levels in dB in `values`, such as `-6 dB`, or changes from the current level, such as `-3 dB change`), or a synth patch (`"patch"`, the patches of `synth_patch_write` in `values`). Each try renders on a copy, so the project does not change. With `reference` (a sample in an allowed folder), each try also gets the timbre distance of the changed track to the sample, and `closest` names the closest try. Gives the loudness, the bands, how much of the changed track is heard and the difference to the current state of each try, with one picture of a spectrogram of each try. Only the tracks that the change reaches render for each try. The other tracks render one time and stay in `Agent/Cache`. |
| `mix_audit` | Tell for each track (also inside a group) how much of it is heard in the mix, with a mark (not heard, low, good, too loud), the band where it drowns and the track that covers it there. `track` puts the answer for one track first. A track whose sound does not go to the master, for example a muted track that only controls a vocoder, gets no mark: `not_in_mix` names it with the reason. |
| `rhythm_check` | Render each drum part alone and check the groove: the timing of the hits against the 1/16 grid (mean and spread in ms), the swing, the punch of the hits (the first 30 ms against the body, the crest factor, the attack time), flams, and the side-chain depth of each ducked track in each bar. The drum parts are the tracks with a drum machine or a drum name (Kick, Snare, Hats), or the tracks in `tracks`. FX hits (`fx_hits`) are not in the timing and make no flams: the end of a build (a reverse cymbal, a riser), a slow swell, or a hit with no note of its MIDI part (the tail of an impact). |
| `repetition_check` | Render the mix and find the bars that repeat (audio and MIDI similarity), the longest stretch without a change (no part comes in or stops, no new note pattern, no automation), the moments that bring something new and the novelty of each bar, as a table and a picture with the columns of the song map. |
| `arrangement_map` | Give the map of the song: for each bar the section, the loudness, the transients, the punch of the hits, the novelty, the MIDI notes and the tracks that play, as a table and a picture. |
| `music_check` | Check the MIDI parts of a range: the chord of each bar, the key, the notes out of the scale, clashes between two parts, bass notes outside the chord, two parts on the same pitch, the range of each part and the notes in each bar. With `audio` (the default), it also renders each pitched MIDI track alone and gives the chord of each bar and the key of the audio next to the chords of the notes, the bars where they differ ("bar 19: the MIDI says C# major, the audio sounds like D# major") and each track that sounds shifted from its notes (a preset with another pitch). `audio: false` reads only the notes, with no render. A Mono with its note sequencer counts with the notes of its steps, not with the held keys. A part with no clear pitch in its render (speech shots, noise, a granular cloud: a fit under 40 %) is not in the key, chord and clash checks (`unpitched_parts`). |
| `pattern_view` | Give the notes of one track as a text grid (see below). `notes_read` gives the same grid for one clip. |
| `masking` | Render each track alone (also inside a group) and find the parts that sound in the same band at the same time, and how much each part ducks on the kick. The sound of a return track counts for the tracks that send to it, so a track never clashes with its own reverb or group. |
| `sound_check` | Render one MIDI track alone and compare the sound with the notes: another octave, off pitch, a pitch that moves, a release that fills the rest, drum notes without a sound. A note with a formant or a strong overtone counts as written when its harmonics fit the note (`formant_notes`). A note with no single clear pitch (noise, two oscillators in an interval, an inharmonic sound) is not judged (`unclear_notes`). A Mono with its note sequencer is checked with the notes of its steps. The notes at the two ends of a slide are not judged. When the render is silent and a Granular module reads a sample with a long silence, `notices` tells the cause. |
| `reference_compare` | Compare the project with a reference track (an audio file in an allowed folder): loudness, loudness range, true peak, tempo, key, width and the tone balance, with a picture of both tone curves. |
| `timbre_compare` | Compare the sound of a track (`track`, its render alone in `range`) or of one note of an instrument preset (`preset`, `note`) with a sample file in an allowed folder (`path`): brightness, attack, noise, stereo width, the spectral envelope (MFCC distance) and the tone balance, in words ("Lead sync is darker and softer than the reference sample"), with the parameters that most likely close the gap (filter cutoff, drive, attack, noise, unison) and a picture of both tone curves. For the synth of a track it also gives `moves`: concrete changes with values (patches of `synth_patch_write` and `mod_route` calls), and `try`, a ready `render_variants` call with the moves as variants and the sample as `reference`. |
| `profile_build` | Make a genre profile from 3 to 10 reference tracks of yours (`paths`, or all audio files of `folder`, in allowed folders, at most 256 MB each). For each section (intro, drop, break, outro, found from the loudness of the bars) it keeps the loudness, the loudness range, the share of the length, the tone balance, the stereo width, the punch and the hits per second, and for the whole tracks the tempo, loudness, loudness range and true peak, each as the mean, the lowest and the highest value. The profile is a small JSON file in `agent/Profiles` of the data folder. The audio is not copied and does not leave your computer. |
| `profile_compare` | Render the song and compare it with a profile (`profile`), section by section: the values outside the range of the references, the biggest difference first, each with a text ("Drop: quieter by 2.3 LU than the mean of the references") and a hint, and a picture of the loudness of each bar and of the tone curves of each section. Use it when you ask "make it sound more like my references". |
| `preset_info` | Give the facts of a preset: the device, the tags, the description, and for built-in devices the values that differ from the defaults. |
| `preset_preview` | Play one note (or a chord) of an instrument preset in a project of its own and describe the sound: brightness, tonal or noisy, attack, sustain, tail, pitch, width. |
| `screenshot` | Give a picture of the window (only with the window). |
| `ui_find`, `ui_click`, `ui_drag`, `ui_key` | Find widgets by their label, click them, drag from one to another, press keys and type text, like a person (only with the window). |
| `console` | Run any other console command (see [Console commands](#console-commands)), for example `addscene` or `follow`. |

The analysis of a render has the peak and RMS level, the loudness in LUFS,
the true peak in dBTP, the loudness range in LU,
the clipped samples, the DC offset, the stereo correlation, the share of the
energy in 7 frequency bands, the transients, the tempo, the main pitch, and
the start and end of the sound.

An agent cannot hear, so `render` and `analyze_file` give more on request:

- `detail`: the spectrum in 31 third-octave bands (in dB, a full-scale sine
  is 0 dB), and for each bar the loudness, the peak, the crest factor (small
  for a dense, limited sound), the spectral centroid (high for a bright
  sound) and the number of transients. Also the 10 highest true peaks with
  their place (bar.beat), the stereo width and the correlation under 150 Hz,
  from 150 Hz to 2 kHz and over 2 kHz, and a mono check of the low end.
- `images`: two PNG pictures for agents that can see. The spectrogram shows
  the time to the right and the frequency up (bright is loud). A color bar at
  the right gives the level in dB (a full-scale sine is 0 dB). The second
  picture shows the waveform and the momentary and short-term loudness. Both
  have the bar numbers and the locators. `image_width` and `image_height`
  set the size.
- `views`: the pictures to give, in place of the two of `images`:
  - `spectrogram` and `loudness`: the two pictures of `images`.
  - `low_end`: 20 to 300 Hz on a linear axis, with finer frequency steps than
    the spectrogram and the note names of the bass range at the right. A kick
    shows as a short mark on each beat. A bass shows as a line on its note.
  - `stem_panel` (`render` only): one small spectrogram for each track under
    each other, with the track names, on the bar numbers and the color scale
    of the mix. It shows which track sits where in time and frequency. It
    renders the stems (each track alone, like `stems: "leaf"`, if `stems` is
    not given). The default height is 72 pixels for each track, 1400 pixels
    at most.
- `stems`: Sounder renders each track that plays into the master and each
  return track alone, without the master effects, and gives a list and a
  table: the loudness (LUFS), the RMS and the peak in dBFS, the share of the
  mix in percent and the strongest band. With `stems: "leaf"`, each track
  inside a group is one stem (without the devices of the group). A stem with
  most of its energy under 100 Hz gets the note "low sound: LUFS reads it
  low": compare a kick or a bass by its RMS and peak.

The tools of the music check help an agent that writes notes and picks sounds:

- `music_check` reads the notes, like a musician reads a score. A track with
  a drum machine, or with "kick", "snare", "clap", "hat" or "perc" in its
  name, is a drum part and is not part of the harmony.
- The text grid of `pattern_view` has one row for each pitch (drum pads by
  name) and one column for each step. A digit from 1 to 9 is a note start
  with its velocity, `-` a held note, `.` silence and `|` a bar line.
- `sound_check` finds what the notes do not show: a preset that plays an
  octave lower than the notes, a glide or a pitch envelope, a reverb that
  fills the rests.
- Each factory preset has a description and words for the search, written by hand or
  made from a preview of one note (`presets/descriptions.json`). `browser_search`
  gives the description of each preset.

A genre profile compares your song with the style that you want, from your own
reference tracks:

1. Put 3 to 10 tracks of the style in a folder and allow the folder in
   Settings → Agents.
2. Ask the agent: "Make a profile `dark techno` from my references in
   <folder>." The agent calls `profile_build` with `{"name": "dark techno",
   "folder": "<folder>"}`.
3. Ask: "Make my song sound more like the references." The agent calls
   `profile_compare` with `{"profile": "dark techno"}` and gets the list of
   the measured differences, the biggest first.

Sounder finds the sections from the loudness of the bars, in the same way for
the references and for your song. The loud parts are the drops. The quiet part
before the first drop is the intro, the quiet part after the last drop is the
outro, and a quiet part between two drops is a break. Thus a break that is
almost as loud as the drops counts as a part of the drop. The profile file
keeps only numbers and the file names, not the audio.

These renders use copies of the project: the solo, the mute and the view of
the person do not change. The renders go to `Agent/Renders` and `Agent/Stems`,
the pictures to `Agent/Pictures` and the preset previews to `Agent/Previews`
in the project folder (at most 20 pictures).

The server also gives three resources (the project as JSON, the console
commands and this guide) and three prompts ("make a drum pattern", "mix
check", "explain the project").

### Program the synths with an agent

An agent reads and writes the full state of a synth with
`synth_patch_read` and `synth_patch_write`. The JSON of a read is also a
correct write: a write changes only the parts that it names.

| Part | Synths | What it has |
|------|--------|-------------|
| `params` | All | Each parameter: `param` (the number), `name`, `section`, `value`, `text`, `unit`. A write takes an object `{"<name>": value}` or the list of the read. |
| `fx_chain` | Synth v2 | The effects in their order, each with `fx`, `on` and `params`. A write puts the given effects first, in the given order. |
| `mods` | Synth v2, Supernova, Mono, MDRC, FM6, Workstation | `routes` (`source`, `target`, `amount`, `bipolar`, `curve`, `aux`, `on`), and the kit `lfos`, `envelopes`, `lanes` and `follower`. A given list replaces the list. |
| `waves` | Synth v2, Supernova | `oscillators`: `osc`, `table` (`name`, `factory`, `frames`, and `samples` on request) and `remap`. `table: null` removes the table. Supernova has one oscillator with a table (its wavetable oscillator). |
| `fm_routing` | FM6 | `routing` ("Algorithm" or "Matrix"), `algorithm`, `links` (`from`, `to`, `level` by operator numbers 1 to 8, the same number is the feedback) and `outputs` (`op`, `level`). A write with `links` or `outputs` sets the full matrix (a link that it does not name is 0) and the routing "Matrix". `{"algorithm": 5}` selects an algorithm, `{"copy_algorithm": true}` copies the algorithm into the matrix. |
| `route` | Synth v2 | `links` (`from`, `to`, `level`, by node names such as `Osc 1` and `Filter 1`) and the drawn filter `responses`. No links is the fixed flow. |
| `frame_tables` | MDRC | `wave`, `pitch`, `pulse` and `cutoff`, each with `steps` (a list of texts such as `"TPr"`, `"+7"` or `"+24*40"`), `speed`, `loop` and `release` (step numbers from 1, or `null`) and `oscillators` (a list of 1 to 3, not for `cutoff`). A write changes only the tables and fields that it names. `"steps": []` turns a table off. See "Frame tables" in "MDRC". |
| `patch`, `patch_params` | Sounder Patch | The patch (modules, cables, Core code, panel), and the module parameters by module title: `{"Osc 2": {"Wave": "Saw"}}`. |

A measured loop to make a sound like a sample:

1. `timbre_compare` with `track` and the sample (`path`) gives the
   distance (`mfcc_distance`) and the `moves`.
2. `render_variants` with the `args` of `try` renders each move on a copy
   and gives the distance of each try to the sample (`closest`).
3. `synth_patch_write` with the `patch` of the closest try changes the
   synth.
4. Do step 1 again. Stop when the distance does not go down.

### Limits and safety

- An agent can use files only in the project folder, the Sounder data folder
  (presets, templates, `agent` for its projects and renders) and the folders
  that you allow. A path with `..` is refused. Settings → Agents lists the
  allowed folders: type a path and click "Allow", or click "Allow the browser
  folders". Click ✕ to remove a folder.
- Renders go to `Agent/Renders` in the project folder, or to `agent/Renders` in
  the data folder for a project without a file. They render a copy of the
  project on a thread with a low priority: your play does not wait, and the
  solo, mute, selection and play position do not change. The status bar shows
  "Agent renders… N" while they run. Before a new render, Sounder
  removes the oldest render files (`render-….wav`) of agents, so at most 20
  stay. Other files in the folder do not change.
- A render is at most 10 minutes long, also the sum of all session clips. A
  call writes at most 1000 notes. Bar numbers and lengths are at most 10000
  bars. The analysis reads files of at most 256 MB. A profile has 3 to 10
  reference files, and each file must be in an allowed folder.
- A relative path in a `console` command is in the project folder.
- An agent cannot start a plugin scan, cannot stop Sounder and has no network
  access through Sounder.
- With the window, an agent changes the project that you see. Each change is
  one undo step. Save your work before you let an agent work.
- Each path in a `console` command gets the same check as the paths of the
  tools. The browser commands (`browse`, `additem`, `previewitem`, `cand add`)
  show an agent only the files that it can use. When you type a command
  yourself, it has no such limit.
- The window tools (`ui_click`, `ui_drag`, `ui_key`) act like your mouse and
  keyboard. They do not make one undo step for each call, the actions of the
  window make the undo steps. While an agent uses them, do not use the mouse:
  the events of both go to the same window.
- The window tools have these limits:
  - An agent cannot use the Settings window. It closes when an agent uses a
    window tool.
  - An agent cannot use the agent panel ("Pause agent", "Ask the agent",
    "Stop") and the proposal bar. Only you can.
  - An agent cannot use the lines about a new version and "Check now".
  - An agent cannot start a plugin scan: not with "Rescan plugins", the command
    palette or the Settings window.
  - A console line that an agent types into the command palette gets the
    checks of the tool `console`.
  - An agent can open a recent project only from a folder that it can use.
  - An agent can drag the items that your browser shows, also from your
    browser folders.
  - A task of the companion mode can stop them, see "Ask the agent".
- A render sends a progress message about 4 times each second when the agent
  asks for progress. When the agent cancels a render, the render stops and
  removes its file that is not complete.

### The agent and your work

- A violet dot marks each track, clip and device that an agent changed. The dots
  go away at your next edit.
- While you play or record, an agent cannot start, stop or move the transport,
  and cannot launch or stop clips. It gets the answer "The person plays or
  records now" and waits or asks you. A play that the agent started, the agent
  can stop. With `sounder --mcp` (no window) the agent can always use the
  transport.

### Ask the agent (companion mode)

You make the music. When you want help with one job, ask an agent in the
running Sounder. The agent is an external program, for example Claude Code,
that is connected to the MCP server of the window. Sounder keeps no API key
and calls no AI model itself.

1. Turn on "Allow MCP connections" in Settings → Agents. Start the agent with
   the address `http://127.0.0.1:<port>/mcp` and the header
   `Authorization: Bearer <token>` (both are in Settings → Agents). Tell the
   agent to call `task_next`: it then waits for your tasks.
2. Press Ctrl+Shift+G, or click the agent in the status bar. The agent panel
   opens.
3. Fill in the form "Ask the agent" in the panel:
   - **Task:** a template (Master, Slice a sample, Bass line, Drum
     variations, Fix the mix, Tidy, Quantize a recording, Loop from a
     selection, Reese bass, Brighter lead, Pad like a sample) or your own
     text. Put the name of your track, clip or file in place of words such as
     `<TRACK>`, `<CLIP>` and `<FILE>`. The three synth templates tell the
     agent to use the synth tools (`synth_patch_read`, `synth_patch_write`,
     `mod_route`, `wavetable_make`) and to measure the result.
   - **Scope:** always the whole project. When the task is for one part, name
     the track, the clip or the device in the text.
   - **Level:** "Read only" (a report and pictures, no change), "Suggest" (a
     proposal) or "Apply" (the edits stay, as one undo step).
4. Click "Ask". The task waits until the agent takes it. The panel shows its
   state, the progress lines of the agent and a "Stop" button. "Stop" undoes
   the edits of the agent for the task.
5. For a "Suggest" task the proposal bar shows above the views: "A Original"
   and "B Proposal" switch between the project before and after the proposal,
   also while the transport plays. "Keep" keeps the proposal as one undo step.
   "Throw away" puts the project back. When the agent changed a synth, the bar
   shows "N synth changes". Hold the pointer on it to see each change, for
   example `Filter 1 cutoff 250 Hz → 1.20 kHz`.
   The window tools of the agent that click, drag and press keys do not run in
   these cases:
   - The task is "Read only" or "Suggest".
   - You clicked "Stop", and the agent did not ask for the next task yet.
   - A proposal waits for your answer, or you listen to "A Original".

   `ui_find` only reads the window: it always runs.
6. At the end the agent gives a report: text, numbers before and after, and
   pictures (spectrograms, loudness curves). The report stays in the panel,
   and the finished tasks of a project go to `Agent/tasks.jsonl` in the
   project folder.

![The form Ask the agent](images/guide-agent-ask.png)
*A task that names the bass in its text.*

Keep or throw away a proposal before you edit the same project: after your
own edit, A and B are no longer two undo states, and Undo removes the steps
one by one.

![A proposal of an agent](images/mcp-proposal.png)
*A proposal of an agent. Keep it or throw it away.*

### Test Sounder with Claude Code

Do this test one time after you install Sounder. It checks the full path from
a request in words to a project that plays.

1. Build Sounder: `cargo build --release`.
2. In a terminal, add the server for Claude Code:

   ```sh
   claude mcp add sounder -- /full/path/to/target/release/sounder --mcp
   ```

3. Start Claude Code in an empty folder and type `/mcp`. Make sure that
   `sounder` shows as connected with 85 tools.
4. Ask: "Make a 4-bar song at 100 BPM in A minor with drums, a bass line and
   chords. Render it and tell me the loudness."
5. Make sure that the agent calls `scale_set`, `track_add`, `clip_create`,
   `notes_generate` or `notes_write`, and `render`, and that it tells the
   loudness from the analysis.
6. Ask the agent to save the project. Open the file in the Sounder window and
   play it.
7. Remove the server if you do not want to keep it: `claude mcp remove sounder`.
