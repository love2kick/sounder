//! Text commands from the console.
//!
//! This is the temporary user interface until the window interface is ready.

use std::path::PathBuf;

use sounder_core::level::db_to_gain;
use sounder_core::midi::{ControlKind, NOTE_NAMES, OffsetKind, Scale};
use sounder_core::time::{MAX_TEMPO, MIN_TEMPO, TICKS_PER_QUARTER, TimeSignature, bar_to_ticks};
use sounder_dsp::{ParamInfo, Unit};
use sounder_engine::{
    ChannelTarget, DeviceId, DeviceKind, InstrumentKind, LaunchMode, MAX_FREQUENCY, MIN_FREQUENCY,
    Quantization, ReturnId, TrackId,
};
use sounder_model::{
    AutomationOwner, AutomationTarget, ClipId, ClipRepeat, ExternalInput, FollowAction, FollowKind,
    GrooveAmounts, LearnTarget, MAX_CLIP_REPEATS, Monitor, RackOwner, WarpMode,
};

use crate::controller::{
    ArrangePlace, ChainChange, ClipRef, Generator, GridPart, NoteTool, RecordLength,
};
use crate::project_io::{
    ExportContent, ExportRange, ExportRequest, LoudnessTarget, MAX_MP3_MARGIN_DB, Mp3Options,
};
use sounder_io::export::{FileType, WavFormat};
use sounder_io::mp3::Mp3Bitrate;
use sounder_model::ProjectScale;
use sounder_model::generate::{ChordKind, Chords, Euclid, Melody};
use sounder_model::transform::ArpOrder;
pub use sounder_plugin::Owner as PluginOwner;

/// The help text for the console commands.
pub const HELP: &str = "\
Transport:
  play                Play the arrangement from the song position. The session clips stop.
  stop                Stop. Type `stop` again to go to the start.
  goto <BAR>          Go to the start of a bar, for example `goto 5`.
  pos                 Show the position, the tempo and the loop.
  tempo <BPM>         Set the tempo (20 to 999 BPM).
  sig <N>/<D>         Set the time signature, for example `sig 6/8`.
  loop <BAR> <BARS>   Set the loop start and length in bars and turn the loop on.
  loop on|off         Turn the loop on or off.
  metro on|off        Turn the metronome on or off.
Tracks:
  load <PATH>         Load an audio file into a new track. The clip starts at bar 1.
  tracks              Show the tracks.
  audiotrack [after <TRACK>]
                      Add an empty audio track at the end, or next to a track in its group.
  duptrack <TRACK>    Put a copy of a track with its clips and devices after it.
  rename <TRACK> <NAME>    Give a track a new name.
  remove <TRACK>      Remove a track.
Routing (TAP is pre, post or mixer):
  grouptracks <TRACK>...   Put tracks into a new group track.
  ungroup <GROUP>     Remove a group track. Its tracks go to the output of the group.
  fold <GROUP> on|off Hide or show the tracks of a group in the views.
  output <TRACK> master|<TRACK>    Send the output of a track to the master or a track.
  input <TRACK> off|<TRACK> [TAP]  Take the signal of another track as audio input.
  input <TRACK> master  Record the master output on an armed audio track (resampling).
  sidechain <DEVICE> off|<TRACK> [TAP]  Set the side-chain input of a dynamics device or a vocoder.
  trackdelay <TRACK> <MS>  Play a track later (positive) or earlier (negative).
  xfade <TRACK> a|b|off    Assign a track to a side of the crossfader.
  crossfader <-1..1>  Move the crossfader: -1 is side A, 1 is side B.
  movetrack <TRACK> <POSITION>  Move a track to a position (1 is the first).
  bounce|freeze|flatten <TRACK>  Render the arrangement of a track into audio.
  bouncerange <TRACK,TRACK,…> <BARS> [inplace] [notail]  Render the bars (for example 5-8)
                      of tracks into audio on a muted track below. With `inplace`, the audio
                      takes the place of the clips.
  unfreeze <TRACK>    Put the original track back in place of a frozen track.
  routing             Show the routing of all tracks.
Timeline (CLIP is a clip ID like c3. POS is BAR, BAR.BEAT or BAR.BEAT.TICK, like 5 or 5.3):
  clips               Show the timeline clips of all tracks.
  addclip <TRACK> <POS> <PATH>  Load an audio file into a new clip on a track.
  move <CLIP> <POS> [TRACK]     Move a clip, also to another track.
  trim <CLIP> start|end <POS>   Move the start or the end of a clip.
  split <CLIP> <POS>  Split a clip in two.
  dup <CLIP>          Put a copy of a clip directly after it.
  copy <CLIP>         Copy a clip.
  paste <TRACK> <POS> Put the copied clip on a track.
  delete <CLIP>       Remove a clip from the timeline.
  cliploop <CLIP> <BARS>   Repeat the clip content for a number of bars.
  cliploop <CLIP> off      Play the clip content one time.
  warp <CLIP> <BPM>   Make an audio clip follow the tempo. BPM is the original tempo of the file.
  warp <CLIP> off     Play an audio clip at its original speed.
  warpmode <CLIP> <MODE>   Set the warp mode: beats, tones, texture, repitch or complex.
  markers <CLIP>      Show the warp markers of a clip.
  marker <CLIP> add <SECONDS>      Add a warp marker at a time in the audio file.
  marker <CLIP> move <N> <BEATS>   Put warp marker N at a beat from the file start.
  marker <CLIP> del <N>            Remove warp marker N.
  detecttempo <CLIP>  Find the tempo of an audio clip and turn warp on with it.
  transients <CLIP>   Show the transients of an audio clip.
  clipgain <CLIP> <DB>     Set the gain of an audio clip.
  transpose <CLIP> <ST>    Transpose an audio clip by semitones (-48 to 48).
  reverse <CLIP> on|off    Play an audio clip backwards.
  fades <CLIP> <IN_MS> <OUT_MS>   Set the fades at the clip start and end.
  seamfade <CLIP> <MS>     Set the crossfade at the loop seam of a looped clip.
  clipxfade <CLIP> <BEATS> Crossfade a clip into the next clip on its track.
  consolidate <TRACK> <FROM> <TO>  Join the clips in a range into one clip.
  slice <CLIP> transients|1/16|1/8|1/4|bar   Cut a clip into slices on a new drum track.
  drums2midi <CLIP>   Put the drum hits of a clip as notes on a new drum track.
  takes <TRACK>       Show the take lanes of a track.
  comp <TRACK> <LANE> <FROM> <TO>  Copy a range of a take lane to the timeline.
  deltake <TRACK> <LANE>           Remove a take lane.
  countin <BARS>      Set the count-in before a recording from stop: 0, 1, 2 or 4 bars.
  punch in|out on|off Keep only the audio after the loop start (in) or before the loop end (out).
  extin <TRACK> <CH> [mono|stereo]  Set the input channel of an audio track for recordings.
  loc [<POSITION> [NAME]]  List the locators, or add one at a position (`loc 5 Verse`).
  locdel <N>          Remove locator N.  `locname <N> <NAME>` renames it.
  jump <N>|next|prev  Go to locator N, or to the next or previous locator.
  tempopoint <POSITION> <BPM> [ramp]  Add a tempo change. `ramp` moves the tempo in a line
                           to the next tempo point.
  tempodel <N>        Remove tempo point N.
  sigchange <POSITION> <N>/<D>  Change the time signature from the bar at the position.
  sigdel <N>          Remove time signature change N.
  tempomap            Show the tempo points and the time signature changes.
  capturemidi         Make clips of the notes that you played with no recording.
  grooves             Show the groove pool and the factory grooves.
  groove add <N>      Add factory groove N to the pool. `groove del <N>` removes groove N.
  groove extract <CLIP> [GRID] [STEPS]  Make a groove from a MIDI clip (default 1/16, 16 steps).
  groove commit <N> <CLIP> [TIMING%] [VELOCITY%] [QUANTIZE%]  Write groove N into a MIDI clip.
  groove live <N>|off <CLIP> [TIMING%] [VELOCITY%]  Play a MIDI clip with groove N. The notes do not change.
  curve <OWNER> <TARGET> <POINT> <CURVE>  Bend the segment after a point (-0.95 to 0.95).
  dupclips <CLIP>...  Copy clips to the end of their range. `delclips <CLIP>...` removes clips.
  moveclips <BEATS> <ROWS> <CLIP>...  Move clips by beats and track rows.
  undo                Undo the last edit.
  redo                Do the last undone edit again.
  rec on|off          Start or stop the arrangement recording: the audio input goes to the
                      armed audio tracks, and the session clips that play go to the timeline.
                      With no armed track, the notes of the keys track record.
Notes (CLIP is a timeline clip like c3, or a slot TRACK:SCENE like 10:2;
POS is from the clip start: 1 is the clip start, 1.2 is its second beat):
  notes <CLIP>        Show the notes of a MIDI clip with their numbers.
  addnote <CLIP> <POS> <TICKS> <PITCH> [VEL]  Add a note. 960 ticks are one quarter note.
  delnote <CLIP> <N>  Remove note N.
  quantize <CLIP> <Q> [STRENGTH] [ends] [swing=S]  Move the notes to the grid Q (1/16, 1/8,
                      1/4, 1, 2, 4). STRENGTH is 0 to 100 % (default 100). `ends` also moves the
                      note ends. `swing=S` moves each second grid step later (0 to 100 %).
  legato <CLIP>       Make each note end at the start of the next note.
  humanize <CLIP> <TICKS> <VEL>  Move the notes by at most TICKS and change the velocities
                      by at most VEL, by chance.
  transform <CLIP> <TOOL> [ARGS] [notes=N,N]  Change the notes (all, or the numbers of `notes`).
                      Tools: scale <STEPS> (move in the project scale), invert, reverse,
                      stretch <FACTOR>, humanize <TICKS> <VEL> [LEN%], strum <TICKS> (negative: down),
                      arp <TICKS> up|down|updown|random, chop <PARTS>, join, ramp <FROM> <TO>,
                      spread <FACTOR> (under 1 compresses the velocities), length <TICKS>,
                      mute on|off, chance <PERCENT>, velrange <-127..127>.
                      For the drum machine: pitchoffset <-24..24> (semitones),
                      panoffset <-100..100>, decayoffset <-100..100> (-50 is half, 50 is double).
  generate <CLIP> <KIND> [ARGS] [from=POS] [to=POS] [add]  Fill the clip (or the range) with
                      new notes. The old notes in the range go away, except with `add`.
                      euclid <STEPS> <PULSES> <ROTATION> <PITCH> <STEP_TICKS>
                      chords <DEG,DEG,…> triad|seventh [inv=N] [oct=N] [len=TICKS]
                      melody <STEP_TICKS> <LOW> <HIGH> [rests=PERCENT] [seed=N]
                      bass <CHORD_CLIP> <STEP_TICKS> [oct=N]
  scale [<ROOT> <SCALE>|off]  Show or set the project scale, for example `scale a minor`.
  midiloop <CLIP> <START> <END>  Set the loop of a MIDI clip (positions from the clip start).
                      The end is the clip length.
  cropclip <CLIP>     Remove the part before the loop start of a MIDI clip.
  duploop <CLIP>      Copy the loop of a MIDI clip after its end: the loop gets twice as long.
  inserttime <CLIP> <POS> <TICKS>  Insert silence in a MIDI clip. `deletetime` removes time.
  exportmidi <CLIP> <PATH>  Write the clip as a standard MIDI file (.mid).
  exportsong <PATH>   Write the MIDI clips of the arrangement as one MIDI file (.mid):
                      one track for each MIDI track, with the tempo map.
  newclip <TRACK>:<SCENE> [BARS]  Put an empty MIDI clip into a slot. Without BARS
                      it has the length of its scene.
  captureslot <TRACK>:<SCENE>  Make a clip in an empty slot of the notes that you
                      played on the track while the transport ran.
  recslot <TRACK>:<SCENE> [BARS|open]  Launch the scene and record MIDI into an empty slot (after
                      a count-in from stop). It ends by itself after BARS, or after the length of
                      the scene. `recslot` on the same slot ends it at the next bar.
                      `open`: record until then, without a length and without the scene.
  cancelrec <TRACK>   Cancel the slot recording of a track: no clip comes of it.
  overdubclip <TRACK>:<SCENE>  Record the notes that you play into this MIDI clip only. The clip
                      plays. The same command ends the overdub.
  kit <TRACK> <PATH>  Load a drum kit file into the drum machine of a track.
  savekit <TRACK> <PATH>  Save the drum machine of a track as a kit file.
  step <CLIP> <PAD> <STEP> [VELOCITY]  Set a step of a drum clip (velocity 0 clears it).
  steps <CLIP>        Show the steps of a clip on a drum track.
  noterepeat <TRACK> <GRID|off>  Repeat the held live notes of a track at each
                      step of the grid (1/32 to 1/2) while the transport plays.
Automation (OWNER is a track like 3, a slot TRACK:SCENE for clip envelopes, a return
track like r1 or master; TARGET is volume, pan, mute, xfade (master), send:r1, d3:2
(device d3, parameter 2) or inst:4;
POS is on the timeline for a track, from the clip start for a slot):
  auto <OWNER>        Show the automation lanes and their points.
  autopoint <OWNER> <TARGET> <POS> <VALUE>  Add a point. A gain can be in dB (`-6db`).
  autodel <OWNER> <TARGET> <N>  Remove point N.
  autoclear <OWNER> [TARGET]    Remove the points of one lane or of all lanes.
  autorec on|off      Write automation from manual changes while the transport plays.
  reenable            Turn on again the lanes that a manual change turned off.
Session (SCENE is a scene number from 1):
  session             Show the clip slots: tracks are columns, scenes are rows.
  launch <TRACK> <SCENE>   Press a clip slot. The launch mode of the slot gives the effect.
                      Only session clips play then, the arrangement is silent.
  release <TRACK> <SCENE>  Release a clip slot (stops gate and repeat slots).
  scene [SCENE]       Launch all clips of a scene, or of the selected scene. The other
                      tracks are silent.
  selscene <SCENE>|up|down  Select a scene: the target of `scene` without a number.
  stopclip <TRACK>|all     Stop the session clip of a track or of all tracks: they are silent.
  arrangement         Stop all session clips and go back to the arrangement, at the song position.
  quant <Q>           Set the launch grid: none, 1/16, 1/8, 1/4, 1, 2 or 4 bars.
  addscene [NAME]     Add a scene at the bottom.
  insertscene <SCENE> Insert an empty scene at a position.
  dupscene <SCENE>    Put a copy of a scene and its clips below it.
  movescene <SCENE> <TO>   Move a scene and its clips to a position.
  removescene <SCENE> Remove a scene and its clips.
  renamescene <SCENE> <NAME>  Give a scene a new name.
  capture             Make a new scene below the selected scene from the clips that play.
  scenes              Show the scene settings and the clip launch settings.
  scenelength <SCENE> <BARS>|auto   The length of a scene: new clips and recordings get it
                      (1 to 128 bars). `auto` is the length of its longest clip.
  scenerepeats <SCENE> <TIMES>   How many times the scene plays in order and in the song.
  playlines [<SCENE>]|off  Play the scenes in order, from a scene or on from the scene that
                      plays: each one plays its length and its repeats. The last one stops
                      the playback. `off`: the scene that plays goes on in a loop.
  tosong all|<SCENE> [end|replace [nocopy]|<BAR>]  Copy all scenes or one scene into the arrangement,
                      with their repeats, a locator and their tempo: at the end (the default),
                      at a bar, or in place of the full arrangement. `replace` first keeps a copy
                      of the project, `replace nocopy` does not.
  sectiontoscene <SECTION>   Make a scene from a section of the song (from a locator to the next).
  scenetempo <SCENE> <BPM>|off   The tempo that a launch of the scene sets.
  samplewarp <TRACK> on|off|<BPM>  The sample of a sampler follows the project tempo
                      with its own tempo (on: from the name, the beat or the length).
  cue on|off|<DB>     The browser preview plays on the outputs 3 and 4 (headphones),
                      with a volume in dB. The output device needs 4 or more channels.
  scenesig <SCENE> <N/D>|off     The time signature that a launch of the scene sets.
  scenefollow <SCENE> <A> [B] [CHANCE%] [TIME]|off  Set the follow action of a scene.
                      A and B: none, stop, again, previous, next, first, last, any, other.
                      CHANCE%: the chance of A, for example 75% (default 100%). TIME: bars
                      (default 1, for example 0.25 or 2) or `linked` (the longest clip).
  slotfollow <TRACK> <SCENE> <A> [B] [CHANCE%] [TIME]|off  The same for a clip.
                      `linked` is the length of the clip.
  slotgrid <TRACK> <SCENE> <Q>|global  The launch grid of a clip (Q as for `quant`).
  slotlegato <TRACK> <SCENE> on|off    Start at the play position of the clip before it.
  slotvelocity <TRACK> <SCENE> <PERCENT>  How much the launch velocity sets the clip volume.
  copyslot <TRACK> <SCENE>   Copy a slot clip.
  pasteslot <TRACK> <SCENE>  Put the copied clip into a slot.
  dupslot <TRACK> <SCENE>    Put a copy of a slot clip into the next free slot under it.
  moveslot <TRACK> <SCENE> <TRACK> <SCENE> [copy]  Move (or copy) a clip to another slot.
  learnscene <SCENE>|selected|up|down  Connect the next MIDI button to a scene launch or
                      to the scene selection.
  loadslot <TRACK> <SCENE> <PATH>  Load an audio file into a clip slot. It fills its line.
  slotmode <TRACK> <SCENE> <MODE>  Set the launch mode: trigger, gate, toggle or repeat.
  slotloop <TRACK> <SCENE> on|off|fill|free|<N>  Repeat the slot clip, or play it one time (off).
                                   fill: to the line end. free: with its own length, until a
                                   stop. <N>: this many times in each pass of the line.
Mixer (CHANNEL is a track number, a return track such as `r1`, or `master`):
  mixer               Show the mixer: volume, pan, mute, solo and sends.
  meters              Show the peak and RMS levels of all channels.
  gain <CHANNEL> <GAIN>    Set the volume (0 to 4), or in dB, for example `gain 2 -6db`.
  pan <CHANNEL> <PAN>      Set the pan: -1 is left, 0 is center, 1 is right.
  mute <CHANNEL> on|off    Mute or unmute a channel.
  solo <CHANNEL> on|off    Solo a track or a return track.
  addreturn [NAME]         Add a return track.
  removereturn <RETURN>    Remove a return track, for example `removereturn r1`.
  send <TRACK> <RETURN> <GAIN> [pre|post]  Set a send level. The default is post-fader.
Effects (DEVICE is a device number such as `d3`; KIND is eq, compressor, delay, reverb, filter or utility):
  fx <CHANNEL>        Show the device chain of a channel with all parameters.
  addfx <CHANNEL> <KIND>   Add a device at the end of the chain of a channel.
  removefx <DEVICE>   Remove a device.
  movefx <DEVICE> <POSITION>  Move a device to a position in its chain (from 1).
  movefxto <DEVICE> <CHANNEL>  Move a device to the end of the chain of another channel.
  dupfx <DEVICE>      Put a copy of a device directly after it.
  copyfx <DEVICE>     Copy a device with its values.
  pastefx <CHANNEL>   Add the copied device at the end of the chain of a channel.
  favorite <DEVICE> <N>  Add parameter N of a plugin device to its favorites, or remove it.
  bypass <DEVICE> on|off   Turn the bypass of a device on or off.
  fxparam <DEVICE> <N> <VALUE>  Set parameter N of a device, for example `fxparam d2 1 -24` or `fxparam d2 5 50 %`.
  learnfx <DEVICE> <N>     Connect the next MIDI controller to parameter N of a device.
Racks (RACK is a rack device, for example `d3`, or a track with an instrument rack, for example `4`):
  rack <RACK>         Show the chains, the zones, the devices and the macro mappings of a rack.
  addchain <RACK>     Add a chain to a rack. A chain of an instrument rack gets a synth.
  removechain <RACK> <CHAIN>  Remove a chain (from 1) with its devices.
  chainfx <RACK> <CHAIN> <KIND>  Add a device at the end of a chain.
  chaininst <TRACK> <CHAIN> synth|classic|patch|sampler|none|<PLUGIN>  Set the instrument of a chain of an instrument rack. PLUGIN is a plugin ID from `plugins`.
  chainsample <TRACK> <CHAIN> <PATH>  Load an audio file into the sampler of a chain.
  chainzone <RACK> <CHAIN> keys|vel|sel <LOW> <HIGH>  Set a zone of a chain (0 to 127).
  chainvol <RACK> <CHAIN> <DB>  Set the volume of a chain.
  macro <RACK> <M> <DEVICE> <N>  Connect macro M (1 to 8) to parameter N of a device in the rack.
  group <DEVICE>      Put a device into a new rack at its place.
  padfx <TRACK> <PAD> <KIND>  Add a device to the chain of a drum pad (from 1).
  padmute <TRACK> <PAD> on|off   Mute or unmute a drum pad (1 to 16). `mixer` shows the pads.
  padsolo <TRACK> <PAD> on|off   Solo a drum pad: only the pads with a solo play.
  padclear <TRACK>    Turn off all mutes and solos of the drum pads of a track.
Listening (changes only what you hear, not the meters, the project or an export):
  dim on|off|<DB>     Make the output quieter, or set how much: 1 to 40 dB (12 at the start).
  mono on|off         Hear the sum of left and right on both sides.
  ref <FILE>          Choose a reference: a WAV, FLAC or MP3 file of at most 12 minutes.
  ref on|off          Hear the reference in place of the mix, at the loudness of the mix.
Browser (N is a number from `browse`):
  browse [WORDS]      Show the instruments, effects, plugins, presets, kits and samples that contain the words.
  additem <N> <TRACK>|new  Put entry N on a track (or on a new track): add, load or replace.
  previewitem <N>     Play a sample or the first sample of a kit once.
  stoppreview         Stop the preview.
  preview loudness on|off  Play all previews at one loudness, or each file with its own level.
  cand                Show the candidates: the entries that you put aside to compare them in the browser.
  cand add <N>|<KEY>  Add entry N, or the entry with a key (`sample:/kicks/a.wav`), to the candidates (at most 32).
  cand del <C>        Remove candidate C (its number in `cand`).
  cand clear          Remove all candidates.
CLAP and VST3 plugins (PLUGIN is a number from `plugins` or a plugin ID):
  plugins             Show the found plugins.
  pluginfolders       Show the VST3 folders and the CLAP folders with the number of plugins. Settings → Plugins changes them.
  rescan              Search the plugin folders again (see `pluginfolders`).
  addplugin <CHANNEL> <PLUGIN>  Add a plugin effect at the end of the chain of a channel.
  plugintrack <PLUGIN> [after <TRACK>]
                      Add a MIDI track with a plugin instrument. The keys play it.
  window <DEVICE>|<TRACK>  Open the window of a plugin effect or of a plugin instrument.
  presets <DEVICE>|<TRACK>  Show the presets of an effect or of an instrument.
  isolate <DEVICE>|<TRACK> on|off  Run a plugin in its own process (a crash does not stop Sounder).
  restartplugin <DEVICE>|<TRACK> [defaults]  Start a crashed plugin process again with the last state, or with the default values.
  dropouts <DEVICE>|<TRACK>  Show the late blocks (dropouts) of a plugin in its own process.
  preset <DEVICE>|<TRACK> <N>  Load preset N of the list.
  savepreset <DEVICE>|<TRACK> <NAME>  Save the device state as a user preset.
  importsyx <TRACK> <FILE>  Import a SysEx voice or bank as FM6 presets and load the first voice.
  exportsyx <TRACK> <FILE>  Save the voice of an FM6 track as a SysEx file.
  vstpreset <DEVICE>|<TRACK> load|save <FILE>  Load or save a .vstpreset file of a VST3 plugin.
MIDI (a MIDI track plays its MIDI input when the keys play it or when it is armed, or always
with `monitor in`):
  keystrack <TRACK>   Let the keys (`note`, the MIDI inputs) play a MIDI track. It is not armed.
  miditrack synth|classic|patch|sampler|drums|rack|none [after <TRACK>]
                      Add a MIDI track with an instrument (or none). The keys play it.
                      With `after` it goes next to the track, into the same group.
                      `classic` is the first synth of Sounder.
  instrument <TRACK> synth|classic|patch|sampler|drums|rack|none
                      Replace or remove the instrument of a MIDI track.
  convertsynth <TRACK>  Change the classic synth of a track into the new synth with the same sound.
  mididevices         Show the MIDI ports with their numbers and the open ports.
  midiin <N> [off]    Open MIDI input port N, or close it. `midiin off` closes all inputs.
  midiout <N> [off]   Open MIDI output port N, or close it. `midiout off` closes all outputs.
  arm <TRACK> on|off  Arm a track for recording. More than one track can be armed.
  monitor <TRACK> in|auto|off  Play the input (MIDI or input channels) always, when armed
                      (or when the keys play the track), or never.
  midiroute <TRACK> in all|keyboard|<N> [CH|all|mpe]   Set the MIDI input port and channel.
                      `mpe`: an MPE controller (channel 1 for all notes, 2 to 16 one note each).
  midiroute <TRACK> out off|all|<N> [CH|mpe]       Set the MIDI output port and channel (mpe: a channel per note).
  sendout <TRACK> on|off   Send the MIDI events of a track to all output ports on channel 1.
  clock <N> on|off    Send the MIDI clock to output port N.
  follow <N>|off      Follow the MIDI clock of input port N: tempo, start, stop, position.
  note <PITCH> [VEL]  Start a note on the computer keyboard input, for example `note 60 100`.
  noteoff <PITCH>     End a note on the computer keyboard input.
  bend <VALUE>        Send a pitch bend from -8192 to 8191 on the computer keyboard input.
  cc <N> <VALUE>      Send controller N (for example 1: mod wheel, 64: sustain) with a value.
  overdub on|off      Record the MIDI input of the armed tracks into the session clips that play.
                      With no armed MIDI track, the keys track records.
  record <TRACK> <SCENE> [BARS|open]  The same as `recslot`. `launch` on the slot ends it too.
  recquant <Q>        Set the record quantization: none, 1/16, 1/8, 1/4, 1, 2 or 4.
  params <TRACK>      Show the instrument parameters of a MIDI track.
  param <TRACK> <N> <VALUE>  Set instrument parameter N, for example `param 3 4 800`.
  mod <TRACK>         Show the Mod kit routes of the Synth v2 of a track.
  mod <TRACK> add <SOURCE> <PARAM> <AMOUNT> [OPTIONS]
                      Add a route, for example `mod 3 add \"LFO 1\" \"Filter 1 cutoff\" 0.4`.
                      Options: bipolar, unipolar, curve=C, aux=SOURCE, aux=off, on, off.
  mod <TRACK> set <N> [amount=A] [OPTIONS]  Change route N.
  mod <TRACK> remove <N>  Remove route N and the routes on its amount.
  wavetable <TRACK>   Show the user wavetables and remap curves of the Synth v2 of a track.
  wavetable <TRACK> <OSC> import <PATH> [frames=N|cut=N]
                      Import a WAV file as the table of oscillator OSC (1 to 3). The
                      oscillator plays it at once. Without a form: the `clm` frame size,
                      frames of 2048, one cycle of 256 to 4096 samples, else 64 frames
                      cut from the sample at its pitch. frames=N: frames of N samples.
                      cut=N: N frames cut from the sample.
  wavetable <TRACK> <OSC> clip <CLIP> [frames=N|cut=N]
                      Make the table of oscillator OSC from audio clip CLIP (for example c3).
  wavetable <TRACK> <OSC> clear      Remove the table of oscillator OSC.
  wavetable <TRACK> <OSC> remap <X:Y,X:Y...>|off  Set the curve of the Remap warp.
  wavetable <TRACK> <OSC> factory [NAME]
                      Put a factory table on oscillator OSC. Without a name: the list.
  wavetable <TRACK> <OSC> formula \"<EXPR>\" [frames=N|frame=N]
                      Fill the table with a formula: x is the phase (0 to 1), y the
                      frame position (0 to 1), for example \"sin(2*pi*x)*(1-y)+(2*x-1)*y\".
                      Functions: sin cos tan abs sign floor min max pow exp log sqrt
                      select, names pi e rand, operators + - * / % ^ < <= > >= == !=
                      && || ! and c ? a : b. frames=N: a new table of N frames (default
                      64, 1 if the formula has no y). frame=N: change frame N only.
  wavetable <TRACK> <OSC> morph crossfade|spectral [keys=1,8,...] [frames=N]
                      Keep the key frames (default: all) and make the frames between
                      them. frames=N: the new number of frames (default: the same).
  wavetable <TRACK> <OSC> normalize|dc  Bring each frame to a peak of 1, or remove its DC.
  wavetable <TRACK> <OSC> frame add|copy|remove <N>  Add a sine after frame N, copy
                      frame N or remove it.
  wavetable <TRACK> <OSC> stretch <AMOUNT>  Stretch the distances between the harmonics
                      (-0.5 to 3) from 0 on the first frame to AMOUNT on the last frame.
  route <TRACK>       Show the voice route of the Synth v2 of a track: the links, the order
                      of the nodes and the links that read the frame before (feedback).
  route <TRACK> preset serial|parallel|fx  Put a ready route: classic serial, parallel,
                      or filter into FX (filter 1, filter 2, FX 1, FX 2).
  route <TRACK> link <FROM> <TO> [LEVEL]  Link two nodes (level -2 to 2, default 1).
                      Nodes: osc1 osc2 osc3 sub noise ring filter1 filter2 fx1 fx2 fx3
                      fx4 out. A link into an oscillator modulates its phase. Set the
                      inserts with `param`: \"FX 1 type\" (Soft drive, Hard drive, Tube
                      drive, Fold, Crush, Comb, Shift, Ring, Delay, Formant) and so on.
  route <TRACK> unlink <FROM> <TO>  Remove a link. No links: the fixed flow.
  route <TRACK> response <1|2> <X:Y,...>|off  Set the response of the \"Drawn\" type of
                      a filter: x from 4 octaves below to 4 above the cutoff, y from
                      -24 dB to +24 dB (0.5 is 0 dB).
  patch <TRACK>|<DEVICE>  Show the patch of a Sounder Patch instrument (track) or effect
                      (device, for example d4): the modules with their ports and values,
                      the cables and the compile errors. `miditrack patch` and
                      `addfx <CHANNEL> patchfx` add a Sounder Patch.
  patch <OWNER> kinds  Show the module kinds with their ports and parameters.
  patch <OWNER> add <KIND> [in <PATH>] [name=NAME]  Add a module (into the sub-patch at
                      PATH, for example `in 5`). A module path is an ID, or IDs with /
                      for a module in a sub-patch (`5/2`).
  patch <OWNER> remove <PATH>  Remove a module and its cables.
  patch <OWNER> connect <PATH>.<OUT> <PATH>.<IN>  Connect two ports (names or numbers),
                      for example `patch 2 connect 1.Pitch 3.Pitch`. More cables into one
                      input add up. A cable loop gets one block of delay.
  patch <OWNER> disconnect <PATH>.<IN> [<PATH>.<OUT>]  Remove the cables into an input.
  patch <OWNER> set <PATH> <PARAM> <VALUE>  Set a parameter (name or number) to a number
                      or a step name, for example `patch 2 set 3 Wave square`.
  patch <OWNER> code <PATH> \"<CODE>\"  Set the code of a Core module, for example
                      \"in x; out y; state s; s = s + (x - s) * 0.1; y = s;\".
  patch <OWNER> name <PATH> <NAME>  Name a module (a sub-patch port takes the name).
  patch <OWNER> voicing <PATH> auto|mono|poly  Run a module once for all voices or once
                      for each voice. Auto: for each voice if a voice signal comes in.
  patch <OWNER> voices <N>  Set the number of voices of an instrument (1 to 32).
  patch <OWNER> knob <N> <NAME>  Name panel knob N (1 to 16, the device parameters).
  patch <OWNER> load <FILE>|factory:<NAME>  Load a .sounderpatch file or a factory patch
                      (factory:Classic subtractive, factory:Dub delay). Quotes are optional.
  patch <OWNER> save <FILE>  Save the patch as a .sounderpatch file.
  patch <OWNER> clear  Put an empty patch.
  patch <OWNER> arrange  Put the modules in columns in the order of the signal.
  patch <OWNER> panel  Show the items of the panel (the face of the device).
  patch <OWNER> panel add knob|slider|button <KNOB> [at C,R]  Add a control of panel
                      knob KNOB (1 to 16) at column C and row R, or at the first free place.
  patch <OWNER> panel add value|scope <PATH>.<OUT> [at C,R]  Add a display of a module
                      output, for example `panel add scope 5.1`.
  patch <OWNER> panel add label \"<TEXT>\" [at C,R]  Add a text.
  patch <OWNER> panel move <N> <C>,<R> [<W>x<H>]  Move panel item N, and size it.
  patch <OWNER> panel remove <N>|clear  Remove panel item N, or all items.
  patch <TRACK> sample <N> <FILE>|clip <CLIP>|clear  Load an audio file or the file of
                      an audio clip into sample N (1 to 8) for the granular modules.
  synthfx <TRACK>     Show the effect chain of the Synth v2 of a track: the order, the
                      effects that are on and the numbers of their knobs for `param`.
  synthfx <TRACK> order <FX>...  Put these effects first in this order (hyper, distortion,
                      flanger, phaser, chorus, delay, compressor, reverb, eq, filter).
  synthfx <TRACK> on|off <FX>  Turn an effect of the chain on or off.
  mod <TRACK> lfo|env|lane <N> <NAME=VALUE>...  Change LFO 3 to 8, Env 4 to 6 or
                      lane 1 to 4, for example `mod 3 lfo 3 rate=4 shape=square`.
                      LFO: rate (Hz), sync (quarter notes, 0 is free), mode
                      (retrigger, free, oneshot, envelope), phase, delay, rise,
                      sustain, shape (sine, triangle, saw, ramp, square), points
                      (x:y, x:y:curve or x:y:step, with commas).
                      Env: delay, attack, hold, decay, sustain, release,
                      attack_curve, decay_curve, release_curve.
                      Lane: steps (values with commas), length, sync, rate,
                      retrigger (on, off), glide (on, off).
  sample <TRACK>[:<PAD>] <PATH>  Load a sample into the sampler of a track, or into
                           a drum machine pad (1 to 16).
  totimeline <TRACK> <SCENE> <BAR> [TIMES]  Copy a slot clip to the timeline.
  learn <TRACK> <N>   Connect the next MIDI controller to instrument parameter N.
  learn off           Stop the wait of MIDI learn.
  learned             Show the MIDI learn connections.
Key map and control:
  mapkey <KEY> scene <SCENE>|selected|up|down  Connect a computer key to a scene button.
  mapkey <KEY> slot <TRACK> <SCENE>   Connect a key to the launch of a clip slot.
  mapkey <KEY> mute|solo <CHANNEL>    Connect a key to the mute or the solo of a channel.
  mapkey <KEY> fx <DEVICE> <N>        Connect a key to parameter N of a device (lowest
                      and highest value). KEY is a key name, for example `Q` or `F5`.
  unmapkey <KEY>      Remove the mappings of a key.
  keys                Show the key mappings.
  presskey <KEY>      Act as if the key was pressed in the window.
  tap                 One tap of tap tempo. Tap two or more times in the beat.
  history [STEPS]     Show the undo history, or go back (negative) or forward (positive).
  templates           Show the project templates.
  savetrack <TRACK> <NAME>  Save a track without its clips as a track preset (browser: Tracks).
  savetemplate <NAME> Save the project as a template. `Default` starts each new project.
  template <N>        Start a new project from template N.
Test tone:
  freq <HZ>           Set the tone frequency (20 to 20000 Hz).
  vol <GAIN>          Set the tone volume (0 to 1). `vol 0` turns the tone off.
  vol <DB>db          Set the tone volume in dB, for example `vol -12db`.
Project (a project file has the extension .sounder):
  project             Show the project file and tell if there are unsaved changes.
  note <TEXT>         Park an idea: add a text note to the project. With numbers only, `note` plays
                      a note (see MIDI).
  notes               Show the text notes of the project with their numbers, and the last work.
  notedone <N>        Set text note N to done.
  notedel <N>         Remove text note N.
  save [PATH]         Save the project, or save it to a new file.
  open <PATH>         Open a project file.
  new                 Start a new empty project.
  collect <PATH>      Copy all audio files into the `audio` folder next to PATH, then save to PATH.
  export [wav|flac|mp3] [16|24|32f] [128|192|256|320|v0|v2] [44.1k|48k] [all|loop|A-B]
         [dither] [tail=SECONDS] [stems|session] [title=T] [artist=A] [album=B]
         [margin=DB] [lufs=LUFS] [tp=DBTP] <PATH>
                      Render the arrangement (all), the loop range or bars A to B. The file
                      type word or the path extension `.wav`, `.flac` or `.mp3` gives the
                      file type. The default is 24-bit, all, a tail of 2 seconds. `dither`
                      adds TPDF dither to 16 and 24 bits. `stems` makes one file for each
                      track, `session` one file for each clip of the Session view.
                      MP3: the bit rate (default 320 kbps, `v0` and `v2` are VBR), the
                      sample rate (default 44.1k, MP3 only: WAV and FLAC use the rate of
                      the audio engine) and the tags. Put a tag with spaces in
                      quotes: artist=\"The Band\". The title of the mix is the project name
                      if not set. The file has the tempo and the key of the project.
                      The answer gives the true peak of the decoded MP3. The encoder can
                      put it over the limiter ceiling: `margin=0.5` sends the mix 0.5 dB
                      lower into the encoder (0 to 6 dB).
                      Loudness: `lufs=-9` brings the mix to -9 LUFS (-36 to -3) with one gain
                      for the full file, `tp=-1` is the limit of the true peak in dBTP (-12 to
                      0, the default is -1). The true peak wins: the answer tells how much
                      loudness is missing. Stems get the gain of the mix. Not with `margin=`
                      or `session`.
  missing             Show the audio files that the last load did not find.
  relink <N> <PATH>   Use another file for missing file N.
  skip                Forget the missing files. Their clips stay silent.
  recover             Open the autosave after a crash.
  discard             Delete the autosave after a crash.
Other:
  peak                Show the peak level since the last `peak` command.
  info                Show the output device and the stream format.
  cpu                 Show the CPU load of the engine, each track and each device, with the device peaks.
  devices             Show the output devices.
  help                Show this text.
  quit                Stop Sounder.";

/// The longest loop in bars.
const MAX_LOOP_BARS: u64 = 1_000;

/// The highest channel or send gain in dB.
const MAX_CHANNEL_GAIN_DB: f32 = 12.0;

/// A console command.
#[derive(Debug, Clone, PartialEq)]
pub enum ConsoleCommand {
    /// Start to play.
    Play,
    /// Stop, or go to the start if already stopped.
    Stop,
    /// Go to the start of a bar. Bars start at 1.
    Goto(u64),
    /// Show the position, the tempo and the loop.
    Position,
    /// Set the tempo in BPM.
    Tempo(f64),
    /// Set the time signature.
    Signature(TimeSignature),
    /// Set the loop range in bars and turn the loop on.
    Loop {
        /// The first bar of the loop. Bars start at 1.
        start_bar: u64,
        /// The loop length in bars.
        bars: u64,
    },
    /// Turn the loop on or off.
    LoopEnabled(bool),
    /// Turn the metronome on or off.
    Metronome(bool),
    /// Load an audio file into a new track.
    Load(PathBuf),
    /// Show the tracks.
    Tracks,
    /// Add an empty audio track.
    AudioTrack(Option<TrackId>),
    /// Put a copy of a track after it.
    DuplicateTrack(TrackId),
    /// Give a track a new name.
    Rename(TrackId, String),
    /// Put tracks into a new group track.
    GroupTracks(Vec<TrackId>),
    /// Remove a group track.
    Ungroup(TrackId),
    /// Fold or unfold a group track.
    Fold(TrackId, bool),
    /// Send the output of a track to the master (`None`) or a track.
    Output(TrackId, Option<TrackId>),
    /// Set or remove the audio input of a track.
    Input(TrackId, Option<sounder_model::AudioInput>),
    /// Take the master output as the audio input of a track (resampling), or stop it.
    Resample(TrackId, bool),
    /// Set or remove the side-chain input of a device.
    Sidechain(DeviceId, Option<sounder_model::Sidechain>),
    /// Set the track delay in milliseconds.
    TrackDelay(TrackId, f32),
    /// Assign a track to a side of the crossfader.
    Crossfade(TrackId, sounder_model::Crossfade),
    /// Move the crossfader.
    Crossfader(f32),
    /// Move a track to a position (0 is the first).
    MoveTrack(TrackId, usize),
    /// Render a track into audio.
    Render(TrackId, crate::controller::RenderMode),
    /// Render a range of tracks into audio: the tracks, the range, "in place"
    /// and the tail.
    BounceRange(Vec<TrackId>, ExportRange, bool, bool),
    /// Put the original track back in place of a frozen track.
    Unfreeze(TrackId),
    /// Show the routing of all tracks.
    Routing,
    /// Remove a track.
    Remove(TrackId),
    /// Set the volume of a mixer channel as a linear gain.
    Gain(ChannelTarget, f32),
    /// Set the pan of a mixer channel: -1 to 1.
    Pan(ChannelTarget, f32),
    /// Mute or unmute a mixer channel.
    Mute(ChannelTarget, bool),
    /// Solo or unsolo a mixer channel.
    Solo(ChannelTarget, bool),
    /// Add a return track with a name. An empty name gives a default name.
    AddReturn(String),
    /// Remove a return track.
    RemoveReturn(ReturnId),
    /// Set a send from a track to a return track.
    Send {
        /// The track.
        track: TrackId,
        /// The return track.
        target: ReturnId,
        /// The send level as a linear gain.
        level: f32,
        /// Tells if the send is pre-fader.
        pre_fader: bool,
    },
    /// Show the device chain of a channel.
    Fx(ChannelTarget),
    /// Add a device at the end of the chain of a channel.
    AddFx(ChannelTarget, DeviceKind),
    /// Remove a device.
    RemoveFx(DeviceId),
    /// Move a device to a position (from 0) in its chain.
    MoveFx(DeviceId, usize),
    /// Move a device to the end of the chain of a channel.
    MoveFxTo(DeviceId, ChannelTarget),
    /// Put a copy of a device directly after it.
    DupFx(DeviceId),
    /// Copy a device.
    CopyFx(DeviceId),
    /// Add the copied device at the end of the chain of a channel.
    PasteFx(ChannelTarget),
    /// Add a plugin parameter (device, parameter index) to the favorites, or remove it.
    Favorite(DeviceId, usize),
    /// Turn the bypass of a device on or off.
    Bypass(DeviceId, bool),
    /// Show the chains of a rack.
    Rack(RackOwner),
    /// Add a chain to a rack.
    AddChain(RackOwner),
    /// Remove a chain (index from 0) of a rack.
    RemoveChain(RackOwner, usize),
    /// Add a device at the end of a chain (index from 0) of a rack.
    ChainFx(RackOwner, usize, DeviceKind),
    /// Change a zone or the volume of a chain (index from 0) of a rack.
    ChainSet(RackOwner, usize, ChainChange),
    /// Set the built-in instrument of a chain (index from 0) of the instrument rack of a track.
    ChainInstrument(TrackId, usize, Option<InstrumentKind>),
    /// Put an instrument plugin (plugin ID) into a chain of the instrument rack of a track.
    ChainPlugin(TrackId, usize, String),
    /// Load an audio file into the sampler of a chain of the instrument rack of a track.
    ChainSample(TrackId, usize, PathBuf),
    /// Connect a macro (from 0) of a rack to a device parameter.
    Macro(RackOwner, usize, DeviceId, usize),
    /// Put a device into a new rack.
    Group(DeviceId),
    /// Add a device to the chain of a drum pad (index from 0).
    PadFx(TrackId, usize, DeviceKind),
    /// Mute or unmute a drum pad (index from 0).
    PadMute(TrackId, usize, bool),
    /// Solo or unsolo a drum pad (index from 0).
    PadSolo(TrackId, usize, bool),
    /// Turn off all mutes and solos of the drum pads of a track.
    PadClear(TrackId),
    /// Set a device parameter (device, parameter index, value).
    FxParam(DeviceId, usize, String),
    /// Connect the next MIDI controller to a device parameter.
    LearnFx(DeviceId, usize),
    /// Show the found plugins.
    Plugins,
    /// Show the plugin folders of the settings.
    PluginFolders,
    /// Search the plugin folders again.
    Rescan,
    /// Add a plugin effect to a channel (plugin number or ID).
    AddPlugin(ChannelTarget, String),
    /// Add a MIDI track with a plugin instrument (plugin number or ID).
    PluginTrack(String, Option<TrackId>),
    /// Open the window of the plugin of a device.
    DeviceWindow(DeviceId),
    /// Open the window of the plugin instrument of a track.
    InstrumentWindow(TrackId),
    /// Show the presets of a device or an instrument.
    Presets(PluginOwner),
    /// Run a plugin in its own process or in the Sounder process.
    Isolate(PluginOwner, bool),
    /// Start a crashed plugin process again.
    RestartPlugin(PluginOwner),
    /// Start a plugin again with the default values and no state.
    RestartPluginDefaults(PluginOwner),
    /// Show the dropouts of a plugin in its own process.
    Dropouts(PluginOwner),
    /// Load a preset (a number from 1 in the preset list) into a plugin.
    Preset(PluginOwner, usize),
    /// Save the state of a plugin as a user preset with a name.
    SavePreset(PluginOwner, String),
    /// Import the voices of a SysEx file as FM6 presets and load the first voice.
    ImportSysex(PluginOwner, PathBuf),
    /// Export the voice of an FM6 plugin as a SysEx file.
    ExportSysex(PluginOwner, PathBuf),
    /// Load (`true`) or save (`false`) a `.vstpreset` file of a VST3 plugin.
    VstPreset(PluginOwner, bool, PathBuf),
    /// Show the browser entries that contain all words of the text (all for an empty text).
    Browse(String),
    /// Put browser entry N (from 1) on a track, or on a new track (`None`).
    AddItem(usize, Option<TrackId>),
    /// Play browser entry N (from 1) once: a sample or a kit.
    PreviewItem(usize),
    /// Stop the preview.
    StopPreview,
    /// Play all previews at one loudness, or each file with its own level.
    PreviewLoudness(bool),
    /// Show the candidates.
    Candidates,
    /// Add a browser entry to the candidates: its number (from 1) or its key.
    AddCandidate(String),
    /// Remove candidate N (from 1).
    RemoveCandidate(usize),
    /// Remove all candidates.
    ClearCandidates,
    /// Show the mixer.
    Mixer,
    /// Show the meters.
    Meters,
    /// Show the timeline clips.
    Clips,
    /// Load an audio file into a new clip on a track.
    AddClip(TrackId, BarPosition, PathBuf),
    /// Move a clip, and to another track if `Some`.
    Move(ClipId, BarPosition, Option<TrackId>),
    /// Move the start (`true`) or the end (`false`) of a clip.
    Trim(ClipId, bool, BarPosition),
    /// Split a clip.
    Split(ClipId, BarPosition),
    /// Put a copy of a clip directly after it.
    Duplicate(ClipId),
    /// Copy a clip.
    Copy(ClipId),
    /// Put the copied clip on a track.
    Paste(TrackId, BarPosition),
    /// Remove a clip from the timeline.
    Delete(ClipId),
    /// Repeat the clip content for a number of bars, or play it one time (`None`).
    ClipLoop(ClipId, Option<u64>),
    /// Turn warp on with the original tempo in BPM, or off (`None`).
    Warp(ClipId, Option<f64>),
    /// An audio edit, a take or a recording setting.
    Edit(EditCommand),
    /// A song edit: locators, the tempo map, grooves, curves, clip selections.
    Song(SongCommand),
    /// Show the notes of a MIDI clip.
    Notes(ClipRef),
    /// Add a note to a MIDI clip.
    AddNote {
        /// The clip.
        clip: ClipRef,
        /// The start from the clip start.
        start: BarPosition,
        /// The length in ticks.
        length: f64,
        /// The MIDI note number.
        pitch: u8,
        /// The velocity.
        velocity: u8,
    },
    /// Remove a note (index from 0) of a MIDI clip.
    DeleteNote(ClipRef, usize),
    /// Quantize the notes of a MIDI clip: grid, strength from 0 to 1, swing from 0 to 1, note ends too.
    Quantize(ClipRef, Quantization, f32, f32, bool),
    /// Show the automation lanes of a track or a slot.
    Automation(AutomationOwner),
    /// Add an automation point.
    AutoPoint(AutomationOwner, AutomationTarget, BarPosition, String),
    /// Remove an automation point (index from 0).
    AutoDelete(AutomationOwner, AutomationTarget, usize),
    /// Remove the points of one lane or of all lanes.
    AutoClear(AutomationOwner, Option<AutomationTarget>),
    /// Turn the automation recording on or off.
    AutoRecord(bool),
    /// Turn on again the overridden lanes.
    Reenable,
    /// Undo the last edit.
    Undo,
    /// Do the last undone edit again.
    Redo,
    /// Start or stop the arrangement recording.
    ArrangementRecord(bool),
    /// Show the clip slots.
    Session,
    /// Press a clip slot (track, scene index).
    LaunchSlot(TrackId, usize),
    /// Release a clip slot (track, scene index).
    ReleaseSlot(TrackId, usize),
    /// Launch a scene (scene index), or the selected scene (`None`).
    LaunchScene(Option<usize>),
    /// Select a scene (index), or move the selection (up -1, down 1).
    SelectScene(SceneChoice),
    /// Insert an empty scene at a position (scene index).
    InsertScene(usize),
    /// Copy a scene with its clips (scene index).
    DuplicateScene(usize),
    /// Move a scene (from, to).
    MoveScene(usize, usize),
    /// Remove a scene (scene index).
    RemoveScene(usize),
    /// Give a scene a new name.
    RenameScene(usize, String),
    /// Make a scene from the clips that play.
    CaptureScene,
    /// Show the scene settings and the clip launch settings.
    Scenes,
    /// Set the length of a scene in bars, or `None` for its longest clip.
    SceneBars(usize, Option<u32>),
    /// Set how many times a scene plays in order and in the song.
    SceneRepeats(usize, u32),
    /// Play the scenes in order from a scene, or on from the scene that plays.
    PlayLines(Option<usize>),
    /// End the order of the scenes: the scene that plays goes on in a loop.
    LeaveLineOrder,
    /// Copy scenes into the arrangement.
    ToSong(GridPart, ArrangePlace),
    /// Make a scene from a section of the song (section index).
    SectionToLine(usize),
    /// Set the tempo of a scene, or none.
    SceneTempo(usize, Option<f64>),
    /// Set the original tempo of the first sample of a sampler (it follows
    /// the project tempo), or turn its warp off (`None`).
    SampleWarp(TrackId, Option<f64>),
    /// Turn the warp of the first sample of a sampler on with its own tempo.
    SampleWarpOn(TrackId),
    /// Turn the cue output on with a volume in dB, or off (`None`).
    Cue(Option<f32>),
    /// Turn "Dim" on or off.
    Dim(bool),
    /// Set the level of "Dim" in dB (under 0) and turn it on.
    DimLevel(f32),
    /// Turn "Mono" on or off.
    Mono(bool),
    /// Choose the reference file.
    ReferenceFile(PathBuf),
    /// Play the reference in place of the mix, or the mix.
    Reference(bool),
    /// Set the time signature of a scene, or none.
    SceneSignature(usize, Option<TimeSignature>),
    /// Set the follow action of a scene, or none.
    SceneFollow(usize, Option<FollowSpec>),
    /// Set the follow action of a slot clip, or none.
    SlotFollow(TrackId, usize, Option<FollowSpec>),
    /// Set the launch grid of a slot clip, or the global grid (`None`).
    SlotGrid(TrackId, usize, Option<Quantization>),
    /// Turn legato of a slot clip on or off.
    SlotLegato(TrackId, usize, bool),
    /// Set the velocity amount of a slot clip (0 to 1).
    SlotVelocity(TrackId, usize, f32),
    /// Copy a slot clip.
    CopySlot(TrackId, usize),
    /// Put the copied clip into a slot.
    PasteSlot(TrackId, usize),
    /// Put a copy of a slot clip into the slot below.
    DuplicateSlot(TrackId, usize),
    /// Move a clip to another slot (from, to, copy).
    MoveSlot((TrackId, usize), (TrackId, usize), bool),
    /// Connect the next MIDI button to a scene target.
    LearnScene(SceneChoice),
    /// Stop the session clip of a track, or of all tracks for `None`.
    StopClip(Option<TrackId>),
    /// Stop all session clips and play the arrangement again.
    BackToArrangement,
    /// Set the launch grid.
    Quantization(Quantization),
    /// Add a scene with a name. An empty name gives a default name.
    AddScene(String),
    /// Load an audio file into a clip slot (track, scene index).
    LoadSlot(TrackId, usize, PathBuf),
    /// Set the launch mode of a clip slot (track, scene index).
    SlotMode(TrackId, usize, LaunchMode),
    /// Set if a slot clip repeats (track, scene index).
    SlotLoop(TrackId, usize, SlotLoop),
    /// Add a MIDI track with an instrument, or without one (`None`).
    MidiTrack(Option<InstrumentKind>, Option<TrackId>),
    /// Replace the instrument of a MIDI track, or remove it (`None`).
    Instrument(TrackId, Option<InstrumentKind>),
    /// Change the classic synth of a track into the synth version 2.
    ConvertSynth(TrackId),
    /// Show the MIDI ports.
    MidiDevices,
    /// Open (`true`) or close MIDI input port N (from 0). `None` closes all inputs.
    MidiIn(Option<usize>, bool),
    /// Open (`true`) or close MIDI output port N (from 0). `None` closes all outputs.
    MidiOut(Option<usize>, bool),
    /// Arm or disarm a track.
    Arm(TrackId, bool),
    /// Set when a MIDI track plays its MIDI input.
    Monitor(TrackId, Monitor),
    /// Set the MIDI input of a track: the port, the channel (from 0, `None`
    /// for all) and the MPE switch.
    InputRoute(TrackId, PortChoice, Option<u8>, bool),
    /// Set the MIDI output of a track: the port (`None` for off), the channel (from 0) and MPE.
    OutputRoute(TrackId, Option<PortChoice>, u8, bool),
    /// Send the MIDI events of a track to all output ports on channel 1, or stop it.
    SendOut(TrackId, bool),
    /// Send the MIDI clock to output port N (from 0), or stop it.
    Clock(usize, bool),
    /// Follow the MIDI clock of input port N (from 0), or stop the follow.
    Follow(Option<usize>),
    /// Send a controller value on the computer keyboard input.
    Control(ControlKind, u16),
    /// Turn the overdub on or off.
    Overdub(bool),
    /// Make each note of a MIDI clip end at the next note.
    Legato(ClipRef),
    /// Move the notes of a MIDI clip by chance: at most the ticks, at most the velocity.
    Humanize(ClipRef, f64, u8),
    /// Change notes of a MIDI clip with a tool: all notes (`None`) or the
    /// notes with these indices (from 0).
    Transform(ClipRef, NoteTool, Option<Vec<usize>>),
    /// Fill a MIDI clip with generated notes: in the range (`None`: the whole
    /// clip), and with the old notes in the range kept (`true`) or removed.
    Generate(
        ClipRef,
        Generator,
        Option<BarPosition>,
        Option<BarPosition>,
        bool,
    ),
    /// Show the project scale (`None`), or set it (`Some(None)` is no scale).
    Scale(Option<Option<ProjectScale>>),
    /// Set the loop of a MIDI clip: start and end from the clip start.
    MidiLoop(ClipRef, BarPosition, BarPosition),
    /// Remove the part before the loop start of a MIDI clip.
    CropClip(ClipRef),
    /// Copy the loop of a MIDI clip after its end.
    DuplicateLoop(ClipRef),
    /// Insert silence (positive ticks) or delete time (negative) at a position of a MIDI clip.
    ShiftTime(ClipRef, BarPosition, f64),
    /// Write a MIDI clip as a MIDI file.
    ExportMidi(ClipRef, PathBuf),
    /// Write the MIDI clips of the arrangement as one MIDI file.
    ExportSong(PathBuf),
    /// Load a drum kit file into the drum machine of a track.
    LoadKit(TrackId, PathBuf),
    /// Save the drum machine of a track as a kit file.
    SaveKit(TrackId, PathBuf),
    /// Put an empty MIDI clip into a slot (track, scene index).
    NewClip(TrackId, usize, Option<u32>),
    /// Make a clip in a slot of the notes that its track played (track, scene index).
    CaptureMidiToSlot(TrackId, usize),
    /// Record into an empty slot (track, scene index), or end the recording of the slot.
    RecordSlot(TrackId, usize, RecordLength),
    /// Cancel the slot recording of a track.
    CancelRecord(TrackId),
    /// Start the overdub of the MIDI clip in a slot (track, scene index), or end it.
    OverdubClip(TrackId, usize),
    /// Let the keys play a MIDI track without the arm.
    KeysTrack(TrackId),
    /// Set or clear a step of the step view (clip, pad index, step index, velocity or 0).
    Step(ClipRef, usize, usize, u8),
    /// Show the steps of a clip on a drum track.
    Steps(ClipRef),
    /// Turn the note repeat of a track on with a step in ticks, or off (`None`).
    NoteRepeat(TrackId, Option<f64>),
    /// Start a note on the keys track and the armed tracks (pitch, velocity).
    Note(u8, u8),
    /// End a note on the keys track and the armed tracks.
    NoteOff(u8),
    /// Record MIDI into an empty slot (track, scene index).
    Record(TrackId, usize, RecordLength),
    /// Set the record quantization.
    RecordQuantization(Quantization),
    /// Show the instrument parameters of a track.
    Params(TrackId),
    /// Set an instrument parameter (track, parameter index, value).
    Param(TrackId, usize, String),
    /// Show or change the Mod kit routes of the instrument of a track.
    Mod(TrackId, ModCommand),
    /// Show or change the user wavetables of the Synth v2 of a track.
    Wavetable(TrackId, WavetableCommand),
    /// Show or change the voice route of the Synth v2 of a track.
    Route(TrackId, RouteCommand),
    /// Show or change the effect chain of the Synth v2 of a track.
    SynthFx(TrackId, SynthFxCommand),
    /// Show or change the patch of a Sounder Patch instrument or effect.
    Patch(crate::controller::PatchOwner, PatchCommand),
    /// Load a sample into the sampler of a track (index 0) or into a drum pad.
    Sample(TrackId, usize, PathBuf),
    /// Copy a MIDI slot clip to the timeline (track, scene index, bar, repeats).
    ToTimeline(TrackId, usize, u64, u32),
    /// Connect the next MIDI controller to an instrument parameter (track, parameter index).
    Learn(TrackId, usize),
    /// Stop the wait of MIDI learn.
    LearnOff,
    /// Show the MIDI learn connections.
    Learned,
    /// Connect a computer key to a target.
    MapKey(String, LearnTarget),
    /// Remove the mappings of a key.
    UnmapKey(String),
    /// Show the key mappings.
    Keys,
    /// Act as if a key was pressed in the window.
    PressKey(String),
    /// One tap of tap tempo.
    Tap,
    /// Show the undo history (`None`), or go back or forward by the steps.
    History(Option<i32>),
    /// Show the project templates.
    Templates,
    /// Save the project as a template.
    SaveTemplate(String),
    /// Save a track as a track preset with this name.
    SaveTrackPreset(TrackId, String),
    /// Start a new project from a template (index from 0).
    Template(usize),
    /// Set the tone frequency in Hz.
    Frequency(f32),
    /// Set the tone volume as a linear gain.
    Volume(f32),
    /// Show the peak level.
    Peak,
    /// Show the output device and the stream format.
    Info,
    /// Show the CPU load of the engine and of each track.
    Cpu,
    /// Show the output devices.
    Devices,
    /// Show the project file and the unsaved state.
    ProjectInfo,
    /// Add a text note to the project.
    AddTextNote(String),
    /// Show the text notes of the project.
    TextNotes,
    /// Set a text note to done.
    TextNoteDone(u32),
    /// Remove a text note.
    RemoveTextNote(u32),
    /// Save the project, to its file (`None`) or to a new file.
    Save(Option<PathBuf>),
    /// Open a project file.
    Open(PathBuf),
    /// Start a new empty project.
    New,
    /// Copy the audio files next to the project, then save to the path.
    Collect(PathBuf),
    /// Render the arrangement to WAV.
    Export(ExportRequest),
    /// Show the missing files.
    Missing,
    /// Use another file for a missing file (number from 1).
    Relink(usize, PathBuf),
    /// Forget the missing files.
    Skip,
    /// Open the autosave after a crash.
    Recover,
    /// Delete the autosave after a crash.
    Discard,
    /// Show the help text.
    Help,
    /// Stop Sounder.
    Quit,
}

impl ConsoleCommand {
    /// Give the files and folders that the command reads or writes, to check
    /// or to change them.
    pub fn paths_mut(&mut self) -> Vec<&mut PathBuf> {
        match self {
            Self::Load(path)
            | Self::ImportSysex(_, path)
            | Self::ExportSysex(_, path)
            | Self::VstPreset(_, _, path)
            | Self::AddClip(_, _, path)
            | Self::LoadSlot(_, _, path)
            | Self::ExportMidi(_, path)
            | Self::ExportSong(path)
            | Self::LoadKit(_, path)
            | Self::SaveKit(_, path)
            | Self::Sample(_, _, path)
            | Self::ChainSample(_, _, path)
            | Self::Open(path)
            | Self::Collect(path)
            | Self::Relink(_, path)
            | Self::Save(Some(path)) => vec![path],
            Self::Export(request) => vec![&mut request.path],
            _ => Vec::new(),
        }
    }
}

/// A scene for a console command: a scene number, the selected scene, or a selection move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneChoice {
    /// A scene index.
    Index(usize),
    /// The selected scene.
    Selected,
    /// The scene above the selected scene.
    Up,
    /// The scene below the selected scene.
    Down,
}

/// A follow action from the console. The time is in bars, so the console
/// needs the time signature to make the ticks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FollowSpec {
    /// The first action.
    pub a: FollowKind,
    /// The second action.
    pub b: FollowKind,
    /// The chance of A from 0 to 1.
    pub chance_a: f32,
    /// The time in bars, or `None` for the clip length (linked).
    pub bars: Option<f64>,
}

impl FollowSpec {
    /// Give the follow action with the time in ticks for `signature`.
    pub fn action(self, signature: TimeSignature) -> FollowAction {
        FollowAction {
            a: self.a,
            b: self.b,
            chance_a: self.chance_a,
            time: self.bars.unwrap_or(0.0) * f64::from(signature.ticks_per_bar()),
            linked: self.bars.is_none(),
        }
    }
}

/// The default tail of an export in seconds.
pub const DEFAULT_EXPORT_TAIL: f64 = 2.0;

/// Give the rest of the line after the command `name` as a path, or `None` if
/// the line is not this command. A path can have spaces and quotes.
fn path_after(line: &str, name: &str) -> Option<String> {
    let rest = line.trim_start().strip_prefix(name)?;
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return None;
    }
    Some(
        rest.trim()
            .trim_matches(|c| c == '"' || c == '\'')
            .to_owned(),
    )
}

/// Join the words of a path with spaces and remove the quotes around it, as
/// `export` does (D125).
fn joined_path(words: &[&str]) -> PathBuf {
    PathBuf::from(
        words
            .join(" ")
            .trim_matches(|c| c == '"' || c == '\'')
            .to_owned(),
    )
}

/// Read the project commands that take a path. Gives `None` for other lines.
fn parse_project_command(line: &str) -> Option<Result<ConsoleCommand, String>> {
    let need_path = |name: &str| Err(format!("`{name}` needs a path."));
    if let Some(path) = path_after(line, "save") {
        let path = (!path.is_empty()).then(|| PathBuf::from(path));
        return Some(Ok(ConsoleCommand::Save(path)));
    }
    for (name, make) in [
        (
            "open",
            ConsoleCommand::Open as fn(PathBuf) -> ConsoleCommand,
        ),
        ("collect", ConsoleCommand::Collect),
    ] {
        if let Some(path) = path_after(line, name) {
            return Some(if path.is_empty() {
                need_path(name)
            } else {
                Ok(make(PathBuf::from(path)))
            });
        }
    }
    if let Some(rest) = path_after(line, "ref") {
        return Some(match rest.as_str() {
            "on" => Ok(ConsoleCommand::Reference(true)),
            "off" => Ok(ConsoleCommand::Reference(false)),
            "" => Err("Type `ref <FILE>`, `ref on` or `ref off`.".into()),
            path => Ok(ConsoleCommand::ReferenceFile(PathBuf::from(path))),
        });
    }
    // `note 60 100` plays a note of the keyboard: a text note has a word that is no number.
    if let Some(rest) = line.trim_start().strip_prefix("note ")
        && rest
            .split_whitespace()
            .any(|word| word.parse::<f64>().is_err())
    {
        return Some(Ok(ConsoleCommand::AddTextNote(rest.trim().to_owned())));
    }
    if let Some(rest) = path_after(line, "relink") {
        let message = "Type `relink <N> <PATH>`. `missing` shows the numbers.";
        let Some((number, path)) = rest.split_once(char::is_whitespace) else {
            return Some(Err(message.into()));
        };
        let path = path.trim().trim_matches(|c| c == '"' || c == '\'');
        let number = number.parse::<usize>().ok().filter(|n| *n >= 1);
        return Some(match number {
            Some(number) if !path.is_empty() => {
                Ok(ConsoleCommand::Relink(number, PathBuf::from(path)))
            }
            _ => Err(message.into()),
        });
    }
    let rest = path_after(line, "export")?;
    Some(parse_export(&rest))
}

/// Read an option `name=value` or `name="a value"` at the start of `text`.
/// Gives the value and the rest of the text.
fn text_option<'a>(text: &'a str, name: &str) -> Option<(String, &'a str)> {
    let value = text.strip_prefix(name)?.strip_prefix('=')?;
    let (value, rest) = match value.strip_prefix('"') {
        Some(quoted) => quoted.split_once('"')?,
        None => value.split_once(char::is_whitespace).unwrap_or((value, "")),
    };
    Some((value.to_owned(), rest))
}

/// Read the options and the path of `export`.
fn parse_export(text: &str) -> Result<ConsoleCommand, String> {
    let mut request = ExportRequest {
        path: PathBuf::new(),
        file_type: FileType::Wav,
        format: WavFormat::default(),
        dither: false,
        range: ExportRange::default(),
        tail_seconds: DEFAULT_EXPORT_TAIL,
        content: ExportContent::Mix,
        mp3: Mp3Options::default(),
        target: None,
    };
    let (mut lufs, mut true_peak) = (None, None);
    let mut file_type = None;
    let mut mp3_option = None;
    let mut rest = text.trim();
    loop {
        if let Some((value, after)) = text_option(rest, "title") {
            request.mp3.title = value;
            rest = after.trim_start();
            continue;
        }
        if let Some((value, after)) = text_option(rest, "artist") {
            request.mp3.artist = value;
            rest = after.trim_start();
            continue;
        }
        if let Some((value, after)) = text_option(rest, "album") {
            request.mp3.album = value;
            rest = after.trim_start();
            continue;
        }
        let (word, after) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        if let Some(format) = WavFormat::parse(word) {
            request.format = format;
        } else if let Some(bitrate) = Mp3Bitrate::parse(word) {
            request.mp3.bitrate = bitrate;
            mp3_option = Some(word);
        } else if let Some(rate) = mp3_rate(word) {
            request.mp3.sample_rate = rate;
            mp3_option = Some(word);
        } else if let Some(choice) = FileType::parse(word) {
            file_type = Some(choice);
        } else if let Some(range) = ExportRange::parse(word) {
            request.range = range;
        } else if word == "stems" {
            request.content = ExportContent::Stems;
        } else if word == "session" {
            request.content = ExportContent::SessionClips;
        } else if word == "dither" {
            request.dither = true;
        } else if let Some(margin) = word.strip_prefix("margin=") {
            request.mp3.margin_db = margin
                .trim_end_matches("dB")
                .parse::<f32>()
                .ok()
                .filter(|m| (0.0..=MAX_MP3_MARGIN_DB).contains(m))
                .ok_or("The MP3 margin must be 0 to 6 dB, for example `margin=0.5`.")?;
            mp3_option = Some(word);
        } else if let Some(value) = word.strip_prefix("lufs=") {
            lufs = Some(level_option(value, "lufs=-9")?);
        } else if let Some(value) = word.strip_prefix("tp=") {
            true_peak = Some(level_option(value, "tp=-1")?);
        } else if let Some(seconds) = word.strip_prefix("tail=") {
            request.tail_seconds = seconds
                .parse::<f64>()
                .ok()
                .filter(|s| (0.0..=60.0).contains(s))
                .ok_or("The tail must be 0 to 60 seconds, for example `tail=2`.")?;
        } else {
            break;
        }
        rest = after.trim_start();
    }
    let path = rest.trim_matches(|c| c == '"' || c == '\'');
    if path.is_empty() {
        return Err("`export` needs the path of a WAV, FLAC or MP3 file.".into());
    }
    request.path = PathBuf::from(path);
    request.target = LoudnessTarget::from_values(lufs, true_peak)?;
    if request.target.is_some() && request.content == ExportContent::SessionClips {
        return Err("`lufs=` works for the mix and the stems, not with `session`.".into());
    }
    if request.target.is_some() && request.mp3.margin_db > 0.0 {
        return Err("Use `margin=` or `lufs=`, not both: `tp=` limits the decoded MP3.".into());
    }
    // A bit rate without a file type or a known extension gives an MP3 file.
    request.file_type = file_type
        .or_else(|| FileType::of_path(&request.path))
        .or(mp3_option.map(|_| FileType::Mp3))
        .unwrap_or_default();
    if request.file_type == FileType::Flac && request.format == WavFormat::Float32 {
        return Err("FLAC has no 32-bit float samples: use 16 or 24.".into());
    }
    if let Some(word) = mp3_option
        && request.file_type != FileType::Mp3
    {
        return Err(format!(
            "`{word}` is for MP3 files: add `mp3` or use a path that ends in `.mp3`. \
             WAV and FLAC files use the sample rate of the audio engine."
        ));
    }
    Ok(ConsoleCommand::Export(request))
}

/// Read the level of an export option. `example` is for the message.
fn level_option(value: &str, example: &str) -> Result<f32, String> {
    value
        .parse()
        .map_err(|_| format!("The option needs a number, for example `{example}`."))
}

/// Read an MP3 sample rate: `44.1k` or `48k`.
fn mp3_rate(word: &str) -> Option<u32> {
    match word {
        "44.1k" => Some(44_100),
        "48k" => Some(48_000),
        _ => None,
    }
}

/// Read one console line.
///
/// Gives `Ok(None)` for an empty line.
///
/// # Errors
///
/// Gives a message for the user if the line is not a valid command.
pub fn parse(line: &str) -> Result<Option<ConsoleCommand>, String> {
    if let Some(command) = parse_project_command(line) {
        return command.map(Some);
    }
    // A path can have spaces: `sample` takes the rest of the line after the track.
    if let Some(rest) = line.trim_start().strip_prefix("sample ") {
        let message = "Type `sample <TRACK>[:<PAD>] <PATH>`.";
        let (target, path) = rest
            .trim_start()
            .split_once(char::is_whitespace)
            .ok_or(message)?;
        let path = path.trim().trim_matches(|c| c == '"' || c == '\'');
        if path.is_empty() {
            return Err(message.into());
        }
        let (track, pad) = match target.split_once(':') {
            Some((track, pad)) => (track, parse_pad(pad)?),
            None => (target, 0),
        };
        return Ok(Some(ConsoleCommand::Sample(
            parse_track(track)?,
            pad,
            PathBuf::from(path),
        )));
    }
    if let Some(key) = path_after(line, "cand add") {
        return if key.is_empty() {
            Err("Type `cand add <N>` with a number from `browse`, or `cand add <KEY>`.".into())
        } else {
            Ok(Some(ConsoleCommand::AddCandidate(key)))
        };
    }
    // A path can have spaces: `addclip` takes the rest of the line after the position.
    if let Some(rest) = line.trim_start().strip_prefix("addclip ") {
        let message = "Type `addclip <TRACK> <POS> <PATH>`.";
        let (track, rest) = rest
            .trim_start()
            .split_once(char::is_whitespace)
            .ok_or(message)?;
        let (position, path) = rest
            .trim_start()
            .split_once(char::is_whitespace)
            .ok_or(message)?;
        let path = path.trim().trim_matches(|c| c == '"' || c == '\'');
        if path.is_empty() {
            return Err(message.into());
        }
        return Ok(Some(ConsoleCommand::AddClip(
            parse_track(track)?,
            parse_bar_position(position)?,
            PathBuf::from(path),
        )));
    }
    if let Some(rest) = line.trim_start().strip_prefix("mod ") {
        return parse_mod(rest).map(Some);
    }
    if let Some(rest) = line.trim_start().strip_prefix("wavetable ") {
        return parse_wavetable(rest).map(Some);
    }
    if let Some(rest) = line.trim_start().strip_prefix("route ") {
        return parse_route(rest).map(Some);
    }
    if let Some(rest) = line.trim_start().strip_prefix("synthfx ") {
        return parse_synthfx(rest).map(Some);
    }
    if let Some(rest) = line.trim_start().strip_prefix("patch ") {
        return parse_patch(rest).map(Some);
    }
    // A path can have spaces: `loadslot` takes the rest of the line after the slot.
    if let Some(rest) = line.trim_start().strip_prefix("loadslot ") {
        let message = "Type `loadslot <TRACK> <SCENE> <PATH>`.";
        let (track, rest) = rest
            .trim_start()
            .split_once(char::is_whitespace)
            .ok_or(message)?;
        let (scene, path) = rest
            .trim_start()
            .split_once(char::is_whitespace)
            .ok_or(message)?;
        let path = path.trim().trim_matches(|c| c == '"' || c == '\'');
        if path.is_empty() {
            return Err(message.into());
        }
        return Ok(Some(ConsoleCommand::LoadSlot(
            parse_track(track)?,
            parse_scene(scene)?,
            PathBuf::from(path),
        )));
    }
    // A path can have spaces: `load` takes the rest of the line.
    if let Some(rest) = line.trim_start().strip_prefix("load")
        && (rest.is_empty() || rest.starts_with(char::is_whitespace))
    {
        let path = rest.trim().trim_matches(|c| c == '"' || c == '\'');
        if path.is_empty() {
            return Err("`load` needs the path of an audio file.".into());
        }
        return Ok(Some(ConsoleCommand::Load(PathBuf::from(path))));
    }

    let words: Vec<&str> = line.split_whitespace().collect();
    let Some((&name, args)) = words.split_first() else {
        return Ok(None);
    };

    let command = match (name, args) {
        ("play", []) => ConsoleCommand::Play,
        ("stop", []) => ConsoleCommand::Stop,
        ("goto", [bar]) => ConsoleCommand::Goto(parse_bar(bar)?),
        ("pos", []) => ConsoleCommand::Position,
        ("tempo", [bpm]) => ConsoleCommand::Tempo(parse_tempo(bpm)?),
        ("sig", [signature]) => ConsoleCommand::Signature(parse_signature(signature)?),
        ("loop", [state]) => ConsoleCommand::LoopEnabled(parse_on_off(state)?),
        ("loop", [start, bars]) => ConsoleCommand::Loop {
            start_bar: parse_bar(start)?,
            bars: parse_loop_bars(bars)?,
        },
        ("metro", [state]) => ConsoleCommand::Metronome(parse_on_off(state)?),
        ("tracks", []) => ConsoleCommand::Tracks,
        ("remove", [track]) => ConsoleCommand::Remove(parse_track(track)?),
        ("audiotrack", after) => ConsoleCommand::AudioTrack(parse_after(after)?),
        ("duptrack", [track]) => ConsoleCommand::DuplicateTrack(parse_track(track)?),
        ("grouptracks", tracks) if !tracks.is_empty() => ConsoleCommand::GroupTracks(
            tracks
                .iter()
                .map(|t| parse_track(t))
                .collect::<Result<_, _>>()?,
        ),
        ("ungroup", [group]) => ConsoleCommand::Ungroup(parse_track(group)?),
        ("fold", [group, on]) => ConsoleCommand::Fold(parse_track(group)?, parse_on_off(on)?),
        ("output", [track, target]) => ConsoleCommand::Output(
            parse_track(track)?,
            match *target {
                "master" => None,
                target => Some(parse_track(target)?),
            },
        ),
        ("input", [track, "off"]) => ConsoleCommand::Input(parse_track(track)?, None),
        ("input", [track, "master"]) => ConsoleCommand::Resample(parse_track(track)?, true),
        ("input", [track, source, tap @ ..]) if tap.len() <= 1 => ConsoleCommand::Input(
            parse_track(track)?,
            Some(sounder_model::AudioInput {
                track: parse_track(source)?,
                tap: parse_tap(tap.first().copied())?,
            }),
        ),
        ("sidechain", [device, "off"]) => ConsoleCommand::Sidechain(parse_device(device)?, None),
        ("sidechain", [device, source, tap @ ..]) if tap.len() <= 1 => ConsoleCommand::Sidechain(
            parse_device(device)?,
            Some(sounder_model::Sidechain {
                track: parse_track(source)?,
                tap: parse_tap(tap.first().copied())?,
            }),
        ),
        ("trackdelay", [track, ms]) => {
            ConsoleCommand::TrackDelay(parse_track(track)?, parse_number(ms)?)
        }
        ("xfade", [track, side]) => ConsoleCommand::Crossfade(
            parse_track(track)?,
            match *side {
                "a" | "A" => sounder_model::Crossfade::A,
                "b" | "B" => sounder_model::Crossfade::B,
                "off" => sounder_model::Crossfade::None,
                other => return Err(format!("Use a, b or off, not \"{other}\".")),
            },
        ),
        ("crossfader", [position]) => ConsoleCommand::Crossfader(parse_number(position)?),
        ("movetrack", [track, position]) => {
            let position: usize = parse_number(position)?;
            ConsoleCommand::MoveTrack(parse_track(track)?, position.saturating_sub(1))
        }
        ("bounce", [track]) => {
            ConsoleCommand::Render(parse_track(track)?, crate::controller::RenderMode::Bounce)
        }
        ("freeze", [track]) => {
            ConsoleCommand::Render(parse_track(track)?, crate::controller::RenderMode::Freeze)
        }
        ("flatten", [track]) => {
            ConsoleCommand::Render(parse_track(track)?, crate::controller::RenderMode::Flatten)
        }
        ("bouncerange", [tracks, range, options @ ..]) => {
            if let Some(wrong) = options.iter().find(|o| !["inplace", "notail"].contains(o)) {
                return Err(format!("`{wrong}` is not an option. Use `inplace` or `notail`."));
            }
            ConsoleCommand::BounceRange(
                tracks.split(',').map(parse_track).collect::<Result<_, _>>()?,
                ExportRange::parse(range).ok_or("The bars are, for example, `5-8`.")?,
                options.contains(&"inplace"),
                !options.contains(&"notail"),
            )
        }
        ("unfreeze", [track]) => ConsoleCommand::Unfreeze(parse_track(track)?),
        ("routing", []) => ConsoleCommand::Routing,
        ("rename", [track, name @ ..]) if !name.is_empty() => {
            ConsoleCommand::Rename(parse_track(track)?, name.join(" "))
        }
        ("gain", [target, gain]) => ConsoleCommand::Gain(
            parse_target(target)?,
            parse_gain(gain, MAX_CHANNEL_GAIN_DB)?,
        ),
        ("pan", [target, pan]) => ConsoleCommand::Pan(parse_target(target)?, parse_pan(pan)?),
        ("mute", [target, state]) => {
            ConsoleCommand::Mute(parse_target(target)?, parse_on_off(state)?)
        }
        ("solo", [target, state]) => {
            ConsoleCommand::Solo(parse_target(target)?, parse_on_off(state)?)
        }
        ("addreturn", name) => ConsoleCommand::AddReturn(name.join(" ")),
        ("removereturn", [target]) => ConsoleCommand::RemoveReturn(parse_return(target)?),
        ("send", [track, target, level]) => ConsoleCommand::Send {
            track: parse_track(track)?,
            target: parse_return(target)?,
            level: parse_gain(level, MAX_CHANNEL_GAIN_DB)?,
            pre_fader: false,
        },
        ("send", [track, target, level, mode]) => ConsoleCommand::Send {
            track: parse_track(track)?,
            target: parse_return(target)?,
            level: parse_gain(level, MAX_CHANNEL_GAIN_DB)?,
            pre_fader: parse_pre_post(mode)?,
        },
        ("fx", [target]) => ConsoleCommand::Fx(parse_target(target)?),
        ("addfx", [target, kind]) => ConsoleCommand::AddFx(
            parse_target(target)?,
            DeviceKind::parse(kind).ok_or_else(|| {
                format!(
                    "`{kind}` is not a device. Type eq, compressor, delay, reverb, filter or utility."
                )
            })?,
        ),
        ("removefx", [device]) => ConsoleCommand::RemoveFx(parse_device(device)?),
        ("movefx", [device, position]) => {
            ConsoleCommand::MoveFx(parse_device(device)?, parse_position(position)?)
        }
        ("movefxto", [device, target]) => {
            ConsoleCommand::MoveFxTo(parse_device(device)?, parse_target(target)?)
        }
        ("dupfx", [device]) => ConsoleCommand::DupFx(parse_device(device)?),
        ("copyfx", [device]) => ConsoleCommand::CopyFx(parse_device(device)?),
        ("pastefx", [target]) => ConsoleCommand::PasteFx(parse_target(target)?),
        ("favorite", [device, index]) => {
            ConsoleCommand::Favorite(parse_device(device)?, parse_param_index(index)?)
        }
        ("rack", [rack]) => ConsoleCommand::Rack(parse_rack(rack)?),
        ("addchain", [rack]) => ConsoleCommand::AddChain(parse_rack(rack)?),
        ("removechain", [rack, chain]) => {
            ConsoleCommand::RemoveChain(parse_rack(rack)?, parse_chain(chain)?)
        }
        ("chainfx", [rack, chain, kind]) => {
            ConsoleCommand::ChainFx(parse_rack(rack)?, parse_chain(chain)?, parse_kind(kind)?)
        }
        ("chaininst", [track, chain, kind]) => {
            let (track, chain) = (parse_track(track)?, parse_chain(chain)?);
            match parse_instrument(kind) {
                Ok(kind) => ConsoleCommand::ChainInstrument(track, chain, kind),
                Err(_) if kind.contains('.') => {
                    ConsoleCommand::ChainPlugin(track, chain, (*kind).to_owned())
                }
                Err(error) => return Err(error),
            }
        }
        ("chainsample", [track, chain, path]) => {
            ConsoleCommand::ChainSample(parse_track(track)?, parse_chain(chain)?, path.into())
        }
        ("chainzone", [rack, chain, which, low, high]) => {
            let zone = sounder_model::Zone {
                low: parse_number(low)?,
                high: parse_number(high)?,
            };
            if zone.low > 127 || zone.high > 127 {
                return Err("Zone values are 0 to 127.".into());
            }
            let change = match *which {
                "keys" => ChainChange::Keys(zone),
                "vel" => ChainChange::Velocities(zone),
                "sel" => ChainChange::Selector(zone),
                _ => return Err(format!("Type keys, vel or sel, not `{which}`.")),
            };
            ConsoleCommand::ChainSet(parse_rack(rack)?, parse_chain(chain)?, change)
        }
        ("chainvol", [rack, chain, db]) => ConsoleCommand::ChainSet(
            parse_rack(rack)?,
            parse_chain(chain)?,
            ChainChange::Volume(parse_number(db)?),
        ),
        ("macro", [rack, index, device, param]) => {
            let index: usize = parse_number(index)?;
            if !(1..=8).contains(&index) {
                return Err("Macro numbers are 1 to 8.".into());
            }
            ConsoleCommand::Macro(
                parse_rack(rack)?,
                index - 1,
                parse_device(device)?,
                parse_param_index(param)?,
            )
        }
        ("group", [device]) => ConsoleCommand::Group(parse_device(device)?),
        ("padmute", [track, pad, state]) => {
            ConsoleCommand::PadMute(parse_track(track)?, parse_pad(pad)?, parse_on_off(state)?)
        }
        ("padsolo", [track, pad, state]) => {
            ConsoleCommand::PadSolo(parse_track(track)?, parse_pad(pad)?, parse_on_off(state)?)
        }
        ("padclear", [track]) => ConsoleCommand::PadClear(parse_track(track)?),
        ("padfx", [track, pad, kind]) => {
            ConsoleCommand::PadFx(parse_track(track)?, parse_chain(pad)?, parse_kind(kind)?)
        }
        ("bypass", [device, state]) => {
            ConsoleCommand::Bypass(parse_device(device)?, parse_on_off(state)?)
        }
        ("fxparam", [device, index, value @ ..]) if !value.is_empty() => ConsoleCommand::FxParam(
            parse_device(device)?,
            parse_param_index(index)?,
            value.join(" "),
        ),
        ("learnfx", [device, index]) => {
            ConsoleCommand::LearnFx(parse_device(device)?, parse_param_index(index)?)
        }
        ("browse", words) => ConsoleCommand::Browse(words.join(" ")),
        ("additem", [number, "new"]) => ConsoleCommand::AddItem(parse_list_number(number)?, None),
        ("additem", [number, track]) => {
            ConsoleCommand::AddItem(parse_list_number(number)?, Some(parse_track(track)?))
        }
        ("previewitem", [number]) => ConsoleCommand::PreviewItem(parse_list_number(number)?),
        ("stoppreview", []) => ConsoleCommand::StopPreview,
        ("preview", ["loudness", "on"]) => ConsoleCommand::PreviewLoudness(true),
        ("preview", ["loudness", "off"]) => ConsoleCommand::PreviewLoudness(false),
        ("cand", []) => ConsoleCommand::Candidates,
        ("cand", ["del", number]) => ConsoleCommand::RemoveCandidate(parse_list_number(number)?),
        ("cand", ["clear"]) => ConsoleCommand::ClearCandidates,
        ("plugins", []) => ConsoleCommand::Plugins,
        ("pluginfolders", []) => ConsoleCommand::PluginFolders,
        ("rescan", []) => ConsoleCommand::Rescan,
        ("addplugin", [target, plugin]) => {
            ConsoleCommand::AddPlugin(parse_target(target)?, (*plugin).to_owned())
        }
        ("plugintrack", [plugin, after @ ..]) => {
            ConsoleCommand::PluginTrack((*plugin).to_owned(), parse_after(after)?)
        }
        ("window", [owner]) if owner.starts_with('d') => {
            ConsoleCommand::DeviceWindow(parse_device(owner)?)
        }
        ("window", [track]) => ConsoleCommand::InstrumentWindow(parse_track(track)?),
        ("presets", [owner]) => ConsoleCommand::Presets(parse_plugin_owner(owner)?),
        ("isolate", [owner, on]) => {
            ConsoleCommand::Isolate(parse_plugin_owner(owner)?, parse_on_off(on)?)
        }
        ("restartplugin", [owner]) => ConsoleCommand::RestartPlugin(parse_plugin_owner(owner)?),
        ("restartplugin", [owner, "defaults"]) => {
            ConsoleCommand::RestartPluginDefaults(parse_plugin_owner(owner)?)
        }
        ("dropouts", [owner]) => ConsoleCommand::Dropouts(parse_plugin_owner(owner)?),
        ("preset", [owner, number]) => {
            ConsoleCommand::Preset(parse_plugin_owner(owner)?, parse_list_number(number)?)
        }
        ("savepreset", [owner, name @ ..]) if !name.is_empty() => {
            ConsoleCommand::SavePreset(parse_plugin_owner(owner)?, name.join(" "))
        }
        ("importsyx", [owner, path @ ..]) if !path.is_empty() => {
            ConsoleCommand::ImportSysex(parse_plugin_owner(owner)?, joined_path(path))
        }
        ("exportsyx", [owner, path @ ..]) if !path.is_empty() => {
            ConsoleCommand::ExportSysex(parse_plugin_owner(owner)?, joined_path(path))
        }
        ("vstpreset", [owner, mode @ ("load" | "save"), path @ ..]) if !path.is_empty() => {
            ConsoleCommand::VstPreset(
                parse_plugin_owner(owner)?,
                *mode == "load",
                joined_path(path),
            )
        }
        ("mixer", []) => ConsoleCommand::Mixer,
        ("meters", []) => ConsoleCommand::Meters,
        ("clips", []) => ConsoleCommand::Clips,
        ("move", [clip, position]) => {
            ConsoleCommand::Move(parse_clip(clip)?, parse_bar_position(position)?, None)
        }
        ("move", [clip, position, track]) => ConsoleCommand::Move(
            parse_clip(clip)?,
            parse_bar_position(position)?,
            Some(parse_track(track)?),
        ),
        ("trim", [clip, edge, position]) => {
            let start = match *edge {
                "start" => true,
                "end" => false,
                _ => return Err(format!("Type `start` or `end`, not `{edge}`.")),
            };
            ConsoleCommand::Trim(parse_clip(clip)?, start, parse_bar_position(position)?)
        }
        ("split", [clip, position]) => {
            ConsoleCommand::Split(parse_clip(clip)?, parse_bar_position(position)?)
        }
        ("dup", [clip]) => ConsoleCommand::Duplicate(parse_clip(clip)?),
        ("copy", [clip]) => ConsoleCommand::Copy(parse_clip(clip)?),
        ("paste", [track, position]) => {
            ConsoleCommand::Paste(parse_track(track)?, parse_bar_position(position)?)
        }
        ("delete" | "del", [clip]) => ConsoleCommand::Delete(parse_clip(clip)?),
        ("warpmode" | "markers" | "marker" | "detecttempo" | "transients" | "clipgain"
        | "transpose" | "reverse" | "fades" | "seamfade" | "clipxfade" | "consolidate"
        | "slice" | "drums2midi" | "takes" | "comp" | "deltake" | "countin" | "punch"
        | "extin", _) => ConsoleCommand::Edit(parse_edit(name, args)?),
        ("loc" | "locdel" | "locname" | "jump" | "tempopoint" | "tempodel" | "sigchange"
        | "sigdel" | "tempomap" | "capturemidi" | "grooves" | "groove" | "curve" | "dupclips"
        | "delclips" | "moveclips", _) => ConsoleCommand::Song(parse_song(name, args)?),
        ("warp", [clip, "off"]) => ConsoleCommand::Warp(parse_clip(clip)?, None),
        ("warp", [clip, bpm]) => ConsoleCommand::Warp(parse_clip(clip)?, Some(parse_tempo(bpm)?)),
        ("undo", []) => ConsoleCommand::Undo,
        ("redo", []) => ConsoleCommand::Redo,
        ("rec", [state]) => ConsoleCommand::ArrangementRecord(parse_on_off(state)?),
        ("cliploop", [clip, "off"]) => ConsoleCommand::ClipLoop(parse_clip(clip)?, None),
        ("cliploop", [track, bars]) => {
            ConsoleCommand::ClipLoop(parse_clip(track)?, Some(parse_loop_bars(bars)?))
        }
        ("notes", [clip]) => ConsoleCommand::Notes(parse_clip_ref(clip)?),
        ("transform", [clip, tool, rest @ ..]) => {
            let (args, options) = split_options(rest);
            ConsoleCommand::Transform(
                parse_clip_ref(clip)?,
                parse_note_tool(tool, &args)?,
                options
                    .iter()
                    .find_map(|(key, value)| (*key == "notes").then_some(*value))
                    .map(parse_note_numbers)
                    .transpose()?,
            )
        }
        ("generate", [clip, kind, rest @ ..]) => {
            let (args, options) = split_options(rest);
            let option = |name: &str| {
                options
                    .iter()
                    .find_map(|(key, value)| (*key == name).then_some(*value))
            };
            ConsoleCommand::Generate(
                parse_clip_ref(clip)?,
                parse_generator(kind, &args, &options)?,
                option("from").map(parse_bar_position).transpose()?,
                option("to").map(parse_bar_position).transpose()?,
                args.contains(&"add"),
            )
        }
        ("scale", []) => ConsoleCommand::Scale(None),
        ("scale", ["off"]) => ConsoleCommand::Scale(Some(None)),
        ("scale", [root, scale @ ..]) if !scale.is_empty() => {
            ConsoleCommand::Scale(Some(Some(parse_scale(root, &scale.join(" "))?)))
        }
        ("midiloop", [clip, start, end]) => ConsoleCommand::MidiLoop(
            parse_clip_ref(clip)?,
            parse_bar_position(start)?,
            parse_bar_position(end)?,
        ),
        ("cropclip", [clip]) => ConsoleCommand::CropClip(parse_clip_ref(clip)?),
        ("duploop", [clip]) => ConsoleCommand::DuplicateLoop(parse_clip_ref(clip)?),
        ("inserttime" | "deletetime", [clip, at, ticks]) => ConsoleCommand::ShiftTime(
            parse_clip_ref(clip)?,
            parse_bar_position(at)?,
            if name == "deletetime" {
                -parse_ticks(ticks)?
            } else {
                parse_ticks(ticks)?
            },
        ),
        ("addnote", [clip, start, length, pitch]) => ConsoleCommand::AddNote {
            clip: parse_clip_ref(clip)?,
            start: parse_bar_position(start)?,
            length: parse_ticks(length)?,
            pitch: parse_midi_value(pitch)?,
            velocity: 100,
        },
        ("addnote", [clip, start, length, pitch, velocity]) => ConsoleCommand::AddNote {
            clip: parse_clip_ref(clip)?,
            start: parse_bar_position(start)?,
            length: parse_ticks(length)?,
            pitch: parse_midi_value(pitch)?,
            velocity: parse_velocity(velocity)?,
        },
        ("delnote", [clip, number]) => {
            ConsoleCommand::DeleteNote(parse_clip_ref(clip)?, parse_position(number)?)
        }
        ("quantize", [clip, grid, rest @ ..]) if rest.len() <= 3 => {
            let ends = rest.contains(&"ends");
            let swing = match rest.iter().find_map(|word| word.strip_prefix("swing=")) {
                Some(value) => parse_percent(value)?,
                None => 0.0,
            };
            let strength = match rest
                .iter()
                .find(|word| **word != "ends" && !word.starts_with("swing="))
            {
                Some(value) => parse_percent(value)?,
                None => 1.0,
            };
            ConsoleCommand::Quantize(
                parse_clip_ref(clip)?,
                parse_quantization(grid)?,
                strength,
                swing,
                ends,
            )
        }
        ("legato", [clip]) => ConsoleCommand::Legato(parse_clip_ref(clip)?),
        ("humanize", [clip, ticks, velocity]) => ConsoleCommand::Humanize(
            parse_clip_ref(clip)?,
            parse_ticks(ticks)?,
            parse_midi_value(velocity)?,
        ),
        ("exportmidi", [clip, path @ ..]) if !path.is_empty() => {
            ConsoleCommand::ExportMidi(parse_clip_ref(clip)?, joined_path(path))
        }
        ("exportsong", path) if !path.is_empty() => {
            ConsoleCommand::ExportSong(joined_path(path))
        }
        ("kit", [track, path @ ..]) if !path.is_empty() => {
            ConsoleCommand::LoadKit(parse_track(track)?, joined_path(path))
        }
        ("savekit", [track, path @ ..]) if !path.is_empty() => {
            ConsoleCommand::SaveKit(parse_track(track)?, joined_path(path))
        }
        ("captureslot", [slot]) => match parse_clip_ref(slot)? {
            ClipRef::Slot(track, scene) => ConsoleCommand::CaptureMidiToSlot(track, scene),
            ClipRef::Timeline(_) => return Err("Type a slot as TRACK:SCENE, like 2:1.".into()),
        },
        ("recslot", [slot, length @ ..]) if length.len() <= 1 => match parse_clip_ref(slot)? {
            ClipRef::Slot(track, scene) => {
                ConsoleCommand::RecordSlot(track, scene, parse_record_length(length)?)
            }
            ClipRef::Timeline(_) => return Err("Type `recslot <TRACK>:<SCENE> [BARS|open]`.".into()),
        },
        ("overdubclip", [slot]) => match parse_clip_ref(slot)? {
            ClipRef::Slot(track, scene) => ConsoleCommand::OverdubClip(track, scene),
            ClipRef::Timeline(_) => return Err("Type `overdubclip <TRACK>:<SCENE>`.".into()),
        },
        ("keystrack", [track]) => ConsoleCommand::KeysTrack(parse_track(track)?),
        ("cancelrec", [track]) => ConsoleCommand::CancelRecord(parse_track(track)?),
        ("newclip", [slot, bars @ ..]) if bars.len() <= 1 => match parse_clip_ref(slot)? {
            ClipRef::Slot(track, scene) => {
                let bars = bars.first().map(|bars| parse_number(bars)).transpose()?;
                ConsoleCommand::NewClip(track, scene, bars)
            }
            ClipRef::Timeline(_) => return Err("Type `newclip <TRACK>:<SCENE> [BARS]`.".into()),
        },
        ("step", [clip, pad, step, rest @ ..]) if rest.len() <= 1 => ConsoleCommand::Step(
            parse_clip_ref(clip)?,
            parse_pad(pad)?,
            parse_number::<usize>(step)?
                .checked_sub(1)
                .ok_or("Steps start at 1.")?,
            rest.first().map_or(Ok(100), |v| parse_number::<u8>(v))?.min(127),
        ),
        ("steps", [clip]) => ConsoleCommand::Steps(parse_clip_ref(clip)?),
        ("noterepeat", [track, rate]) => ConsoleCommand::NoteRepeat(
            parse_track(track)?,
            match *rate {
                "off" => None,
                rate => Some(parse_grid(rate)?),
            },
        ),
        ("auto", [owner]) => ConsoleCommand::Automation(parse_owner(owner)?),
        ("autopoint", [owner, target, position, value @ ..]) if !value.is_empty() => ConsoleCommand::AutoPoint(
            parse_owner(owner)?,
            parse_automation_target(target)?,
            parse_bar_position(position)?,
            value.join(" "),
        ),
        ("autodel", [owner, target, number]) => ConsoleCommand::AutoDelete(
            parse_owner(owner)?,
            parse_automation_target(target)?,
            parse_position(number)?,
        ),
        ("autoclear", [owner]) => ConsoleCommand::AutoClear(parse_owner(owner)?, None),
        ("autoclear", [owner, target]) => ConsoleCommand::AutoClear(
            parse_owner(owner)?,
            Some(parse_automation_target(target)?),
        ),
        ("autorec", [state]) => ConsoleCommand::AutoRecord(parse_on_off(state)?),
        ("reenable", []) => ConsoleCommand::Reenable,
        ("session", []) => ConsoleCommand::Session,
        ("launch", [track, scene]) => {
            ConsoleCommand::LaunchSlot(parse_track(track)?, parse_scene(scene)?)
        }
        ("release", [track, scene]) => {
            ConsoleCommand::ReleaseSlot(parse_track(track)?, parse_scene(scene)?)
        }
        ("scene", []) => ConsoleCommand::LaunchScene(None),
        ("scene", [scene]) => ConsoleCommand::LaunchScene(Some(parse_scene(scene)?)),
        ("selscene", [scene]) => ConsoleCommand::SelectScene(parse_scene_choice(scene)?),
        ("insertscene", [scene]) => ConsoleCommand::InsertScene(parse_scene(scene)?),
        ("dupscene", [scene]) => ConsoleCommand::DuplicateScene(parse_scene(scene)?),
        ("movescene", [from, to]) => {
            ConsoleCommand::MoveScene(parse_scene(from)?, parse_scene(to)?)
        }
        ("removescene", [scene]) => ConsoleCommand::RemoveScene(parse_scene(scene)?),
        ("renamescene", [scene, name @ ..]) if !name.is_empty() => {
            ConsoleCommand::RenameScene(parse_scene(scene)?, name.join(" "))
        }
        ("capture", []) => ConsoleCommand::CaptureScene,
        ("scenes", []) => ConsoleCommand::Scenes,
        ("samplewarp", [track, "off"]) => ConsoleCommand::SampleWarp(parse_track(track)?, None),
        ("samplewarp", [track, "on"]) => ConsoleCommand::SampleWarpOn(parse_track(track)?),
        ("samplewarp", [track, bpm]) => {
            ConsoleCommand::SampleWarp(parse_track(track)?, Some(parse_tempo(bpm)?))
        }
        ("dim", ["on"]) => ConsoleCommand::Dim(true),
        ("dim", ["off"]) => ConsoleCommand::Dim(false),
        ("dim", [db]) => {
            let db: f32 = parse_number(db.trim_end_matches("dB"))?;
            if !(1.0..=40.0).contains(&db.abs()) {
                return Err("Type `dim <DB>` with 1 to 40, for example `dim 12`.".into());
            }
            ConsoleCommand::DimLevel(-db.abs())
        }
        ("mono", ["on"]) => ConsoleCommand::Mono(true),
        ("mono", ["off"]) => ConsoleCommand::Mono(false),
        ("cue", ["off"]) => ConsoleCommand::Cue(None),
        ("cue", ["on"]) => ConsoleCommand::Cue(Some(0.0)),
        ("cue", [db]) => ConsoleCommand::Cue(Some(parse_number(db.trim_end_matches("dB"))?)),
        ("scenelength", [scene, "auto"]) => ConsoleCommand::SceneBars(parse_scene(scene)?, None),
        ("scenelength", [scene, bars]) => {
            ConsoleCommand::SceneBars(parse_scene(scene)?, Some(parse_number(bars)?))
        }
        ("scenerepeats", [scene, times]) => {
            ConsoleCommand::SceneRepeats(parse_scene(scene)?, parse_repeats(times)?)
        }
        ("playlines", []) => ConsoleCommand::PlayLines(None),
        ("playlines", ["off"]) => ConsoleCommand::LeaveLineOrder,
        ("playlines", [scene]) => ConsoleCommand::PlayLines(Some(parse_scene(scene)?)),
        ("tosong", [part, place @ ..]) if place.len() < 3 => {
            let part = match *part {
                "all" => GridPart::AllLines,
                scene => GridPart::Lines(vec![parse_scene(scene)?]),
            };
            let place = match place {
                [] | ["end"] => ArrangePlace::End,
                ["replace"] => ArrangePlace::Replace,
                ["replace", "nocopy"] => ArrangePlace::ReplaceNoCopy,
                [bar] => ArrangePlace::Bar(parse_bar(bar)?),
                _ => return Err("Usage: tosong all|<SCENE> [end|replace [nocopy]|<BAR>]".into()),
            };
            ConsoleCommand::ToSong(part, place)
        }
        ("sectiontoscene", [section]) => ConsoleCommand::SectionToLine(parse_scene(section)?),
        ("scenetempo", [scene, "off"]) => ConsoleCommand::SceneTempo(parse_scene(scene)?, None),
        ("scenetempo", [scene, bpm]) => {
            ConsoleCommand::SceneTempo(parse_scene(scene)?, Some(parse_tempo(bpm)?))
        }
        ("scenesig", [scene, "off"]) => ConsoleCommand::SceneSignature(parse_scene(scene)?, None),
        ("scenesig", [scene, signature]) => {
            ConsoleCommand::SceneSignature(parse_scene(scene)?, Some(parse_signature(signature)?))
        }
        ("scenefollow", [scene, rest @ ..]) if !rest.is_empty() => {
            ConsoleCommand::SceneFollow(parse_scene(scene)?, parse_follow(rest)?)
        }
        ("slotfollow", [track, scene, rest @ ..]) if !rest.is_empty() => {
            ConsoleCommand::SlotFollow(parse_track(track)?, parse_scene(scene)?, parse_follow(rest)?)
        }
        ("slotgrid", [track, scene, "global"]) => {
            ConsoleCommand::SlotGrid(parse_track(track)?, parse_scene(scene)?, None)
        }
        ("slotgrid", [track, scene, grid]) => ConsoleCommand::SlotGrid(
            parse_track(track)?,
            parse_scene(scene)?,
            Some(parse_quantization(grid)?),
        ),
        ("slotlegato", [track, scene, state]) => ConsoleCommand::SlotLegato(
            parse_track(track)?,
            parse_scene(scene)?,
            parse_on_off(state)?,
        ),
        ("slotvelocity", [track, scene, amount]) => ConsoleCommand::SlotVelocity(
            parse_track(track)?,
            parse_scene(scene)?,
            parse_percent(amount)?,
        ),
        ("copyslot", [track, scene]) => {
            ConsoleCommand::CopySlot(parse_track(track)?, parse_scene(scene)?)
        }
        ("pasteslot", [track, scene]) => {
            ConsoleCommand::PasteSlot(parse_track(track)?, parse_scene(scene)?)
        }
        ("dupslot", [track, scene]) => {
            ConsoleCommand::DuplicateSlot(parse_track(track)?, parse_scene(scene)?)
        }
        ("moveslot", [track, scene, to_track, to_scene, mode @ ..])
            if matches!(mode, [] | ["copy"]) =>
        {
            ConsoleCommand::MoveSlot(
                (parse_track(track)?, parse_scene(scene)?),
                (parse_track(to_track)?, parse_scene(to_scene)?),
                !mode.is_empty(),
            )
        }
        ("learnscene", [scene]) => ConsoleCommand::LearnScene(parse_scene_choice(scene)?),
        ("stopclip", ["all"]) => ConsoleCommand::StopClip(None),
        ("stopclip", [track]) => ConsoleCommand::StopClip(Some(parse_track(track)?)),
        ("arrangement", []) => ConsoleCommand::BackToArrangement,
        ("quant", [value]) => ConsoleCommand::Quantization(parse_quantization(value)?),
        ("addscene", name) => ConsoleCommand::AddScene(name.join(" ")),
        ("slotmode", [track, scene, mode]) => ConsoleCommand::SlotMode(
            parse_track(track)?,
            parse_scene(scene)?,
            LaunchMode::parse(mode).ok_or_else(|| {
                format!("`{mode}` is not a launch mode. Type trigger, gate, toggle or repeat.")
            })?,
        ),
        ("slotloop", [track, scene, state]) => ConsoleCommand::SlotLoop(
            parse_track(track)?,
            parse_scene(scene)?,
            parse_slot_loop(state)?,
        ),
        ("miditrack", [kind, after @ ..]) => {
            ConsoleCommand::MidiTrack(parse_instrument(kind)?, parse_after(after)?)
        }
        ("instrument", [track, kind]) => {
            ConsoleCommand::Instrument(parse_track(track)?, parse_instrument(kind)?)
        }
        ("convertsynth", [track]) => ConsoleCommand::ConvertSynth(parse_track(track)?),
        ("mididevices", []) => ConsoleCommand::MidiDevices,
        ("midiin", ["off"]) => ConsoleCommand::MidiIn(None, false),
        ("midiin", [port]) => ConsoleCommand::MidiIn(Some(parse_port(port)?), true),
        ("midiin", [port, "off"]) => ConsoleCommand::MidiIn(Some(parse_port(port)?), false),
        ("midiout", ["off"]) => ConsoleCommand::MidiOut(None, false),
        ("midiout", [port]) => ConsoleCommand::MidiOut(Some(parse_port(port)?), true),
        ("midiout", [port, "off"]) => ConsoleCommand::MidiOut(Some(parse_port(port)?), false),
        ("arm", [track, state]) => ConsoleCommand::Arm(parse_track(track)?, parse_on_off(state)?),
        ("monitor", [track, mode]) => ConsoleCommand::Monitor(
            parse_track(track)?,
            Monitor::parse(mode).ok_or("The monitor setting is in, auto or off.")?,
        ),
        ("midiroute", [track, "in", port, rest @ ..]) if rest.len() <= 1 => {
            let (channel, mpe) = match rest {
                [] | ["all"] => (None, false),
                ["mpe"] => (None, true),
                [channel] => (Some(parse_channel(channel)?), false),
                _ => (None, false),
            };
            ConsoleCommand::InputRoute(parse_track(track)?, parse_port_choice(port)?, channel, mpe)
        }
        ("midiroute", [track, "out", "off"]) => {
            ConsoleCommand::OutputRoute(parse_track(track)?, None, 0, false)
        }
        ("midiroute", [track, "out", port, rest @ ..]) if rest.len() <= 1 => {
            let mpe = rest == ["mpe"];
            let channel = rest
                .first()
                .filter(|_| !mpe)
                .map(|c| parse_channel(c))
                .transpose()?;
            let port = parse_port_choice(port)?;
            if port == PortChoice::Keyboard {
                return Err("The computer keyboard is an input.".into());
            }
            ConsoleCommand::OutputRoute(
                parse_track(track)?,
                Some(port),
                channel.unwrap_or(0),
                mpe,
            )
        }
        ("sendout", [track, state]) => {
            ConsoleCommand::SendOut(parse_track(track)?, parse_on_off(state)?)
        }
        ("clock", [port, state]) => ConsoleCommand::Clock(parse_port(port)?, parse_on_off(state)?),
        ("follow", ["off"]) => ConsoleCommand::Follow(None),
        ("follow", [port]) => ConsoleCommand::Follow(Some(parse_port(port)?)),
        ("bend", [value]) => {
            let value: i32 = value
                .parse()
                .ok()
                .filter(|v| (-8192..=8191).contains(v))
                .ok_or("The pitch bend is from -8192 to 8191.")?;
            ConsoleCommand::Control(ControlKind::PitchBend, (value + 8192) as u16)
        }
        ("cc", [number, value]) => ConsoleCommand::Control(
            ControlKind::Cc(parse_midi_value(number)?),
            u16::from(parse_midi_value(value)?),
        ),
        ("overdub", [state]) => ConsoleCommand::Overdub(parse_on_off(state)?),
        ("note", [pitch]) => ConsoleCommand::Note(parse_midi_value(pitch)?, 100),
        ("note", [pitch, velocity]) => {
            ConsoleCommand::Note(parse_midi_value(pitch)?, parse_velocity(velocity)?)
        }
        ("noteoff", [pitch]) => ConsoleCommand::NoteOff(parse_midi_value(pitch)?),
        ("record", [track, scene, length @ ..]) if length.len() <= 1 => ConsoleCommand::Record(
            parse_track(track)?,
            parse_scene(scene)?,
            parse_record_length(length)?,
        ),
        ("recquant", [value]) => ConsoleCommand::RecordQuantization(parse_quantization(value)?),
        ("params", [track]) => ConsoleCommand::Params(parse_track(track)?),
        ("param", [track, index, value @ ..]) if !value.is_empty() => ConsoleCommand::Param(
            parse_track(track)?,
            parse_param_index(index)?,
            value.join(" "),
        ),
        ("totimeline", [track, scene, bar]) => {
            ConsoleCommand::ToTimeline(parse_track(track)?, parse_scene(scene)?, parse_bar(bar)?, 1)
        }
        ("totimeline", [track, scene, bar, times]) => ConsoleCommand::ToTimeline(
            parse_track(track)?,
            parse_scene(scene)?,
            parse_bar(bar)?,
            parse_repeats(times)?,
        ),
        ("learn", ["off"]) => ConsoleCommand::LearnOff,
        ("learn", [track, index]) => {
            ConsoleCommand::Learn(parse_track(track)?, parse_param_index(index)?)
        }
        ("learned", []) => ConsoleCommand::Learned,
        ("mapkey", [key, kind, rest @ ..]) => {
            ConsoleCommand::MapKey(parse_key(key)?, parse_key_target(kind, rest)?)
        }
        ("unmapkey", [key]) => ConsoleCommand::UnmapKey(parse_key(key)?),
        ("keys", []) => ConsoleCommand::Keys,
        ("presskey", [key]) => ConsoleCommand::PressKey(parse_key(key)?),
        ("tap", []) => ConsoleCommand::Tap,
        ("history", []) => ConsoleCommand::History(None),
        ("history", [steps]) => ConsoleCommand::History(Some(
            steps
                .parse()
                .map_err(|_| format!("`{steps}` is not a number of steps, for example -2."))?,
        )),
        ("savetrack", [track, name @ ..]) if !name.is_empty() => {
            ConsoleCommand::SaveTrackPreset(parse_track(track)?, name.join(" "))
        }
        ("templates", []) => ConsoleCommand::Templates,
        ("savetemplate", [_, ..]) => {
            ConsoleCommand::SaveTemplate(line.trim()["savetemplate".len()..].trim().to_owned())
        }
        ("template", [index]) => {
            let index: usize = parse_number(index)?;
            ConsoleCommand::Template(
                index
                    .checked_sub(1)
                    .ok_or("Template numbers start at 1. Type `templates` to see them.")?,
            )
        }
        ("freq", [hz]) => ConsoleCommand::Frequency(parse_frequency(hz)?),
        ("vol", [volume]) => ConsoleCommand::Volume(parse_gain(volume, 0.0)?),
        ("peak", []) => ConsoleCommand::Peak,
        ("info", []) => ConsoleCommand::Info,
        ("cpu", []) => ConsoleCommand::Cpu,
        ("devices", []) => ConsoleCommand::Devices,
        ("project", []) => ConsoleCommand::ProjectInfo,
        ("notes", []) => ConsoleCommand::TextNotes,
        ("notedone", [number]) => ConsoleCommand::TextNoteDone(parse_text_note(number)?),
        ("notedel", [number]) => ConsoleCommand::RemoveTextNote(parse_text_note(number)?),
        ("new", []) => ConsoleCommand::New,
        ("missing", []) => ConsoleCommand::Missing,
        ("skip", []) => ConsoleCommand::Skip,
        ("recover", []) => ConsoleCommand::Recover,
        ("discard", []) => ConsoleCommand::Discard,
        ("help", []) => ConsoleCommand::Help,
        ("quit" | "exit", []) => ConsoleCommand::Quit,
        (
            "play" | "stop" | "goto" | "pos" | "tempo" | "sig" | "loop" | "metro" | "tracks"
            | "remove" | "duptrack" | "rename" | "grouptracks" | "ungroup"
            | "fold" | "output" | "input" | "sidechain" | "trackdelay" | "xfade"
            | "crossfader" | "movetrack" | "bounce" | "bouncerange" | "freeze" | "flatten" | "unfreeze"
            | "routing" | "instrument" | "convertsynth" | "gain" | "pan" | "mute" | "solo" | "removereturn" | "send" | "fx"
            | "addfx" | "removefx" | "movefx" | "movefxto" | "dupfx" | "copyfx" | "pastefx"
            | "favorite" | "bypass" | "fxparam" | "learnfx" | "plugins" | "pluginfolders" | "rack" | "addchain"
            | "chaininst" | "chainsample"
            | "removechain" | "chainfx" | "chainzone" | "chainvol" | "macro" | "group" | "padfx" | "padmute" | "padsolo" | "padclear"
            | "rescan" | "addplugin" | "plugintrack" | "window" | "presets" | "isolate" | "restartplugin" | "dropouts" | "preset" | "savepreset"
            | "importsyx" | "exportsyx" | "vstpreset" | "additem" | "previewitem" | "stoppreview" | "preview"
            | "mixer" | "meters" | "move" | "cliploop" | "freq" | "vol" | "peak" | "info" | "cpu"
            | "devices" | "help" | "quit" | "exit" | "session" | "launch" | "release" | "scene"
            | "stopclip" | "arrangement" | "quant" | "slotmode" | "slotloop" | "miditrack"
            | "selscene" | "insertscene" | "dupscene" | "movescene" | "removescene"
            | "renamescene" | "capture" | "scenes" | "scenelength" | "scenerepeats" | "playlines" | "tosong" | "sectiontoscene" | "scenetempo" | "scenesig" | "scenefollow"
            | "samplewarp" | "cue" | "dim" | "mono"
            | "slotfollow" | "slotgrid" | "slotlegato" | "slotvelocity" | "copyslot"
            | "pasteslot" | "dupslot" | "moveslot" | "learnscene"
            | "mididevices" | "midiin" | "midiout" | "arm" | "sendout" | "note" | "noteoff" | "notedone" | "notedel"
            | "monitor" | "midiroute" | "clock" | "follow" | "bend" | "cc" | "overdub" | "legato"
            | "humanize" | "transform" | "generate" | "scale" | "midiloop" | "cropclip"
            | "duploop" | "inserttime" | "deletetime" | "captureslot" | "recslot" | "cancelrec" | "overdubclip" | "keystrack" | "exportmidi" | "exportsong" | "kit" | "savekit" | "newclip" | "step" | "steps" | "noterepeat"
            | "record" | "recquant" | "params" | "param" | "totimeline" | "learn" | "learned"
            | "mapkey" | "unmapkey" | "keys" | "presskey" | "tap" | "history" | "templates"
            | "savetemplate" | "savetrack" | "template"
            | "clips" | "trim" | "split" | "dup" | "copy" | "paste" | "delete" | "del" | "warp"
            | "undo" | "redo" | "rec" | "notes" | "addnote" | "delnote" | "quantize" | "auto"
            | "autopoint" | "autodel" | "autoclear" | "autorec" | "reenable" | "project" | "new"
            | "missing" | "skip" | "recover" | "discard",
            _,
        ) => {
            return Err(format!(
                "Incorrect arguments for `{name}`. Type `help` to see the commands."
            ));
        }
        _ => {
            return Err(format!(
                "Unknown command `{name}`. Type `help` to see the commands."
            ));
        }
    };
    Ok(Some(command))
}

/// An audio edit, a take or a recording setting of the console.
#[derive(Debug, Clone, PartialEq)]
pub enum EditCommand {
    WarpMode(ClipId, WarpMode),
    Markers(ClipId),
    AddMarker(ClipId, f64),
    MoveMarker(ClipId, usize, f64),
    RemoveMarker(ClipId, usize),
    DetectTempo(ClipId),
    Transients(ClipId),
    Gain(ClipId, f32),
    Transpose(ClipId, f32),
    Reverse(ClipId, bool),
    Fades(ClipId, f32, f32),
    SeamFade(ClipId, f32),
    Crossfade(ClipId, f64),
    Consolidate(TrackId, BarPosition, BarPosition),
    Slice(ClipId, SliceSpec),
    DrumsToMidi(ClipId),
    Takes(TrackId),
    Comp(TrackId, usize, BarPosition, BarPosition),
    RemoveTake(TrackId, usize),
    CountIn(u32),
    PunchIn(bool),
    PunchOut(bool),
    ExternalInput(TrackId, ExternalInput),
}

/// A song edit of the console.
#[derive(Debug, Clone, PartialEq)]
pub enum SongCommand {
    Locators,
    AddLocator(BarPosition, String),
    RemoveLocator(usize),
    RenameLocator(usize, String),
    GoTo(LocatorChoice),
    AddTempo(BarPosition, f64, bool),
    RemoveTempo(usize),
    AddSignature(BarPosition, TimeSignature),
    RemoveSignature(usize),
    TempoMap,
    CaptureMidi,
    Grooves,
    AddGroove(usize),
    RemoveGroove(usize),
    ExtractGroove(ClipId, f64, usize),
    CommitGroove(usize, ClipId, GrooveAmounts),
    LiveGroove(Option<usize>, ClipId, GrooveAmounts),
    Curve(AutomationOwner, AutomationTarget, usize, f32),
    DuplicateClips(Vec<ClipId>),
    DeleteClips(Vec<ClipId>),
    MoveClips(f64, isize, Vec<ClipId>),
}

/// The locator of `jump`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocatorChoice {
    Index(usize),
    Next,
    Previous,
}

fn parse_song(name: &str, args: &[&str]) -> Result<SongCommand, String> {
    let wrong = || format!("Incorrect arguments for `{name}`. Type `help` to see the commands.");
    let index = |value: &str| -> Result<usize, String> {
        parse_number::<usize>(value)?
            .checked_sub(1)
            .ok_or_else(|| "Numbers start at 1.".to_owned())
    };
    let clips = |values: &[&str]| -> Result<Vec<ClipId>, String> {
        if values.is_empty() {
            return Err("Type one or more clips, for example `c3 c4`.".into());
        }
        values.iter().map(|v| parse_clip(v)).collect()
    };
    Ok(match (name, args) {
        ("loc", []) => SongCommand::Locators,
        ("loc", [position, rest @ ..]) => {
            SongCommand::AddLocator(parse_bar_position(position)?, rest.join(" "))
        }
        ("locdel", [n]) => SongCommand::RemoveLocator(index(n)?),
        ("locname", [n, rest @ ..]) if !rest.is_empty() => {
            SongCommand::RenameLocator(index(n)?, rest.join(" "))
        }
        ("jump", ["next"]) => SongCommand::GoTo(LocatorChoice::Next),
        ("jump", ["prev" | "previous"]) => SongCommand::GoTo(LocatorChoice::Previous),
        ("jump", [n]) => SongCommand::GoTo(LocatorChoice::Index(index(n)?)),
        ("tempopoint", [position, bpm, rest @ ..]) => SongCommand::AddTempo(
            parse_bar_position(position)?,
            parse_tempo(bpm)?,
            match rest {
                [] => false,
                ["ramp"] => true,
                _ => return Err(wrong()),
            },
        ),
        ("tempodel", [n]) => SongCommand::RemoveTempo(index(n)?),
        ("sigchange", [position, signature]) => {
            let (numerator, denominator) = signature.split_once('/').ok_or_else(wrong)?;
            let signature =
                TimeSignature::new(parse_number(numerator)?, parse_number(denominator)?)
                    .ok_or("The time signature is not valid: 1 to 32 over 1, 2, 4, 8, 16 or 32.")?;
            SongCommand::AddSignature(parse_bar_position(position)?, signature)
        }
        ("sigdel", [n]) => SongCommand::RemoveSignature(index(n)?),
        ("tempomap", []) => SongCommand::TempoMap,
        ("capturemidi", []) => SongCommand::CaptureMidi,
        ("grooves", []) => SongCommand::Grooves,
        ("groove", ["add", n]) => SongCommand::AddGroove(index(n)?),
        ("groove", ["del", n]) => SongCommand::RemoveGroove(index(n)?),
        ("groove", ["extract", clip, rest @ ..]) => {
            let (grid, steps) = match rest {
                [] => (f64::from(TICKS_PER_QUARTER) / 4.0, 16),
                [grid] => (parse_grid(grid)?, 16),
                [grid, steps] => (parse_grid(grid)?, parse_number(steps)?),
                _ => return Err(wrong()),
            };
            SongCommand::ExtractGroove(parse_clip(clip)?, grid, steps)
        }
        ("groove", ["live", n, clip, rest @ ..]) => {
            let mut amounts = GrooveAmounts::default();
            let parts = [&mut amounts.timing, &mut amounts.velocity];
            if rest.len() > parts.len() {
                return Err(wrong());
            }
            for (value, part) in rest.iter().zip(parts) {
                *part = parse_percent(value)?;
            }
            amounts.quantize = 0.0;
            let groove = if *n == "off" { None } else { Some(index(n)?) };
            SongCommand::LiveGroove(groove, parse_clip(clip)?, amounts)
        }
        ("groove", ["commit", n, clip, rest @ ..]) => {
            let mut amounts = GrooveAmounts::default();
            let parts = [
                &mut amounts.timing,
                &mut amounts.velocity,
                &mut amounts.quantize,
            ];
            if rest.len() > parts.len() {
                return Err(wrong());
            }
            for (value, part) in rest.iter().zip(parts) {
                *part = parse_percent(value)?;
            }
            SongCommand::CommitGroove(index(n)?, parse_clip(clip)?, amounts)
        }
        ("curve", [owner, target, point, curve]) => SongCommand::Curve(
            parse_owner(owner)?,
            parse_automation_target(target)?,
            index(point)?,
            parse_number(curve)?,
        ),
        ("dupclips", list) => SongCommand::DuplicateClips(clips(list)?),
        ("delclips", list) => SongCommand::DeleteClips(clips(list)?),
        ("moveclips", [beats, rows, list @ ..]) => SongCommand::MoveClips(
            parse_number::<f64>(beats)? * f64::from(TICKS_PER_QUARTER),
            parse_number(rows)?,
            clips(list)?,
        ),
        _ => return Err(wrong()),
    })
}

/// Read a grid: a note value `1/16`, `1/8`, `1/4` or `1/2`. Give it in ticks.
fn parse_grid(value: &str) -> Result<f64, String> {
    let quarter = f64::from(TICKS_PER_QUARTER);
    match value {
        "1/32" => Ok(quarter / 8.0),
        "1/16" => Ok(quarter / 4.0),
        "1/8" => Ok(quarter / 2.0),
        "1/4" => Ok(quarter),
        "1/2" => Ok(quarter * 2.0),
        _ => Err(format!(
            "`{value}` is not a grid. Type 1/32, 1/16, 1/8, 1/4 or 1/2."
        )),
    }
}

/// The slice grid of the console: transients or a note value in quarter notes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SliceSpec {
    Transients,
    Quarters(f64),
    Bar,
}

/// Read an audio edit command. See [`EditCommand`].
fn parse_edit(name: &str, args: &[&str]) -> Result<EditCommand, String> {
    let wrong = || format!("Incorrect arguments for `{name}`. Type `help` to see the commands.");
    let index = |value: &str| -> Result<usize, String> {
        match parse_number::<usize>(value)? {
            0 => Err("Numbers start at 1.".into()),
            n => Ok(n - 1),
        }
    };
    Ok(match (name, args) {
        ("warpmode", [clip, mode]) => {
            let mode = WarpMode::ALL
                .into_iter()
                .find(|m| m.name().replace('-', "").eq_ignore_ascii_case(mode))
                .ok_or("Type beats, tones, texture, repitch or complex.")?;
            EditCommand::WarpMode(parse_clip(clip)?, mode)
        }
        ("markers", [clip]) => EditCommand::Markers(parse_clip(clip)?),
        ("marker", [clip, "add", seconds]) => {
            EditCommand::AddMarker(parse_clip(clip)?, parse_number(seconds)?)
        }
        ("marker", [clip, "move", n, beats]) => {
            EditCommand::MoveMarker(parse_clip(clip)?, index(n)?, parse_number(beats)?)
        }
        ("marker", [clip, "del", n]) => EditCommand::RemoveMarker(parse_clip(clip)?, index(n)?),
        ("detecttempo", [clip]) => EditCommand::DetectTempo(parse_clip(clip)?),
        ("transients", [clip]) => EditCommand::Transients(parse_clip(clip)?),
        ("clipgain", [clip, db]) => {
            EditCommand::Gain(parse_clip(clip)?, parse_number(db.trim_end_matches("db"))?)
        }
        ("transpose", [clip, st]) => EditCommand::Transpose(parse_clip(clip)?, parse_number(st)?),
        ("reverse", [clip, state]) => EditCommand::Reverse(parse_clip(clip)?, parse_on_off(state)?),
        ("fades", [clip, fade_in, fade_out]) => EditCommand::Fades(
            parse_clip(clip)?,
            parse_number(fade_in)?,
            parse_number(fade_out)?,
        ),
        ("seamfade", [clip, ms]) => EditCommand::SeamFade(parse_clip(clip)?, parse_number(ms)?),
        ("clipxfade", [clip, beats]) => {
            EditCommand::Crossfade(parse_clip(clip)?, parse_number(beats)?)
        }
        ("consolidate", [track, from, to]) => EditCommand::Consolidate(
            parse_track(track)?,
            parse_bar_position(from)?,
            parse_bar_position(to)?,
        ),
        ("slice", [clip, grid]) => {
            let spec = match *grid {
                "transients" => SliceSpec::Transients,
                "bar" => SliceSpec::Bar,
                "1/16" => SliceSpec::Quarters(0.25),
                "1/8" => SliceSpec::Quarters(0.5),
                "1/4" => SliceSpec::Quarters(1.0),
                _ => return Err("Type transients, 1/16, 1/8, 1/4 or bar.".into()),
            };
            EditCommand::Slice(parse_clip(clip)?, spec)
        }
        ("drums2midi", [clip]) => EditCommand::DrumsToMidi(parse_clip(clip)?),
        ("takes", [track]) => EditCommand::Takes(parse_track(track)?),
        ("comp", [track, lane, from, to]) => EditCommand::Comp(
            parse_track(track)?,
            index(lane)?,
            parse_bar_position(from)?,
            parse_bar_position(to)?,
        ),
        ("deltake", [track, lane]) => EditCommand::RemoveTake(parse_track(track)?, index(lane)?),
        ("countin", [bars]) => match parse_number::<u32>(bars)? {
            bars @ (0 | 1 | 2 | 4) => EditCommand::CountIn(bars),
            _ => return Err("The count-in is 0, 1, 2 or 4 bars.".into()),
        },
        ("punch", [which, state]) => {
            let on = parse_on_off(state)?;
            match *which {
                "in" => EditCommand::PunchIn(on),
                "out" => EditCommand::PunchOut(on),
                _ => return Err("Type `punch in on` or `punch out off`.".into()),
            }
        }
        ("extin", [track, channel, rest @ ..]) => {
            let first = index(channel)?;
            let stereo = match rest {
                [] | ["stereo"] => true,
                ["mono"] => false,
                _ => return Err(wrong()),
            };
            EditCommand::ExternalInput(
                parse_track(track)?,
                ExternalInput {
                    first: u16::try_from(first).map_err(|_| "The channel is too high.")?,
                    stereo,
                },
            )
        }
        _ => return Err(wrong()),
    })
}

fn parse_number<T: std::str::FromStr>(value: &str) -> Result<T, String> {
    value
        .parse()
        .map_err(|_| format!("`{value}` is not a correct number."))
}

/// Read a MIDI value from 0 to 127 (a note number).
fn parse_midi_value(value: &str) -> Result<u8, String> {
    let number: u8 = parse_number(value)?;
    if number > 127 {
        return Err("A MIDI note must be 0 to 127.".into());
    }
    Ok(number)
}

fn parse_velocity(value: &str) -> Result<u8, String> {
    let velocity = parse_midi_value(value)?;
    if velocity == 0 {
        return Err("The velocity must be 1 to 127.".into());
    }
    Ok(velocity)
}

/// Read a port number from 1. Give the index from 0.
fn parse_port(value: &str) -> Result<usize, String> {
    let number: usize = parse_number(value)?;
    number
        .checked_sub(1)
        .ok_or_else(|| "Port numbers start at 1. Type `mididevices` to see them.".into())
}

/// Read a parameter number from 1. Give the index from 0.
fn parse_param_index(value: &str) -> Result<usize, String> {
    let number: usize = parse_number(value)?;
    number
        .checked_sub(1)
        .ok_or_else(|| "Parameter numbers start at 1. Type `params <TRACK>` to see them.".into())
}

fn parse_repeats(value: &str) -> Result<u32, String> {
    let times: u32 = parse_number(value)?;
    if !(1..=256).contains(&times) {
        return Err("The number of times must be 1 to 256.".into());
    }
    Ok(times)
}

/// A MIDI port in a route command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortChoice {
    /// All open ports.
    All,
    /// The computer keyboard input.
    Keyboard,
    /// Port N (from 0) of the system port list.
    Port(usize),
}

fn parse_port_choice(value: &str) -> Result<PortChoice, String> {
    match value {
        "all" => Ok(PortChoice::All),
        "keyboard" => Ok(PortChoice::Keyboard),
        _ => parse_port(value).map(PortChoice::Port),
    }
}

/// Read a MIDI channel from 1 to 16. Give it from 0.
fn parse_channel(value: &str) -> Result<u8, String> {
    value
        .parse::<u8>()
        .ok()
        .filter(|c| (1..=16).contains(c))
        .map(|c| c - 1)
        .ok_or_else(|| format!("`{value}` is not a MIDI channel from 1 to 16."))
}

/// The value of the command `slotloop`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotLoop {
    /// Repeat the clip in its usual way.
    On,
    /// Set how often the clip plays.
    Set(ClipRepeat),
}

fn parse_slot_loop(value: &str) -> Result<SlotLoop, String> {
    Ok(SlotLoop::Set(match value {
        "on" => return Ok(SlotLoop::On),
        "off" => ClipRepeat::Once,
        "fill" => ClipRepeat::Fill,
        "free" => ClipRepeat::Loop,
        times => (times.parse().ok())
            .filter(|times| (1..=MAX_CLIP_REPEATS).contains(times))
            .map(ClipRepeat::Times)
            .ok_or_else(|| {
                format!("Type on, off, fill, free or 1 to {MAX_CLIP_REPEATS}, not `{value}`.")
            })?,
    }))
}

fn parse_on_off(value: &str) -> Result<bool, String> {
    match value {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => Err(format!("Type `on` or `off`, not `{value}`.")),
    }
}

fn parse_bar(value: &str) -> Result<u64, String> {
    let bar: u64 = parse_number(value)?;
    if bar == 0 {
        return Err("Bars start at 1.".into());
    }
    Ok(bar)
}

/// Read a drum pad number from 1 to 16. Gives the index from 0.
fn parse_pad(value: &str) -> Result<usize, String> {
    let pad: usize = parse_number(value)?;
    if !(1..=sounder_dsp::drums::PADS).contains(&pad) {
        return Err(format!("Pads are 1 to {}.", sounder_dsp::drums::PADS));
    }
    Ok(pad - 1)
}

/// Read an instrument: `synth`, `classic` (the first synth), `sampler`,
/// `drums`, `rack`, or `none` for no instrument.
pub fn parse_instrument(value: &str) -> Result<Option<InstrumentKind>, String> {
    match value {
        "none" => Ok(None),
        "synth" => Ok(Some(InstrumentKind::Synth2)),
        "classic" => Ok(Some(InstrumentKind::Synth)),
        "rack" => Ok(Some(InstrumentKind::Rack)),
        _ => InstrumentKind::parse(value)
            .filter(|kind| *kind != InstrumentKind::Plugin)
            .map(Some)
            .ok_or_else(|| {
                format!(
                    "`{value}` is not an instrument. Type synth, classic, patch, sampler, drums, rack, external or none."
                )
            }),
    }
}

/// Read a plugin owner: `d<N>` is a device, a track number is the instrument of the track.
fn parse_plugin_owner(text: &str) -> Result<PluginOwner, String> {
    if text.starts_with('d') {
        parse_device(text).map(PluginOwner::Device)
    } else {
        parse_track(text).map(PluginOwner::Instrument)
    }
}

/// Read the number of a text note.
fn parse_text_note(text: &str) -> Result<u32, String> {
    let number = text.parse().ok().filter(|n| *n > 0);
    number.ok_or_else(|| format!("{text} is not a number from 1."))
}

/// Read a list number from 1.
fn parse_list_number(text: &str) -> Result<usize, String> {
    match text.parse::<usize>() {
        Ok(number) if number > 0 => Ok(number),
        _ => Err(format!("{text} is not a number from 1.")),
    }
}

/// Read a tap name (see [`sounder_model::Tap::parse`]). No name gives "Post mixer".
fn parse_tap(value: Option<&str>) -> Result<sounder_model::Tap, String> {
    value.map_or(Ok(sounder_model::Tap::PostMixer), |text| {
        sounder_model::Tap::parse(text)
            .ok_or_else(|| format!("Use pre, post or mixer, not \"{text}\"."))
    })
}

/// A change of the Mod kit routes of an instrument (console `mod`).
#[derive(Debug, Clone, PartialEq)]
pub enum ModCommand {
    /// Show the routes.
    List,
    /// Add a route: the source name, the target parameter (name or number) and the options.
    Add(String, String, Vec<RouteOption>),
    /// Change route N (from 0).
    Set(usize, Vec<RouteOption>),
    /// Remove route N (from 0).
    Remove(usize),
    /// Change the settings of a modulator: the kind, the number in the synth
    /// (from 1) and `key=value` pairs.
    Modulator(
        crate::controller::mods::Modulator,
        usize,
        Vec<(String, String)>,
    ),
}

/// A change of the user wavetables of a Synth v2 (console `wavetable`).
/// The oscillators count from 0.
#[derive(Debug, Clone, PartialEq)]
pub enum WavetableCommand {
    /// Show the tables and the remap curves.
    List,
    /// Import a WAV file as the table of an oscillator in a form.
    Import(usize, PathBuf, sounder_dsp::wavebank::TableForm),
    /// Make the table of an oscillator from an audio clip in a form.
    Clip(usize, ClipId, sounder_dsp::wavebank::TableForm),
    /// Remove the table of an oscillator.
    Clear(usize),
    /// Set the remap curve of an oscillator (no points: none).
    Remap(usize, Vec<[f32; 2]>),
    /// Put a factory table on an oscillator, or list the names (`None`).
    Factory(usize, Option<String>),
    /// Apply an editor edit to the table of an oscillator.
    Edit(usize, sounder_dsp::wavedit::WaveEdit),
    /// Morph between key frames (from 0, `None`: all frames) into a number
    /// of frames (`None`: the same number).
    Morph(
        usize,
        Option<Vec<usize>>,
        Option<usize>,
        sounder_dsp::wavedit::MorphMode,
    ),
}

/// A change of the voice route of a Synth v2 (console `route`).
#[derive(Debug, Clone, PartialEq)]
pub enum RouteCommand {
    /// Show the route.
    List,
    /// Put a ready route.
    Preset(crate::controller::RoutePreset),
    /// Link two nodes with a level.
    Link(sounder_core::route::Node, sounder_core::route::Node, f32),
    /// Remove a link.
    Unlink(sounder_core::route::Node, sounder_core::route::Node),
    /// Set the drawn response of a filter (from 0, no points: the default).
    Response(usize, Vec<[f32; 2]>),
}

/// Read the words after `route`.
fn parse_route(rest: &str) -> Result<ConsoleCommand, String> {
    use crate::controller::RoutePreset;
    use sounder_core::route::Node;
    let message = "Type `route <TRACK>`, `route <TRACK> preset serial|parallel|fx`, \
                   `route <TRACK> link <FROM> <TO> [LEVEL]`, `route <TRACK> unlink <FROM> <TO>` \
                   or `route <TRACK> response <1|2> <X:Y,...>|off`.";
    let words = quoted_words(rest)?;
    let node = |word: &str| {
        Node::parse(word).ok_or_else(|| {
            format!(
                "`{word}` is not a node. Type osc1, osc2, osc3, sub, noise, ring, filter1, \
                 filter2, fx1 to fx4 or out."
            )
        })
    };
    let (track, command) = match words.as_slice() {
        [track] => (track, RouteCommand::List),
        [track, preset, name] if preset == "preset" => (
            track,
            RouteCommand::Preset(RoutePreset::parse(name).ok_or_else(|| {
                format!("`{name}` is not a route preset. Type serial, parallel or fx.")
            })?),
        ),
        [track, link, from, to, level @ ..] if link == "link" && level.len() <= 1 => {
            let level = level.first().map_or(Ok(1.0), |l| parse_number(l))?;
            (track, RouteCommand::Link(node(from)?, node(to)?, level))
        }
        [track, unlink, from, to] if unlink == "unlink" => {
            (track, RouteCommand::Unlink(node(from)?, node(to)?))
        }
        [track, response, filter, points] if response == "response" => {
            let filter = match filter.as_str() {
                "1" => 0,
                "2" => 1,
                _ => return Err(format!("`{filter}` is not a filter. Type 1 or 2.")),
            };
            (track, RouteCommand::Response(filter, parse_points(points)?))
        }
        _ => return Err(message.into()),
    };
    Ok(ConsoleCommand::Route(parse_track(track)?, command))
}

/// A module of a patch: the path of its graph (the sub-patch modules from
/// the top) and its ID in that graph.
pub type ModulePath = (Vec<sounder_patch::ModuleId>, sounder_patch::ModuleId);

/// A change of the patch of a Sounder Patch (console `patch`).
#[derive(Debug, Clone, PartialEq)]
pub enum PatchCommand {
    /// Show the patch: modules, ports, cables, errors.
    Show,
    /// Show the module kinds.
    Kinds,
    /// Add a module of a kind into the graph at the path, with a name.
    Add(
        sounder_patch::ModuleKind,
        Vec<sounder_patch::ModuleId>,
        Option<String>,
    ),
    /// Remove a module and its cables.
    Remove(ModulePath),
    /// Connect an output port to an input port (names or numbers).
    Connect(ModulePath, String, ModulePath, String),
    /// Remove the cables into an input port, or only the one from an output port.
    Disconnect(ModulePath, String, Option<(ModulePath, String)>),
    /// Set a parameter (name or number) of a module to a number or a step name.
    Set(ModulePath, String, String),
    /// Set the code of a Core module.
    Code(ModulePath, String),
    /// Set the name of a module.
    Name(ModulePath, String),
    /// Set how a module runs for the voices.
    Voicing(ModulePath, sounder_patch::Voicing),
    /// Set the number of voices of an instrument.
    Voices(u8),
    /// Set the name of a panel knob (from 0).
    Knob(usize, String),
    /// Load a patch file or a factory patch (`factory:<NAME>`).
    Load(String),
    /// Save the patch into a file.
    Save(PathBuf),
    /// Put an empty patch.
    Clear,
    /// Put the modules of the top graph in columns in the order of the signal.
    Arrange,
    /// Show the items of the panel.
    PanelShow,
    /// Add a panel item, at a cell (column, row) or at the first free place.
    PanelAdd(sounder_patch::panel::PanelItem, Option<(u8, u8)>),
    /// Move panel item N (from 0) to a cell, with a new size or the same.
    PanelMove(usize, (u8, u8), Option<(u8, u8)>),
    /// Remove panel item N (from 0).
    PanelRemove(usize),
    /// Remove all panel items: the panel shows a knob for each knob module.
    PanelClear,
    /// Load an audio file into sample N (from 0) of an instrument.
    Sample(usize, PathBuf),
    /// Load the audio file of a clip into sample N (from 0) of an instrument.
    SampleClip(usize, sounder_model::ClipId),
    /// Remove sample N (from 0) of an instrument.
    SampleClear(usize),
}

/// Read two numbers with a separator, for example `3,1` or `6x3`.
fn parse_pair(word: &str, separator: char) -> Result<(u8, u8), String> {
    let (a, b) = word
        .split_once(separator)
        .ok_or_else(|| format!("`{word}` is not two numbers with `{separator}` between them."))?;
    Ok((parse_number(a)?, parse_number(b)?))
}

/// Read the words after `patch <OWNER> panel`.
fn parse_panel(words: &[String]) -> Result<PatchCommand, String> {
    use sounder_patch::panel::{Control, PanelItem, Source};
    let message = "Type `panel`, `panel add <CONTROL> <KNOB>|<PATH>.<OUT>|\"<TEXT>\" [at C,R]`, \
                   `panel move <N> <C>,<R> [<W>x<H>]`, `panel remove <N>` or `panel clear`.";
    let item_number = |word: &str| -> Result<usize, String> {
        let number: usize = parse_number(word)?;
        number
            .checked_sub(1)
            .ok_or_else(|| "Panel items start at 1.".to_owned())
    };
    Ok(match words {
        [] => PatchCommand::PanelShow,
        [add, control, what, rest @ ..] if add == "add" => {
            let control = Control::parse(control).ok_or_else(|| {
                format!("`{control}` is not a control. Type knob, slider, button, value, scope or label.")
            })?;
            let mut item = PanelItem::new(control);
            if control.is_parameter() {
                let knob: usize = parse_number(what)?;
                if !(1..=sounder_patch::library::KNOBS).contains(&knob) {
                    return Err(format!("Knobs are 1 to {}.", sounder_patch::library::KNOBS));
                }
                item.knob = (knob - 1) as u8;
            } else if control.is_display() {
                let (module, output) = what.rsplit_once('.').ok_or_else(|| {
                    format!("`{what}` is not a module output. Type for example `3.1`.")
                })?;
                let output: u8 = parse_number(output)?;
                item.source = Some(Source {
                    module: module.to_owned(),
                    output: output.checked_sub(1).ok_or("Outputs start at 1.")?,
                });
            } else {
                item.text.clone_from(what);
            }
            let cell = match rest {
                [] => None,
                [at, cell] if at == "at" => Some(parse_pair(cell, ',')?),
                _ => return Err(message.into()),
            };
            PatchCommand::PanelAdd(item, cell)
        }
        [move_, number, cell, size @ ..] if move_ == "move" && size.len() <= 1 => {
            let size = size.first().map(|s| parse_pair(s, 'x')).transpose()?;
            PatchCommand::PanelMove(item_number(number)?, parse_pair(cell, ',')?, size)
        }
        [remove, number] if remove == "remove" => PatchCommand::PanelRemove(item_number(number)?),
        [clear] if clear == "clear" => PatchCommand::PanelClear,
        _ => return Err(message.into()),
    })
}

/// Read a module path: `5` or `5/2` (module 2 in the sub-patch module 5).
fn parse_module_path(word: &str) -> Result<ModulePath, String> {
    let mut path = sounder_patch::model::parse_path(word).map_err(|e| e.to_string())?;
    let id = path
        .pop()
        .ok_or_else(|| format!("`{word}` is not a module."))?;
    Ok((path, id))
}

/// Read a port: `<MODULE>.<PORT>`, for example `5.Out` or `5/2.1`.
fn parse_patch_port(word: &str) -> Result<(ModulePath, String), String> {
    let (module, port) = word.split_once('.').ok_or_else(|| {
        format!("`{word}` is not a port. Type a module and a port, for example `3.Out`.")
    })?;
    Ok((parse_module_path(module)?, port.to_owned()))
}

/// Read the words after `patch`.
fn parse_patch(rest: &str) -> Result<ConsoleCommand, String> {
    use crate::controller::PatchOwner;
    use sounder_patch::{ModuleKind, Voicing};
    let message = "Type `patch <TRACK>|<DEVICE>` and a command: show, kinds, add, remove, \
                   connect, disconnect, set, code, name, voicing, voices, knob, load, save, \
                   clear, arrange, panel or sample. `help` shows them.";
    let words = quoted_words(rest)?;
    let Some((owner, words)) = words.split_first() else {
        return Err(message.into());
    };
    let owner = if owner.starts_with('d') {
        PatchOwner::Device(parse_device(owner)?)
    } else {
        PatchOwner::Track(parse_track(owner)?)
    };
    let kind = |word: &str| {
        ModuleKind::parse(word).ok_or_else(|| {
            format!("`{word}` is not a module kind. `patch <TRACK> kinds` shows them.")
        })
    };
    let command = match words {
        [] => PatchCommand::Show,
        [show] if show == "show" => PatchCommand::Show,
        [kinds] if kinds == "kinds" => PatchCommand::Kinds,
        [add, kind_word, more @ ..] if add == "add" && more.len() <= 3 => {
            let mut graph = Vec::new();
            let mut name = None;
            let mut rest = more;
            while let Some((word, tail)) = rest.split_first() {
                match (word.as_str(), tail) {
                    ("in", [path, tail @ ..]) => {
                        graph =
                            sounder_patch::model::parse_path(path).map_err(|e| e.to_string())?;
                        rest = tail;
                    }
                    (word, tail) if word.starts_with("name=") => {
                        name = Some(word["name=".len()..].to_owned());
                        rest = tail;
                    }
                    _ => return Err(message.into()),
                }
            }
            PatchCommand::Add(kind(kind_word)?, graph, name)
        }
        [remove, module] if remove == "remove" => PatchCommand::Remove(parse_module_path(module)?),
        [connect, from, to] if connect == "connect" => {
            let (from, output) = parse_patch_port(from)?;
            let (to, input) = parse_patch_port(to)?;
            PatchCommand::Connect(from, output, to, input)
        }
        [disconnect, to, from @ ..] if disconnect == "disconnect" && from.len() <= 1 => {
            let (to, input) = parse_patch_port(to)?;
            let from = from.first().map(|f| parse_patch_port(f)).transpose()?;
            PatchCommand::Disconnect(to, input, from)
        }
        [set, module, param, value] if set == "set" => {
            PatchCommand::Set(parse_module_path(module)?, param.clone(), value.clone())
        }
        [code, module, text] if code == "code" => {
            PatchCommand::Code(parse_module_path(module)?, text.clone())
        }
        [name, module, text] if name == "name" => {
            PatchCommand::Name(parse_module_path(module)?, text.clone())
        }
        [voicing, module, mode] if voicing == "voicing" => {
            let mode = match mode.as_str() {
                "auto" => Voicing::Auto,
                "mono" => Voicing::Mono,
                "poly" => Voicing::Poly,
                _ => {
                    return Err(format!(
                        "`{mode}` is not a voicing. Type auto, mono or poly."
                    ));
                }
            };
            PatchCommand::Voicing(parse_module_path(module)?, mode)
        }
        [voices, count] if voices == "voices" => PatchCommand::Voices(parse_number(count)?),
        [knob, number, name] if knob == "knob" => {
            let number: usize = parse_number(number)?;
            if !(1..=sounder_patch::library::KNOBS).contains(&number) {
                return Err(format!("Knobs are 1 to {}.", sounder_patch::library::KNOBS));
            }
            PatchCommand::Knob(number - 1, name.clone())
        }
        // A file or a factory name can have spaces: take the rest of the line (D112).
        [load, source @ ..] if load == "load" && !source.is_empty() => {
            PatchCommand::Load(source.join(" "))
        }
        [save, path @ ..] if save == "save" && !path.is_empty() => {
            PatchCommand::Save(PathBuf::from(path.join(" ")))
        }
        [clear] if clear == "clear" => PatchCommand::Clear,
        [arrange] if arrange == "arrange" => PatchCommand::Arrange,
        [panel, rest @ ..] if panel == "panel" => parse_panel(rest)?,
        [sample, number, rest @ ..] if sample == "sample" => {
            let number: usize = parse_number(number)?;
            let index = number
                .checked_sub(1)
                .filter(|i| *i < sounder_patch::library::SAMPLES)
                .ok_or_else(|| format!("Samples are 1 to {}.", sounder_patch::library::SAMPLES))?;
            match rest {
                [clear] if clear == "clear" => PatchCommand::SampleClear(index),
                [clip, id] if clip == "clip" => PatchCommand::SampleClip(index, parse_clip(id)?),
                [_, ..] => PatchCommand::Sample(index, PathBuf::from(rest.join(" "))),
                _ => return Err(message.into()),
            }
        }
        _ => return Err(message.into()),
    };
    Ok(ConsoleCommand::Patch(owner, command))
}

/// A change of the effect chain of a Synth v2 (console `synthfx`).
#[derive(Debug, Clone, PartialEq)]
pub enum SynthFxCommand {
    /// Show the chain.
    List,
    /// Put these effects first, in this order. The others follow in their order.
    Order(Vec<sounder_dsp::synth2::Fx>),
    /// Turn an effect on (`true`) or off.
    On(sounder_dsp::synth2::Fx, bool),
}

/// Read the name of an effect of the chain of a Synth v2.
pub(crate) fn parse_synth_fx(word: &str) -> Result<sounder_dsp::synth2::Fx, String> {
    use sounder_dsp::synth2::Fx;
    let word = word.to_ascii_lowercase();
    let fx = match word.as_str() {
        "dimension" => Some(Fx::Hyper),
        "drive" | "dist" => Some(Fx::Distortion),
        "ott" | "comp" => Some(Fx::Compressor),
        _ => Fx::ALL
            .into_iter()
            .find(|fx| fx.name().eq_ignore_ascii_case(&word)),
    };
    fx.ok_or_else(|| {
        format!(
            "`{word}` is not an effect of the chain. Type hyper, distortion, flanger, phaser, \
             chorus, delay, compressor, reverb, eq or filter."
        )
    })
}

/// Read the words after `synthfx`.
fn parse_synthfx(rest: &str) -> Result<ConsoleCommand, String> {
    let message = "Type `synthfx <TRACK>`, `synthfx <TRACK> order <FX>...` or \
                   `synthfx <TRACK> on|off <FX>`.";
    let words = quoted_words(rest)?;
    let (track, command) = match words.as_slice() {
        [track] => (track, SynthFxCommand::List),
        [track, order, names @ ..] if order == "order" && !names.is_empty() => {
            let list = names
                .iter()
                .map(|name| parse_synth_fx(name))
                .collect::<Result<_, _>>()?;
            (track, SynthFxCommand::Order(list))
        }
        [track, on, name] if on == "on" || on == "off" => {
            (track, SynthFxCommand::On(parse_synth_fx(name)?, on == "on"))
        }
        _ => return Err(message.into()),
    };
    Ok(ConsoleCommand::SynthFx(parse_track(track)?, command))
}

/// Read points `x:y,x:y,...`, or `off` for no points.
fn parse_points(text: &str) -> Result<Vec<[f32; 2]>, String> {
    if text == "off" {
        return Ok(Vec::new());
    }
    text.split(',')
        .map(|point| {
            let (x, y) = point.trim().split_once(':').ok_or_else(|| {
                format!("`{point}` is not a point. Type x:y, for example 0.5:0.8.")
            })?;
            Ok([parse_number(x)?, parse_number(y)?])
        })
        .collect()
}

/// Read the words after `wavetable`.
fn parse_wavetable(rest: &str) -> Result<ConsoleCommand, String> {
    use sounder_dsp::wavebank::TableForm;
    let message = "Type `wavetable <TRACK>`, `wavetable <TRACK> <OSC> import <PATH>`, \
                   `wavetable <TRACK> <OSC> clip <CLIP>`, `wavetable <TRACK> <OSC> clear` \
                   `wavetable <TRACK> <OSC> remap <X:Y,...>|off`, `factory`, `formula`, \
                   `morph`, `normalize`, `dc`, `frame` or `stretch`.";
    let words = quoted_words(rest)?;
    let osc = |text: &str| match text.parse::<usize>() {
        Ok(n @ 1..=3) => Ok(n - 1),
        _ => Err(format!("`{text}` is not an oscillator. Type 1, 2 or 3.")),
    };
    let form = |options: &[String]| -> Result<TableForm, String> {
        match options {
            [] => Ok(TableForm::Auto),
            [option] => match option.split_once('=') {
                Some(("frames", n)) => Ok(TableForm::Frames(parse_number(n)?)),
                Some(("cut", n)) => Ok(TableForm::Cut(parse_number(n)?)),
                _ => Err(format!("`{option}` is not a form. Type frames=N or cut=N.")),
            },
            _ => Err("Give one form: frames=N or cut=N.".into()),
        }
    };
    let (track, command) = match words.as_slice() {
        [track] => (track, WavetableCommand::List),
        [track, n, import, path, options @ ..] if import == "import" => (
            track,
            WavetableCommand::Import(osc(n)?, PathBuf::from(path), form(options)?),
        ),
        [track, n, clip, id, options @ ..] if clip == "clip" => (
            track,
            WavetableCommand::Clip(osc(n)?, parse_clip(id)?, form(options)?),
        ),
        [track, n, clear] if clear == "clear" => (track, WavetableCommand::Clear(osc(n)?)),
        [track, n, factory, name @ ..] if factory == "factory" => (
            track,
            WavetableCommand::Factory(osc(n)?, (!name.is_empty()).then(|| name.join(" "))),
        ),
        [track, n, word, rest @ ..] if WAVE_EDITS.contains(&word.as_str()) => {
            (track, parse_wave_edit(osc(n)?, word, rest)?)
        }
        [track, n, remap, points] if remap == "remap" => (
            track,
            WavetableCommand::Remap(osc(n)?, parse_points(points)?),
        ),
        _ => return Err(message.into()),
    };
    Ok(ConsoleCommand::Wavetable(parse_track(track)?, command))
}

/// The words of the editor edits of the console `wavetable`.
const WAVE_EDITS: [&str; 6] = ["formula", "morph", "normalize", "dc", "frame", "stretch"];

/// Read an editor edit of oscillator `osc`: the word `word` and the words `rest` after it.
fn parse_wave_edit(osc: usize, word: &str, rest: &[String]) -> Result<WavetableCommand, String> {
    use sounder_dsp::wavedit::{Expr, FormulaFrames, MorphMode, WaveEdit};
    let frame_number = |text: &str| match parse_number::<usize>(text)? {
        0 => Err("Frames count from 1.".to_owned()),
        n => Ok(n - 1),
    };
    let edit = match (word, rest) {
        ("formula", [text, options @ ..]) => {
            let expr = Expr::parse(text).map_err(|e| format!("The formula has an error: {e}."))?;
            let frames = match options {
                [] => FormulaFrames::Table(if expr.uses_y() { 64 } else { 1 }),
                [option] => match option.split_once('=') {
                    Some(("frames", n)) => FormulaFrames::Table(parse_number(n)?),
                    Some(("frame", n)) => FormulaFrames::One(frame_number(n)?),
                    _ => return Err(format!("`{option}` is not frames=N or frame=N.")),
                },
                _ => return Err("Give one option: frames=N or frame=N.".into()),
            };
            WaveEdit::Formula {
                text: text.clone(),
                frames,
            }
        }
        ("morph", [mode, options @ ..]) => {
            let mode = match mode.as_str() {
                "crossfade" => MorphMode::Crossfade,
                "spectral" => MorphMode::Spectral,
                _ => {
                    return Err(format!(
                        "`{mode}` is not a morph. Type crossfade or spectral."
                    ));
                }
            };
            let (mut keys, mut frames) = (None, None);
            for option in options {
                match option.split_once('=') {
                    Some(("keys", list)) => {
                        keys = Some(
                            list.split(',')
                                .map(|n| frame_number(n.trim()))
                                .collect::<Result<_, _>>()?,
                        );
                    }
                    Some(("frames", n)) => frames = Some(parse_number(n)?),
                    _ => return Err(format!("`{option}` is not keys=N,N... or frames=N.")),
                }
            }
            return Ok(WavetableCommand::Morph(osc, keys, frames, mode));
        }
        ("normalize", []) => WaveEdit::Normalize,
        ("dc", []) => WaveEdit::RemoveDc,
        ("frame", [what, n]) => {
            let frame = frame_number(n)?;
            match what.as_str() {
                "add" => WaveEdit::AddFrame(frame),
                "copy" => WaveEdit::DuplicateFrame(frame),
                "remove" => WaveEdit::RemoveFrame(frame),
                _ => return Err(format!("`{what}` is not add, copy or remove.")),
            }
        }
        ("stretch", [amount]) => WaveEdit::Stretch(parse_number(amount)?),
        _ => {
            return Err(format!(
                "Type `wavetable <TRACK> <OSC> {word} ...` as the help shows."
            ));
        }
    };
    Ok(WavetableCommand::Edit(osc, edit))
}

/// One setting of a route in a console `mod` line.
#[derive(Debug, Clone, PartialEq)]
pub enum RouteOption {
    /// The amount from -1 to 1.
    Amount(f32),
    /// The curve from -1 to 1.
    Curve(f32),
    /// The polarity: `true` for bipolar.
    Bipolar(bool),
    /// The aux source by name, or `None` for no aux source.
    Aux(Option<String>),
    /// The route plays or not.
    On(bool),
}

/// Split a line into words. A text in double quotes is one word, also after `name=`.
fn quoted_words(line: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    let mut started = false;
    for c in line.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            c if c.is_whitespace() && !quoted => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            c => {
                word.push(c);
                started = true;
            }
        }
    }
    if quoted {
        return Err("A quote is not closed.".into());
    }
    if started {
        words.push(word);
    }
    Ok(words)
}

/// Read the words after `mod`.
fn parse_mod(rest: &str) -> Result<ConsoleCommand, String> {
    let message = "Type `mod <TRACK>`, `mod <TRACK> add <SOURCE> <PARAM> <AMOUNT>`, \
                   `mod <TRACK> set <N> ...` or `mod <TRACK> remove <N>`.";
    let words = quoted_words(rest)?;
    let route_number = |text: &str| {
        text.parse::<usize>()
            .ok()
            .and_then(|n| n.checked_sub(1))
            .ok_or_else(|| "Route numbers start at 1. Type `mod <TRACK>` to see them.".to_owned())
    };
    let command = match words.as_slice() {
        [track] => (track, ModCommand::List),
        [track, list] if list == "list" => (track, ModCommand::List),
        [track, add, source, param, amount, options @ ..] if add == "add" => {
            let mut options = parse_route_options(options)?;
            options.insert(0, RouteOption::Amount(parse_number(amount)?));
            (
                track,
                ModCommand::Add(source.clone(), param.clone(), options),
            )
        }
        [track, set, number, options @ ..] if set == "set" && !options.is_empty() => (
            track,
            ModCommand::Set(route_number(number)?, parse_route_options(options)?),
        ),
        [track, remove, number] if remove == "remove" => {
            (track, ModCommand::Remove(route_number(number)?))
        }
        [track, kind, number, settings @ ..]
            if matches!(kind.as_str(), "lfo" | "env" | "lane") && !settings.is_empty() =>
        {
            use crate::controller::mods::Modulator;
            let modulator = match kind.as_str() {
                "lfo" => Modulator::Lfo,
                "env" => Modulator::Env,
                _ => Modulator::Lane,
            };
            let pairs = settings
                .iter()
                .map(|word| {
                    word.split_once('=')
                        .map(|(k, v)| (k.to_owned(), v.to_owned()))
                        .ok_or_else(|| format!("`{word}` is not a setting. Type `name=value`."))
                })
                .collect::<Result<_, _>>()?;
            (
                track,
                ModCommand::Modulator(modulator, parse_number(number)?, pairs),
            )
        }
        _ => return Err(message.into()),
    };
    Ok(ConsoleCommand::Mod(parse_track(command.0)?, command.1))
}

/// Read the options of a route: `amount=A`, `curve=C`, `bipolar`, `unipolar`,
/// `aux=SOURCE`, `aux=off`, `on` and `off`.
fn parse_route_options(words: &[String]) -> Result<Vec<RouteOption>, String> {
    words
        .iter()
        .map(|word| {
            Ok(match word.split_once('=') {
                Some(("amount", value)) => RouteOption::Amount(parse_number(value)?),
                Some(("curve", value)) => RouteOption::Curve(parse_number(value)?),
                Some(("aux", "off")) => RouteOption::Aux(None),
                Some(("aux", source)) => RouteOption::Aux(Some(source.to_owned())),
                None if word == "bipolar" => RouteOption::Bipolar(true),
                None if word == "unipolar" => RouteOption::Bipolar(false),
                None if word == "on" => RouteOption::On(true),
                None if word == "off" => RouteOption::On(false),
                _ => {
                    return Err(format!(
                        "`{word}` is not a route option. Use amount=A, curve=C, bipolar, \
                         unipolar, aux=SOURCE, aux=off, on or off."
                    ));
                }
            })
        })
        .collect()
}

fn parse_track(value: &str) -> Result<TrackId, String> {
    let id: u32 = parse_number(value)?;
    if id == 0 {
        return Err("Track numbers start at 1. Type `tracks` to see them.".into());
    }
    Ok(TrackId(id))
}

/// Read the end of a command that adds a track: nothing, or `after <TRACK>`.
fn parse_after(words: &[&str]) -> Result<Option<TrackId>, String> {
    match words {
        [] => Ok(None),
        ["after", track] => parse_track(track).map(Some),
        _ => Err("Type `after <TRACK>` to put the new track next to a track.".into()),
    }
}

/// Read a mixer channel: a track number, a return track (`r1`) or `master`.
fn parse_target(value: &str) -> Result<ChannelTarget, String> {
    match value {
        "master" | "m" => Ok(ChannelTarget::Master),
        _ if value.starts_with('r') => parse_return(value).map(ChannelTarget::Return),
        _ => parse_track(value).map(ChannelTarget::Track),
    }
}

/// Read a return track, for example `r1`.
fn parse_return(value: &str) -> Result<ReturnId, String> {
    let message = || format!("`{value}` is not a return track. Type for example `r1`.");
    let number = value.strip_prefix('r').ok_or_else(message)?;
    match number.parse::<u32>() {
        Ok(id) if id > 0 => Ok(ReturnId(id)),
        _ => Err(message()),
    }
}

fn parse_pan(value: &str) -> Result<f32, String> {
    let pan: f32 = parse_number(value)?;
    if !(-1.0..=1.0).contains(&pan) {
        return Err("The pan must be -1 (left) to 1 (right).".into());
    }
    Ok(pan)
}

fn parse_pre_post(value: &str) -> Result<bool, String> {
    match value {
        "pre" => Ok(true),
        "post" => Ok(false),
        _ => Err(format!("Type `pre` or `post`, not `{value}`.")),
    }
}

/// Read a device, for example `d3` or `3`.
/// A position on the timeline: a bar, a beat in the bar and a tick in the beat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BarPosition {
    /// The bar, from 1.
    pub bar: u64,
    /// The beat in the bar, from 1.
    pub beat: u32,
    /// The tick in the beat, from 0.
    pub tick: u32,
}

impl BarPosition {
    /// Give the position in ticks for the time signature `signature`.
    pub fn ticks(self, signature: TimeSignature) -> f64 {
        let beat = f64::from(signature.ticks_per_beat());
        bar_to_ticks(self.bar, signature)
            + f64::from(self.beat.saturating_sub(1)) * beat
            + f64::from(self.tick)
    }
}

/// Read a position: `BAR`, `BAR.BEAT` or `BAR.BEAT.TICK`. Bars and beats start at 1.
fn parse_bar_position(value: &str) -> Result<BarPosition, String> {
    let message = || {
        format!(
            "`{value}` is not a position. Type BAR, BAR.BEAT or BAR.BEAT.TICK, for example `5.3`."
        )
    };
    let mut parts = value.split('.');
    let bar: u64 = parts
        .next()
        .and_then(|p| p.parse().ok())
        .ok_or_else(message)?;
    let beat: u32 = match parts.next() {
        Some(part) => part.parse().map_err(|_| message())?,
        None => 1,
    };
    let tick: u32 = match parts.next() {
        Some(part) => part.parse().map_err(|_| message())?,
        None => 0,
    };
    if bar == 0 || beat == 0 || parts.next().is_some() {
        return Err(message());
    }
    Ok(BarPosition { bar, beat, tick })
}

/// Split words into plain arguments and `key=value` options.
fn split_options<'a>(words: &[&'a str]) -> (Vec<&'a str>, Vec<(&'a str, &'a str)>) {
    let mut args = Vec::new();
    let mut options = Vec::new();
    for word in words {
        match word.split_once('=') {
            Some(option) => options.push(option),
            None => args.push(*word),
        }
    }
    (args, options)
}

/// Read a percent from 0 to 100 (`20` or `20%`) as a part from 0 to 1.
fn parse_part(value: &str) -> Result<f64, String> {
    let percent: f64 = parse_number(value.trim_end_matches('%'))?;
    if !(0.0..=100.0).contains(&percent) {
        return Err("A percent must be 0 to 100.".into());
    }
    Ok(percent / 100.0)
}

/// Read note numbers from 1, separated by commas (`1,3,4`). Give indices from 0.
fn parse_note_numbers(value: &str) -> Result<Vec<usize>, String> {
    value.split(',').map(parse_position).collect()
}

/// Read a number of type `T` with a name for the error message.
fn number_of<T: std::str::FromStr>(args: &[&str], index: usize, what: &str) -> Result<T, String> {
    let value = args
        .get(index)
        .ok_or_else(|| format!("The {what} is missing."))?;
    parse_number(value)
}

/// Read the value of a drum note change and check its range.
fn parse_offset(kind: OffsetKind, args: &[&str]) -> Result<NoteTool, String> {
    let value: i8 = number_of(args, 0, "value")?;
    let max = kind.max();
    if !(-max..=max).contains(&value) {
        return Err(format!("The value must be -{max} to {max}."));
    }
    Ok(NoteTool::Offset(kind, value))
}

/// Read a note tool and its arguments for `transform`.
fn parse_note_tool(name: &str, args: &[&str]) -> Result<NoteTool, String> {
    let n = |index: usize, what: &str| number_of::<f64>(args, index, what);
    Ok(match name {
        "scale" => NoteTool::TransposeInScale(number_of(args, 0, "number of scale steps")?),
        "invert" => NoteTool::Invert,
        "reverse" => NoteTool::Reverse,
        "stretch" => NoteTool::Stretch(n(0, "factor")?.clamp(0.01, 100.0)),
        "humanize" => NoteTool::Humanize {
            timing: n(0, "time in ticks")?,
            velocity: parse_midi_value(args.get(1).ok_or("The velocity is missing.")?)?,
            length: args.get(2).map_or(Ok(0.0), |v| parse_part(v))?,
        },
        "strum" => NoteTool::Strum(n(0, "time in ticks")?),
        "arp" => NoteTool::Arpeggiate(
            n(0, "step in ticks")?.max(1.0),
            args.get(1)
                .map_or(Some(ArpOrder::Up), |o| ArpOrder::parse(o))
                .ok_or("The order is up, down, updown or random.")?,
        ),
        "chop" => NoteTool::Chop(number_of::<usize>(args, 0, "number of parts")?.clamp(1, 64)),
        "join" => NoteTool::Join,
        "ramp" => NoteTool::VelocityRamp(
            parse_velocity(args.first().ok_or("The first velocity is missing.")?)?,
            parse_velocity(args.get(1).ok_or("The last velocity is missing.")?)?,
        ),
        "spread" => NoteTool::VelocitySpread(n(0, "factor")?.clamp(0.0, 10.0)),
        "length" => NoteTool::SetLength(n(0, "length in ticks")?.max(1.0)),
        "mute" => NoteTool::Mute(parse_on_off(args.first().ok_or("Type `on` or `off`.")?)?),
        "chance" => {
            let percent: u8 = number_of(args, 0, "chance")?;
            NoteTool::Chance(percent.clamp(1, 100))
        }
        "velrange" => NoteTool::VelocityRange(number_of(args, 0, "velocity range")?),
        "pitchoffset" => parse_offset(OffsetKind::Pitch, args)?,
        "panoffset" => parse_offset(OffsetKind::Pan, args)?,
        "decayoffset" => parse_offset(OffsetKind::Decay, args)?,
        _ => return Err(format!("`{name}` is not a transform tool. Type `help`.")),
    })
}

/// Read a generator and its arguments for `generate`.
fn parse_generator(
    name: &str,
    args: &[&str],
    options: &[(&str, &str)],
) -> Result<Generator, String> {
    let option = |key: &str| options.iter().find_map(|(k, v)| (*k == key).then_some(*v));
    let n = |index: usize, what: &str| number_of::<f64>(args, index, what);
    Ok(match name {
        "euclid" => Generator::Euclid(Euclid {
            steps: number_of::<usize>(args, 0, "number of steps")?.clamp(1, 64),
            pulses: number_of(args, 1, "number of pulses")?,
            rotation: number_of(args, 2, "rotation")?,
            pitch: parse_midi_value(args.get(3).ok_or("The pitch is missing.")?)?,
            step: n(4, "step in ticks")?.max(1.0),
        }),
        "chords" => Generator::Chords(Chords {
            degrees: args
                .first()
                .ok_or("The scale degrees are missing, for example `1,6,4,5`.")?
                .split(',')
                .map(|d| parse_number::<u8>(d).map(|d| d.clamp(1, 28)))
                .collect::<Result<_, _>>()?,
            kind: match args.get(1).copied() {
                None | Some("triad") => ChordKind::Triad,
                Some("seventh") => ChordKind::Seventh,
                Some(other) => return Err(format!("`{other}` is not triad or seventh.")),
            },
            inversion: option("inv").map_or(Ok(0), parse_number)?,
            octave: option("oct").map_or(Ok(4), parse_number)?,
            length: option("len").map_or(Ok(f64::from(TICKS_PER_QUARTER) * 4.0), parse_ticks)?,
        }),
        "melody" => Generator::Melody(Melody {
            step: n(0, "step in ticks")?.max(1.0),
            low: parse_midi_value(args.get(1).ok_or("The lowest note is missing.")?)?,
            high: parse_midi_value(args.get(2).ok_or("The highest note is missing.")?)?,
            rests: option("rests").map_or(Ok(0.0), parse_part)?,
            seed: option("seed").map_or(Ok(1), parse_number)?,
        }),
        "bass" => Generator::Bass {
            source: parse_clip_ref(args.first().ok_or("The chord clip is missing.")?)?,
            step: n(1, "step in ticks")?.max(1.0),
            octaves: option("oct").map_or(Ok(1), parse_number)?,
        },
        _ => return Err(format!("`{name}` is not a generator. Type `help`.")),
    })
}

/// Read a project scale: a root note name (`c`, `f#`) and a scale name (`minor`, `harmonic minor`).
pub(crate) fn parse_scale(root: &str, scale: &str) -> Result<ProjectScale, String> {
    let root_index = NOTE_NAMES
        .iter()
        .position(|name| name.eq_ignore_ascii_case(root))
        .ok_or_else(|| format!("`{root}` is not a note name. Type C, C#, D, … B."))?;
    let scale = Scale::ALL
        .into_iter()
        .find(|s| s.name().eq_ignore_ascii_case(scale))
        .ok_or_else(|| {
            let names: Vec<&str> = Scale::ALL.iter().map(|s| s.name()).collect();
            format!("`{scale}` is not a scale. Scales: {}.", names.join(", "))
        })?;
    Ok(ProjectScale {
        root: root_index as u8,
        scale,
    })
}

/// Read a MIDI clip: a timeline clip (`c3`) or a slot (`TRACK:SCENE`, like `10:2`).
fn parse_clip_ref(value: &str) -> Result<ClipRef, String> {
    match value.split_once(':') {
        Some((track, scene)) => Ok(ClipRef::Slot(parse_track(track)?, parse_scene(scene)?)),
        None => parse_clip(value).map(ClipRef::Timeline),
    }
}

/// Read an automation owner: a track (`3`), a slot (`TRACK:SCENE`, like
/// `10:2`) or the envelopes of a timeline clip (`TRACK:cCLIP`, like `10:c4`).
pub fn parse_owner(value: &str) -> Result<AutomationOwner, String> {
    match value.split_once(':') {
        Some((track, clip)) if clip.starts_with('c') => Ok(AutomationOwner::Clip(
            parse_track(track)?,
            parse_clip(clip)?,
        )),
        Some((track, scene)) => Ok(AutomationOwner::Slot(
            parse_track(track)?,
            parse_scene(scene)?,
        )),
        None if value == "master" => Ok(AutomationOwner::Master),
        None if value.starts_with('r') => value[1..]
            .parse()
            .map(|id| AutomationOwner::Return(ReturnId(id)))
            .map_err(|_| format!("`{value}` is not a return track. Type for example `r1`.")),
        None => parse_track(value).map(AutomationOwner::Track),
    }
}

fn parse_automation_target(value: &str) -> Result<AutomationTarget, String> {
    AutomationTarget::parse(value).ok_or_else(|| {
        format!(
            "`{value}` is not an automation target. Type volume, pan, mute, xfade, send:r1, d3:2 or inst:4."
        )
    })
}

/// Read the value of a parameter: a number in its stored unit (the step number
/// for a parameter with steps), or a text with the unit such as `50 %`,
/// `250 ms` or `Saw`. An amount also takes a percent without its sign (`50`).
///
/// # Errors
///
/// Gives a message if the text is not a value of the parameter.
pub fn parse_param_value(info: &ParamInfo, text: &str) -> Result<f32, String> {
    match text.parse::<f32>() {
        Ok(number) if info.unit != Unit::Percent => Ok(info.clamp(number)),
        _ => info
            .parse(text)
            .ok_or_else(|| format!("`{text}` is not a value of {}.", info.name)),
    }
}

/// Read an automation value: a number, a gain in dB (`-6db`), or `on` and `off` (1 and 0).
pub fn parse_automation_value(value: &str) -> Result<f32, String> {
    match value {
        "on" => return Ok(1.0),
        "off" => return Ok(0.0),
        _ => {}
    }
    match value.to_ascii_lowercase().strip_suffix("db") {
        Some(db) => Ok(db_to_gain(parse_number(db.trim_end())?)),
        None => parse_number(value),
    }
}

/// Read a length in ticks (more than 0).
fn parse_ticks(value: &str) -> Result<f64, String> {
    let ticks: f64 = parse_number(value)?;
    if ticks.is_nan() || ticks <= 0.0 {
        return Err("The length must be more than 0 ticks.".into());
    }
    Ok(ticks)
}

/// Read a percent from 0 to 100. Give a part from 0 to 1.
fn parse_percent(value: &str) -> Result<f32, String> {
    let percent: f32 = parse_number(value.trim_end_matches('%'))?;
    if !(0.0..=100.0).contains(&percent) {
        return Err("The strength must be 0 to 100 %.".into());
    }
    Ok(percent / 100.0)
}

/// Read a clip ID: `c3` or `3`.
fn parse_clip(value: &str) -> Result<ClipId, String> {
    let number = value.strip_prefix('c').unwrap_or(value);
    match number.parse::<u32>() {
        Ok(id) if id > 0 => Ok(ClipId(id)),
        _ => Err(format!(
            "`{value}` is not a clip. Type for example `c3`. `clips` shows the clips."
        )),
    }
}

fn parse_device(value: &str) -> Result<DeviceId, String> {
    let number = value.strip_prefix('d').unwrap_or(value);
    match number.parse::<u32>() {
        Ok(id) if id > 0 => Ok(DeviceId(id)),
        _ => Err(format!(
            "`{value}` is not a device. Type for example `d3`. `fx <CHANNEL>` shows the devices."
        )),
    }
}

/// Read a rack: a device (`d3`) or a track with an instrument rack (`4`).
fn parse_rack(value: &str) -> Result<RackOwner, String> {
    if value.starts_with('d') {
        parse_device(value).map(RackOwner::Device)
    } else {
        parse_track(value).map(RackOwner::Instrument)
    }
}

/// Read a chain or a pad number (from 1). Give the index (from 0).
fn parse_chain(value: &str) -> Result<usize, String> {
    let number: usize = parse_number(value)?;
    number
        .checked_sub(1)
        .ok_or_else(|| "Chain and pad numbers start at 1.".into())
}

/// Read a device kind.
fn parse_kind(value: &str) -> Result<DeviceKind, String> {
    DeviceKind::parse(value).ok_or_else(|| {
        format!("`{value}` is not a device. Type for example eq, reverb, chord or audiorack.")
    })
}

/// Read a chain position (from 1). Give the index (from 0).
fn parse_position(value: &str) -> Result<usize, String> {
    let number: usize = parse_number(value)?;
    number
        .checked_sub(1)
        .ok_or_else(|| "Positions start at 1.".into())
}

/// Read a scene number (from 1). Give the scene index (from 0).
fn parse_scene(value: &str) -> Result<usize, String> {
    let scene: usize = parse_number(value)?;
    if scene == 0 {
        return Err("Scene numbers start at 1. Type `session` to see them.".into());
    }
    Ok(scene - 1)
}

/// Read a key name as `egui` names it, for example `q` (gives `Q`) or `F5`.
fn parse_key(value: &str) -> Result<String, String> {
    let name = if value.chars().count() == 1 {
        value.to_uppercase()
    } else {
        value.to_owned()
    };
    eframe::egui::Key::from_name(&name)
        .map(|key| key.name().to_owned())
        .ok_or_else(|| format!("`{value}` is not a key name. Use for example `Q`, `5` or `F5`."))
}

/// Read the target of `mapkey`: `scene <SCENE>`, `slot <TRACK> <SCENE>`,
/// `mute <CHANNEL>`, `solo <CHANNEL>` or `fx <DEVICE> <N>`.
fn parse_key_target(kind: &str, words: &[&str]) -> Result<LearnTarget, String> {
    Ok(match (kind, words) {
        ("scene", [scene]) => match parse_scene_choice(scene)? {
            SceneChoice::Index(scene) => LearnTarget::LaunchScene(scene),
            SceneChoice::Selected => LearnTarget::LaunchSelectedScene,
            SceneChoice::Up => LearnTarget::SceneUp,
            SceneChoice::Down => LearnTarget::SceneDown,
        },
        ("slot", [track, scene]) => {
            LearnTarget::LaunchSlot(parse_track(track)?, parse_scene(scene)?)
        }
        ("mute", [channel]) => LearnTarget::Mute(parse_target(channel)?),
        ("solo", [channel]) => LearnTarget::Solo(parse_target(channel)?),
        ("fx", [device, index]) => {
            LearnTarget::Device(parse_device(device)?, parse_param_index(index)?)
        }
        _ => {
            return Err(
                "The target must be `scene <SCENE>`, `slot <TRACK> <SCENE>`, `mute <CHANNEL>`, \
                 `solo <CHANNEL>` or `fx <DEVICE> <N>`."
                    .into(),
            );
        }
    })
}

/// Read a scene number, `selected`, `up` or `down`.
fn parse_scene_choice(value: &str) -> Result<SceneChoice, String> {
    Ok(match value {
        "selected" => SceneChoice::Selected,
        "up" => SceneChoice::Up,
        "down" => SceneChoice::Down,
        scene => SceneChoice::Index(parse_scene(scene)?),
    })
}

/// Read a follow action: `off`, or `A [B] [CHANCE] [TIME]`.
fn parse_follow(words: &[&str]) -> Result<Option<FollowSpec>, String> {
    let kind = |word: &str| {
        FollowKind::parse(word).ok_or_else(|| {
            format!(
                "`{word}` is not a follow action. Type none, stop, again, previous, next, first, last, any or other."
            )
        })
    };
    let (a, rest) = match words {
        ["off"] => return Ok(None),
        [a, rest @ ..] => (kind(a)?, rest),
        [] => return Err("Type the follow action A.".into()),
    };
    let mut spec = FollowSpec {
        a,
        b: FollowKind::None,
        chance_a: 1.0,
        bars: Some(1.0),
    };
    let mut rest = rest;
    if let [b, more @ ..] = rest
        && let Some(b) = FollowKind::parse(b)
    {
        spec.b = b;
        rest = more;
    }
    if let [chance, more @ ..] = rest
        && chance.ends_with('%')
    {
        spec.chance_a = parse_percent(chance)?;
        rest = more;
    }
    match rest {
        [] => {}
        ["linked"] => spec.bars = None,
        [bars] => {
            let bars: f64 = parse_number(bars)?;
            if bars.is_nan() || bars <= 0.0 {
                return Err("The follow time must be more than 0 bars.".into());
            }
            spec.bars = Some(bars);
        }
        _ => return Err("Too many values. Type `help` to see `scenefollow`.".into()),
    }
    Ok(Some(spec))
}

fn parse_quantization(value: &str) -> Result<Quantization, String> {
    Quantization::parse(value).ok_or_else(|| {
        format!("`{value}` is not a launch grid. Type none, 1/16, 1/8, 1/4, 1, 2 or 4.")
    })
}

fn parse_loop_bars(value: &str) -> Result<u64, String> {
    let bars: u64 = parse_number(value)?;
    if !(1..=MAX_LOOP_BARS).contains(&bars) {
        return Err(format!(
            "The loop length must be 1 to {MAX_LOOP_BARS} bars."
        ));
    }
    Ok(bars)
}

/// Read the optional length of a slot recording: bars, `open`, or nothing for the
/// length of the scene.
fn parse_record_length(rest: &[&str]) -> Result<RecordLength, String> {
    Ok(match rest.first() {
        None => RecordLength::Line,
        Some(&"open") => RecordLength::Open,
        Some(bars) => RecordLength::Bars(parse_number(bars)?),
    })
}

fn parse_tempo(value: &str) -> Result<f64, String> {
    let bpm: f64 = parse_number(value)?;
    if !(MIN_TEMPO..=MAX_TEMPO).contains(&bpm) {
        return Err(format!("The tempo must be {MIN_TEMPO} to {MAX_TEMPO} BPM."));
    }
    Ok(bpm)
}

pub fn parse_signature(value: &str) -> Result<TimeSignature, String> {
    let message =
        || format!("`{value}` is not a correct time signature. Type for example `4/4` or `6/8`.");
    let (numerator, denominator) = value.split_once('/').ok_or_else(message)?;
    let numerator: u8 = numerator.parse().map_err(|_| message())?;
    let denominator: u8 = denominator.parse().map_err(|_| message())?;
    TimeSignature::new(numerator, denominator).ok_or_else(message)
}

fn parse_frequency(value: &str) -> Result<f32, String> {
    let hz: f32 = parse_number(value)?;
    if !(MIN_FREQUENCY..=MAX_FREQUENCY).contains(&hz) {
        return Err(format!(
            "The frequency must be {MIN_FREQUENCY} to {MAX_FREQUENCY} Hz."
        ));
    }
    Ok(hz)
}

/// Read a gain as a linear gain (`0.5`) or in decibels (`-6db`).
///
/// The highest gain is `max_db` dB.
fn parse_gain(value: &str, max_db: f32) -> Result<f32, String> {
    let lower = value.to_ascii_lowercase();
    let max_gain = db_to_gain(max_db);
    let gain = match lower.strip_suffix("db") {
        Some(db) => {
            let db: f32 = db
                .parse()
                .map_err(|_| format!("`{value}` is not a level in dB."))?;
            if db > max_db {
                return Err(format!("The level must be {max_db} dB or less."));
            }
            db_to_gain(db)
        }
        None => parse_number(&lower)?,
    };
    // A small tolerance: `db_to_gain` of 0 dB is not always exactly 1.
    if !(0.0..=max_gain + 1e-6).contains(&gain) {
        return Err(format!("The gain must be 0 to {max_gain:.0}."));
    }
    Ok(gain.min(max_gain))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_line_is_no_command() {
        assert_eq!(parse("   "), Ok(None));
    }

    #[test]
    fn reads_transport_commands() {
        assert_eq!(parse("play"), Ok(Some(ConsoleCommand::Play)));
        assert_eq!(parse("stop"), Ok(Some(ConsoleCommand::Stop)));
        assert_eq!(parse("pos"), Ok(Some(ConsoleCommand::Position)));
        assert_eq!(parse("goto 5"), Ok(Some(ConsoleCommand::Goto(5))));
        assert!(parse("goto 0").is_err());
        assert!(parse("play now").is_err());
    }

    #[test]
    fn reads_tempo() {
        assert_eq!(parse("tempo 128.5"), Ok(Some(ConsoleCommand::Tempo(128.5))));
        assert!(parse("tempo 10").is_err());
        assert!(parse("tempo 1000").is_err());
        assert!(parse("tempo").is_err());
    }

    #[test]
    fn reads_time_signature() {
        let six_eight = TimeSignature::new(6, 8).unwrap();
        assert_eq!(
            parse("sig 6/8"),
            Ok(Some(ConsoleCommand::Signature(six_eight)))
        );
        assert!(parse("sig 4/3").is_err());
        assert!(parse("sig 4").is_err());
        assert!(parse("sig x/4").is_err());
    }

    #[test]
    fn reads_loop_commands() {
        assert_eq!(
            parse("loop 3 4"),
            Ok(Some(ConsoleCommand::Loop {
                start_bar: 3,
                bars: 4
            }))
        );
        assert_eq!(
            parse("loop on"),
            Ok(Some(ConsoleCommand::LoopEnabled(true)))
        );
        assert_eq!(
            parse("loop off"),
            Ok(Some(ConsoleCommand::LoopEnabled(false)))
        );
        assert!(parse("loop 0 4").is_err());
        assert!(parse("loop 1 0").is_err());
        assert!(parse("loop maybe").is_err());
        assert!(parse("loop").is_err());
    }

    #[test]
    fn reads_metronome_switch() {
        assert_eq!(
            parse("metro off"),
            Ok(Some(ConsoleCommand::Metronome(false)))
        );
        assert!(parse("metro").is_err());
    }

    #[test]
    fn reads_load_with_spaces_in_path() {
        assert_eq!(
            parse("load /tmp/my song.wav"),
            Ok(Some(ConsoleCommand::Load(PathBuf::from(
                "/tmp/my song.wav"
            ))))
        );
        assert_eq!(
            parse("load \"/tmp/a b.flac\""),
            Ok(Some(ConsoleCommand::Load(PathBuf::from("/tmp/a b.flac"))))
        );
        assert!(parse("load").is_err());
        assert!(parse("loader").is_err());
    }

    #[test]
    fn reads_track_commands() {
        assert_eq!(parse("tracks"), Ok(Some(ConsoleCommand::Tracks)));
        assert_eq!(
            parse("remove 2"),
            Ok(Some(ConsoleCommand::Remove(TrackId(2))))
        );
        assert_eq!(
            parse("cliploop c3 4"),
            Ok(Some(ConsoleCommand::ClipLoop(ClipId(3), Some(4))))
        );
        assert_eq!(
            parse("cliploop 3 off"),
            Ok(Some(ConsoleCommand::ClipLoop(ClipId(3), None)))
        );
        assert!(parse("remove 0").is_err());
    }

    fn pos(bar: u64, beat: u32, tick: u32) -> BarPosition {
        BarPosition { bar, beat, tick }
    }

    #[test]
    fn reads_bar_positions() {
        assert_eq!(parse_bar_position("5"), Ok(pos(5, 1, 0)));
        assert_eq!(parse_bar_position("5.3"), Ok(pos(5, 3, 0)));
        assert_eq!(parse_bar_position("5.3.240"), Ok(pos(5, 3, 240)));
        assert!(parse_bar_position("0").is_err());
        assert!(parse_bar_position("2.0").is_err());
        assert!(parse_bar_position("2.1.0.1").is_err());
        assert!(parse_bar_position("x").is_err());
        let four_four = TimeSignature::default();
        assert_eq!(pos(2, 3, 10).ticks(four_four), 3_840.0 + 1_920.0 + 10.0);
    }

    #[test]
    fn reads_timeline_commands() {
        assert_eq!(parse("clips"), Ok(Some(ConsoleCommand::Clips)));
        assert_eq!(
            parse("move c2 5.2"),
            Ok(Some(ConsoleCommand::Move(ClipId(2), pos(5, 2, 0), None)))
        );
        assert_eq!(
            parse("move c2 5 3"),
            Ok(Some(ConsoleCommand::Move(
                ClipId(2),
                pos(5, 1, 0),
                Some(TrackId(3))
            )))
        );
        assert_eq!(
            parse("trim c1 end 9"),
            Ok(Some(ConsoleCommand::Trim(ClipId(1), false, pos(9, 1, 0))))
        );
        assert!(parse("trim c1 middle 9").is_err());
        assert_eq!(
            parse("split c4 3.3"),
            Ok(Some(ConsoleCommand::Split(ClipId(4), pos(3, 3, 0))))
        );
        assert_eq!(
            parse("dup c4"),
            Ok(Some(ConsoleCommand::Duplicate(ClipId(4))))
        );
        assert_eq!(parse("copy 4"), Ok(Some(ConsoleCommand::Copy(ClipId(4)))));
        assert_eq!(
            parse("paste 2 7"),
            Ok(Some(ConsoleCommand::Paste(TrackId(2), pos(7, 1, 0))))
        );
        assert_eq!(parse("del c4"), Ok(Some(ConsoleCommand::Delete(ClipId(4)))));
        assert_eq!(
            parse("warp c4 128"),
            Ok(Some(ConsoleCommand::Warp(ClipId(4), Some(128.0))))
        );
        assert_eq!(
            parse("warp c4 off"),
            Ok(Some(ConsoleCommand::Warp(ClipId(4), None)))
        );
        assert_eq!(parse("undo"), Ok(Some(ConsoleCommand::Undo)));
        assert_eq!(parse("redo"), Ok(Some(ConsoleCommand::Redo)));
        assert_eq!(
            parse("rec on"),
            Ok(Some(ConsoleCommand::ArrangementRecord(true)))
        );
        assert_eq!(
            parse("addclip 2 3.2 /tmp/a b.wav"),
            Ok(Some(ConsoleCommand::AddClip(
                TrackId(2),
                pos(3, 2, 0),
                PathBuf::from("/tmp/a b.wav")
            )))
        );
        assert!(parse("addclip 2 3.2").is_err());
        assert!(parse("move c0 1").is_err());
    }

    #[test]
    fn reads_channel_gain() {
        assert_eq!(
            parse("gain 1 2"),
            Ok(Some(ConsoleCommand::Gain(
                ChannelTarget::Track(TrackId(1)),
                2.0
            )))
        );
        let Ok(Some(ConsoleCommand::Gain(target, gain))) = parse("gain r2 6db") else {
            panic!("`gain r2 6db` must give a gain");
        };
        assert_eq!(target, ChannelTarget::Return(ReturnId(2)));
        assert!((gain - 1.995).abs() < 1e-3);
        assert!(parse("gain 1 13db").is_err());
        assert!(parse("gain 1 5").is_err());
        assert!(parse("gain r0 1").is_err());
    }

    #[test]
    fn reads_mixer_commands() {
        let master = ChannelTarget::Master;
        assert_eq!(
            parse("pan master -0.5"),
            Ok(Some(ConsoleCommand::Pan(master, -0.5)))
        );
        assert_eq!(
            parse("padmute 2 16 on"),
            Ok(Some(ConsoleCommand::PadMute(TrackId(2), 15, true)))
        );
        assert_eq!(
            parse("padsolo 2 1 off"),
            Ok(Some(ConsoleCommand::PadSolo(TrackId(2), 0, false)))
        );
        assert_eq!(
            parse("padclear 2"),
            Ok(Some(ConsoleCommand::PadClear(TrackId(2))))
        );
        assert!(parse("padmute 2 17 on").is_err());
        assert_eq!(
            parse("mute m on"),
            Ok(Some(ConsoleCommand::Mute(master, true)))
        );
        assert_eq!(
            parse("solo 3 off"),
            Ok(Some(ConsoleCommand::Solo(
                ChannelTarget::Track(TrackId(3)),
                false
            )))
        );
        assert_eq!(parse("mixer"), Ok(Some(ConsoleCommand::Mixer)));
        assert_eq!(parse("meters"), Ok(Some(ConsoleCommand::Meters)));
        assert!(parse("pan 1 2").is_err());
        assert!(parse("mute 1").is_err());
    }

    #[test]
    fn reads_return_commands() {
        assert_eq!(
            parse("addreturn"),
            Ok(Some(ConsoleCommand::AddReturn(String::new())))
        );
        assert_eq!(
            parse("addreturn Long Reverb"),
            Ok(Some(ConsoleCommand::AddReturn("Long Reverb".into())))
        );
        assert_eq!(
            parse("removereturn r2"),
            Ok(Some(ConsoleCommand::RemoveReturn(ReturnId(2))))
        );
        assert!(parse("removereturn 2").is_err());
    }

    #[test]
    fn reads_fx_commands() {
        assert_eq!(
            parse("fx r1"),
            Ok(Some(ConsoleCommand::Fx(ChannelTarget::Return(ReturnId(1)))))
        );
        assert_eq!(
            parse("addfx master reverb"),
            Ok(Some(ConsoleCommand::AddFx(
                ChannelTarget::Master,
                DeviceKind::Reverb
            )))
        );
        assert_eq!(
            parse("removefx d3"),
            Ok(Some(ConsoleCommand::RemoveFx(DeviceId(3))))
        );
        assert_eq!(
            parse("movefx 3 1"),
            Ok(Some(ConsoleCommand::MoveFx(DeviceId(3), 0)))
        );
        assert_eq!(
            parse("bypass d2 on"),
            Ok(Some(ConsoleCommand::Bypass(DeviceId(2), true)))
        );
        assert_eq!(
            parse("fxparam d2 1 -24"),
            Ok(Some(ConsoleCommand::FxParam(DeviceId(2), 0, "-24".into())))
        );
        assert_eq!(
            parse("learnfx d2 3"),
            Ok(Some(ConsoleCommand::LearnFx(DeviceId(2), 2)))
        );
        assert!(parse("addfx 1 flute").is_err());
        assert!(parse("removefx d0").is_err());
        assert!(parse("movefx d1 0").is_err());
        assert_eq!(
            parse("movefxto d3 2"),
            Ok(Some(ConsoleCommand::MoveFxTo(
                DeviceId(3),
                ChannelTarget::Track(TrackId(2))
            )))
        );
        assert_eq!(
            parse("dupfx d3"),
            Ok(Some(ConsoleCommand::DupFx(DeviceId(3))))
        );
        assert_eq!(
            parse("copyfx d3"),
            Ok(Some(ConsoleCommand::CopyFx(DeviceId(3))))
        );
        assert_eq!(
            parse("pastefx m"),
            Ok(Some(ConsoleCommand::PasteFx(ChannelTarget::Master)))
        );
        assert_eq!(
            parse("favorite d4 2"),
            Ok(Some(ConsoleCommand::Favorite(DeviceId(4), 1)))
        );
        assert!(parse("favorite d4 0").is_err());
    }

    #[test]
    fn reads_send() {
        assert_eq!(
            parse("send 1 r1 -6db pre"),
            Ok(Some(ConsoleCommand::Send {
                track: TrackId(1),
                target: ReturnId(1),
                level: sounder_core::level::db_to_gain(-6.0),
                pre_fader: true
            }))
        );
        let Ok(Some(ConsoleCommand::Send { pre_fader, .. })) = parse("send 1 r1 0.5") else {
            panic!("`send 1 r1 0.5` must give a send");
        };
        assert!(!pre_fader);
        assert!(parse("send 1 r1 0.5 middle").is_err());
        assert!(parse("latency 2 256").is_err());
    }

    #[test]
    fn reads_session_commands() {
        use ConsoleCommand as C;
        assert_eq!(parse("session"), Ok(Some(C::Session)));
        assert_eq!(parse("launch 2 3"), Ok(Some(C::LaunchSlot(TrackId(2), 2))));
        assert_eq!(
            parse("release 2 1"),
            Ok(Some(C::ReleaseSlot(TrackId(2), 0)))
        );
        assert_eq!(parse("scene 1"), Ok(Some(C::LaunchScene(Some(0)))));
        assert_eq!(parse("stopclip all"), Ok(Some(C::StopClip(None))));
        assert_eq!(parse("stopclip 4"), Ok(Some(C::StopClip(Some(TrackId(4))))));
        assert_eq!(parse("arrangement"), Ok(Some(C::BackToArrangement)));
        assert_eq!(
            parse("quant 1/16"),
            Ok(Some(C::Quantization(Quantization::Sixteenth)))
        );
        assert_eq!(
            parse("quant none"),
            Ok(Some(C::Quantization(Quantization::None)))
        );
        assert_eq!(parse("addscene Drop"), Ok(Some(C::AddScene("Drop".into()))));
        assert_eq!(
            parse("slotmode 1 2 gate"),
            Ok(Some(C::SlotMode(TrackId(1), 1, LaunchMode::Gate)))
        );
        assert_eq!(
            parse("slotloop 1 2 off"),
            Ok(Some(C::SlotLoop(
                TrackId(1),
                1,
                SlotLoop::Set(ClipRepeat::Once)
            )))
        );
        let value = |text: &str| match parse(&format!("slotloop 1 2 {text}")) {
            Ok(Some(C::SlotLoop(_, _, value))) => Some(value),
            _ => None,
        };
        assert_eq!(value("on"), Some(SlotLoop::On));
        assert_eq!(value("fill"), Some(SlotLoop::Set(ClipRepeat::Fill)));
        assert_eq!(value("free"), Some(SlotLoop::Set(ClipRepeat::Loop)));
        assert_eq!(value("3"), Some(SlotLoop::Set(ClipRepeat::Times(3))));
        assert_eq!((value("0"), value("65"), value("x")), (None, None, None));
        assert!(parse("scene 0").is_err());
        assert!(parse("quant 3").is_err());
        assert!(parse("slotmode 1 1 hold").is_err());
        assert!(parse("launch 1").is_err());
    }

    #[test]
    fn reads_loadslot_with_spaces_in_path() {
        assert_eq!(
            parse("loadslot 3 2 /tmp/my loop.wav"),
            Ok(Some(ConsoleCommand::LoadSlot(
                TrackId(3),
                1,
                PathBuf::from("/tmp/my loop.wav")
            )))
        );
        assert!(parse("loadslot 3 2").is_err());
        assert!(parse("loadslot x 2 /a.wav").is_err());
    }

    #[test]
    fn reads_frequency() {
        assert_eq!(
            parse("freq 220"),
            Ok(Some(ConsoleCommand::Frequency(220.0)))
        );
        assert!(parse("freq 5").is_err());
        assert!(parse("freq abc").is_err());
        assert!(parse("freq").is_err());
    }

    #[test]
    fn reads_linear_volume() {
        assert_eq!(parse("vol 0.5"), Ok(Some(ConsoleCommand::Volume(0.5))));
        assert!(parse("vol 1.5").is_err());
        assert!(parse("vol -0.1").is_err());
    }

    #[test]
    fn reads_volume_in_db() {
        let Ok(Some(ConsoleCommand::Volume(gain))) = parse("vol -6dB") else {
            panic!("`vol -6dB` must give a volume");
        };
        assert!((gain - 0.501).abs() < 1e-3);
        assert!(parse("vol 3db").is_err());
        assert!(parse("vol xdb").is_err());
    }

    #[test]
    fn reads_other_commands() {
        assert_eq!(parse("peak"), Ok(Some(ConsoleCommand::Peak)));
        assert_eq!(parse("info"), Ok(Some(ConsoleCommand::Info)));
        assert_eq!(parse("cpu"), Ok(Some(ConsoleCommand::Cpu)));
        assert_eq!(parse("devices"), Ok(Some(ConsoleCommand::Devices)));
        assert_eq!(parse("help"), Ok(Some(ConsoleCommand::Help)));
        assert_eq!(parse("quit"), Ok(Some(ConsoleCommand::Quit)));
        assert!(parse("quit now").is_err());
    }

    #[test]
    fn reads_plugin_commands() {
        assert_eq!(parse("plugins"), Ok(Some(ConsoleCommand::Plugins)));
        assert_eq!(
            parse("pluginfolders"),
            Ok(Some(ConsoleCommand::PluginFolders))
        );
        // An agent has the console too: only the user changes the folders.
        assert!(parse("pluginfolders add clap /tmp").is_err());
        assert_eq!(parse("rescan"), Ok(Some(ConsoleCommand::Rescan)));
        assert_eq!(
            parse("addplugin 2 org.example.verb"),
            Ok(Some(ConsoleCommand::AddPlugin(
                ChannelTarget::Track(TrackId(2)),
                "org.example.verb".into()
            )))
        );
        assert_eq!(
            parse("addplugin master 3"),
            Ok(Some(ConsoleCommand::AddPlugin(
                ChannelTarget::Master,
                "3".into()
            )))
        );
        assert_eq!(
            parse("plugintrack 1"),
            Ok(Some(ConsoleCommand::PluginTrack("1".into(), None)))
        );
        assert_eq!(
            parse("window d4"),
            Ok(Some(ConsoleCommand::DeviceWindow(DeviceId(4))))
        );
        assert_eq!(
            parse("window 3"),
            Ok(Some(ConsoleCommand::InstrumentWindow(TrackId(3))))
        );
        assert!(parse("addplugin 2").is_err());
        assert!(parse("window").is_err());
        assert_eq!(
            parse("isolate d4 on"),
            Ok(Some(ConsoleCommand::Isolate(
                PluginOwner::Device(DeviceId(4)),
                true
            )))
        );
        assert_eq!(
            parse("restartplugin 2"),
            Ok(Some(ConsoleCommand::RestartPlugin(
                PluginOwner::Instrument(TrackId(2))
            )))
        );
        assert_eq!(
            parse("dropouts 3"),
            Ok(Some(ConsoleCommand::Dropouts(PluginOwner::Instrument(
                TrackId(3)
            ))))
        );
        assert_eq!(
            parse("restartplugin d4 defaults"),
            Ok(Some(ConsoleCommand::RestartPluginDefaults(
                PluginOwner::Device(DeviceId(4))
            )))
        );
        assert!(parse("isolate d4").is_err());
        assert_eq!(
            parse("browse round bass"),
            Ok(Some(ConsoleCommand::Browse("round bass".into())))
        );
        assert_eq!(
            parse("browse"),
            Ok(Some(ConsoleCommand::Browse(String::new())))
        );
        assert_eq!(
            parse("additem 4 2"),
            Ok(Some(ConsoleCommand::AddItem(4, Some(TrackId(2)))))
        );
        assert_eq!(
            parse("additem 4 new"),
            Ok(Some(ConsoleCommand::AddItem(4, None)))
        );
        assert!(parse("additem 0 new").is_err());
        assert_eq!(
            parse("previewitem 7"),
            Ok(Some(ConsoleCommand::PreviewItem(7)))
        );
        assert_eq!(parse("stoppreview"), Ok(Some(ConsoleCommand::StopPreview)));
        for (text, on) in [("on", true), ("off", false)] {
            assert_eq!(
                parse(&format!("preview loudness {text}")),
                Ok(Some(ConsoleCommand::PreviewLoudness(on)))
            );
        }
        assert!(parse("preview loudness").is_err());
        assert_eq!(parse("cand"), Ok(Some(ConsoleCommand::Candidates)));
        assert_eq!(
            parse("cand add sample:/my  kicks/a.wav"),
            Ok(Some(ConsoleCommand::AddCandidate(
                "sample:/my  kicks/a.wav".into()
            )))
        );
        assert_eq!(
            parse("cand del 2"),
            Ok(Some(ConsoleCommand::RemoveCandidate(2)))
        );
        assert_eq!(
            parse("cand clear"),
            Ok(Some(ConsoleCommand::ClearCandidates))
        );
        for wrong in ["cand add", "cand del", "cand del 0", "cand x"] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
        assert_eq!(
            parse("presets d4"),
            Ok(Some(ConsoleCommand::Presets(PluginOwner::Device(
                DeviceId(4)
            ))))
        );
        assert_eq!(
            parse("preset 2 3"),
            Ok(Some(ConsoleCommand::Preset(
                PluginOwner::Instrument(TrackId(2)),
                3
            )))
        );
        assert_eq!(
            parse("savepreset 2 Warm pad"),
            Ok(Some(ConsoleCommand::SavePreset(
                PluginOwner::Instrument(TrackId(2)),
                "Warm pad".into()
            )))
        );
        assert!(parse("savepreset 2").is_err());
        assert_eq!(
            parse("importsyx 2 /tmp/my bank.syx"),
            Ok(Some(ConsoleCommand::ImportSysex(
                PluginOwner::Instrument(TrackId(2)),
                PathBuf::from("/tmp/my bank.syx")
            )))
        );
        assert_eq!(
            parse("exportsyx 2 voice.syx"),
            Ok(Some(ConsoleCommand::ExportSysex(
                PluginOwner::Instrument(TrackId(2)),
                PathBuf::from("voice.syx")
            )))
        );
        assert!(parse("importsyx 2").is_err());
        assert_eq!(
            parse("vstpreset d3 load /tmp/My Lead.vstpreset"),
            Ok(Some(ConsoleCommand::VstPreset(
                PluginOwner::Device(DeviceId(3)),
                true,
                PathBuf::from("/tmp/My Lead.vstpreset")
            )))
        );
        assert!(parse("vstpreset 2 copy x.vstpreset").is_err());
        assert!(parse("preset 2 0").is_err());
    }

    #[test]
    fn reads_track_edit_commands() {
        assert_eq!(
            parse("audiotrack"),
            Ok(Some(ConsoleCommand::AudioTrack(None)))
        );
        assert_eq!(
            parse("audiotrack after 3"),
            Ok(Some(ConsoleCommand::AudioTrack(Some(TrackId(3)))))
        );
        assert_eq!(
            parse("miditrack none after 3"),
            Ok(Some(ConsoleCommand::MidiTrack(None, Some(TrackId(3)))))
        );
        assert_eq!(
            parse("plugintrack 1 after 3"),
            Ok(Some(ConsoleCommand::PluginTrack(
                "1".into(),
                Some(TrackId(3))
            )))
        );
        assert!(parse("audiotrack 3").is_err());
        assert!(parse("miditrack synth before 3").is_err());
        assert_eq!(
            parse("duptrack 2"),
            Ok(Some(ConsoleCommand::DuplicateTrack(TrackId(2))))
        );
        assert_eq!(
            parse("rename 2 Lead synth"),
            Ok(Some(ConsoleCommand::Rename(
                TrackId(2),
                "Lead synth".into()
            )))
        );
        assert!(parse("rename 2").is_err());
    }

    #[test]
    fn rejects_unknown_command() {
        assert!(parse("rewind").is_err());
        assert!(parse("freq 440 880").is_err());
    }

    #[test]
    fn reads_midi_commands() {
        assert_eq!(
            parse("miditrack synth"),
            Ok(Some(ConsoleCommand::MidiTrack(
                Some(InstrumentKind::Synth2),
                None
            )))
        );
        assert_eq!(
            parse("miditrack classic"),
            Ok(Some(ConsoleCommand::MidiTrack(
                Some(InstrumentKind::Synth),
                None
            )))
        );
        assert_eq!(
            parse("convertsynth 2"),
            Ok(Some(ConsoleCommand::ConvertSynth(TrackId(2))))
        );
        assert!(parse("miditrack organ").is_err());
        assert_eq!(
            parse("miditrack none"),
            Ok(Some(ConsoleCommand::MidiTrack(None, None)))
        );
        assert_eq!(
            parse("instrument 4 sampler"),
            Ok(Some(ConsoleCommand::Instrument(
                TrackId(4),
                Some(InstrumentKind::Sampler)
            )))
        );
        assert!(parse("instrument 4 plugin").is_err());
        assert_eq!(
            parse("midiin 2"),
            Ok(Some(ConsoleCommand::MidiIn(Some(1), true)))
        );
        assert_eq!(
            parse("midiin 2 off"),
            Ok(Some(ConsoleCommand::MidiIn(Some(1), false)))
        );
        assert_eq!(
            parse("midiout off"),
            Ok(Some(ConsoleCommand::MidiOut(None, false)))
        );
        assert_eq!(
            parse("monitor 3 in"),
            Ok(Some(ConsoleCommand::Monitor(TrackId(3), Monitor::In)))
        );
        assert_eq!(
            parse("midiroute 3 in 2 10"),
            Ok(Some(ConsoleCommand::InputRoute(
                TrackId(3),
                PortChoice::Port(1),
                Some(9),
                false
            )))
        );
        assert_eq!(
            parse("midiroute 3 in keyboard"),
            Ok(Some(ConsoleCommand::InputRoute(
                TrackId(3),
                PortChoice::Keyboard,
                None,
                false
            )))
        );
        assert_eq!(
            parse("midiroute 3 out all 16"),
            Ok(Some(ConsoleCommand::OutputRoute(
                TrackId(3),
                Some(PortChoice::All),
                15,
                false
            )))
        );
        assert_eq!(
            parse("midiroute 3 out all mpe"),
            Ok(Some(ConsoleCommand::OutputRoute(
                TrackId(3),
                Some(PortChoice::All),
                0,
                true
            )))
        );
        assert!(parse("midiroute 3 out keyboard").is_err());
        assert!(parse("midiroute 3 in all 17").is_err());
        assert_eq!(
            parse("bend -8192"),
            Ok(Some(ConsoleCommand::Control(ControlKind::PitchBend, 0)))
        );
        assert_eq!(
            parse("cc 64 127"),
            Ok(Some(ConsoleCommand::Control(ControlKind::Cc(64), 127)))
        );
        assert!(parse("bend 9000").is_err());
        assert_eq!(parse("overdub on"), Ok(Some(ConsoleCommand::Overdub(true))));
        assert_eq!(parse("follow off"), Ok(Some(ConsoleCommand::Follow(None))));
        assert_eq!(
            parse("clock 1 on"),
            Ok(Some(ConsoleCommand::Clock(0, true)))
        );
        assert!(parse("midiin 0").is_err());
        assert_eq!(
            parse("arm 3 on"),
            Ok(Some(ConsoleCommand::Arm(TrackId(3), true)))
        );
        assert_eq!(parse("note 60"), Ok(Some(ConsoleCommand::Note(60, 100))));
        assert_eq!(parse("note 64 30"), Ok(Some(ConsoleCommand::Note(64, 30))));
        assert!(parse("note 128").is_err());
        assert!(parse("note 60 0").is_err());
        assert_eq!(parse("noteoff 60"), Ok(Some(ConsoleCommand::NoteOff(60))));
        // A text note: its first word can be a number, and quotes and spaces stay.
        for text in [
            "hat too loud here",
            "4 bars too long",
            "the \"big\"  drop",
            "бас тише",
        ] {
            let command = ConsoleCommand::AddTextNote(text.into());
            assert_eq!(parse(&format!(" note  {text} ")), Ok(Some(command)));
        }
        assert!(parse("note").is_err());
        assert_eq!(parse("notes"), Ok(Some(ConsoleCommand::TextNotes)));
        let done = ConsoleCommand::TextNoteDone(3);
        assert_eq!(parse("notedone 3"), Ok(Some(done)));
        let remove = ConsoleCommand::RemoveTextNote(3);
        assert_eq!(parse("notedel 3"), Ok(Some(remove)));
        assert!(parse("notedone 0").is_err());
        assert!(parse("notedel").is_err());
        assert_eq!(
            parse("record 2 1"),
            Ok(Some(ConsoleCommand::Record(
                TrackId(2),
                0,
                RecordLength::Line
            )))
        );
        assert_eq!(
            parse("recquant 1/16"),
            Ok(Some(ConsoleCommand::RecordQuantization(
                Quantization::Sixteenth
            )))
        );
    }

    #[test]
    fn reads_scene_commands() {
        use ConsoleCommand as C;
        assert_eq!(parse("scene"), Ok(Some(C::LaunchScene(None))));
        assert_eq!(
            parse("selscene up"),
            Ok(Some(C::SelectScene(SceneChoice::Up)))
        );
        assert_eq!(
            parse("selscene 3"),
            Ok(Some(C::SelectScene(SceneChoice::Index(2))))
        );
        assert_eq!(parse("movescene 1 3"), Ok(Some(C::MoveScene(0, 2))));
        assert_eq!(
            parse("renamescene 2 Big drop"),
            Ok(Some(C::RenameScene(1, "Big drop".into())))
        );
        assert_eq!(parse("scenetempo 1 off"), Ok(Some(C::SceneTempo(0, None))));
        assert_eq!(
            parse("samplewarp 3 92"),
            Ok(Some(C::SampleWarp(TrackId(3), Some(92.0))))
        );
        assert_eq!(
            parse("samplewarp 3 on"),
            Ok(Some(C::SampleWarpOn(TrackId(3))))
        );
        assert_eq!(
            parse("samplewarp 3 off"),
            Ok(Some(C::SampleWarp(TrackId(3), None)))
        );
        assert_eq!(parse("cue -6"), Ok(Some(C::Cue(Some(-6.0)))));
        assert_eq!(parse("cue off"), Ok(Some(C::Cue(None))));
        assert_eq!(parse("dim on"), Ok(Some(C::Dim(true))));
        assert_eq!(parse("dim 20"), Ok(Some(C::DimLevel(-20.0))));
        assert_eq!(parse("dim -6dB"), Ok(Some(C::DimLevel(-6.0))));
        assert_eq!(parse("mono off"), Ok(Some(C::Mono(false))));
        assert_eq!(parse("ref on"), Ok(Some(C::Reference(true))));
        let song = PathBuf::from("/songs/a b.flac");
        assert_eq!(
            parse("ref \"/songs/a b.flac\""),
            Ok(Some(C::ReferenceFile(song)))
        );
        for wrong in ["dim", "dim 0", "dim 90", "dim NaN", "mono", "ref"] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
        assert_eq!(
            parse("scenetempo 1 90"),
            Ok(Some(C::SceneTempo(0, Some(90.0))))
        );
        assert_eq!(
            parse("scenesig 1 7/8"),
            Ok(Some(C::SceneSignature(0, TimeSignature::new(7, 8))))
        );
        assert_eq!(
            parse("moveslot 2 1 3 4 copy"),
            Ok(Some(C::MoveSlot((TrackId(2), 0), (TrackId(3), 3), true)))
        );
        assert_eq!(
            parse("slotgrid 2 1 global"),
            Ok(Some(C::SlotGrid(TrackId(2), 0, None)))
        );
        assert_eq!(
            parse("slotvelocity 2 1 50"),
            Ok(Some(C::SlotVelocity(TrackId(2), 0, 0.5)))
        );
        assert!(parse("moveslot 2 1 3 4 move").is_err());
        assert!(parse("renamescene 2").is_err());
    }

    #[test]
    fn reads_follow_actions() {
        use ConsoleCommand as C;
        let spec = |a, b, chance_a, bars| FollowSpec {
            a,
            b,
            chance_a,
            bars,
        };
        assert_eq!(
            parse("scenefollow 1 off"),
            Ok(Some(C::SceneFollow(0, None)))
        );
        assert_eq!(
            parse("scenefollow 1 next"),
            Ok(Some(C::SceneFollow(
                0,
                Some(spec(FollowKind::Next, FollowKind::None, 1.0, Some(1.0)))
            )))
        );
        assert_eq!(
            parse("slotfollow 2 1 other stop 75% 0.5"),
            Ok(Some(C::SlotFollow(
                TrackId(2),
                0,
                Some(spec(FollowKind::Other, FollowKind::Stop, 0.75, Some(0.5)))
            )))
        );
        assert_eq!(
            parse("slotfollow 2 1 again linked"),
            Ok(Some(C::SlotFollow(
                TrackId(2),
                0,
                Some(spec(FollowKind::Again, FollowKind::None, 1.0, None))
            )))
        );
        assert!(parse("scenefollow 1 jump").is_err());
        assert!(parse("scenefollow 1 next 0").is_err());
        assert!(parse("scenefollow 1 next 2 3").is_err());
        let action = spec(FollowKind::Next, FollowKind::None, 1.0, Some(0.5))
            .action(TimeSignature::new(3, 4).unwrap());
        assert_eq!(action.time, 1_440.0);
        assert!(!action.linked);
    }

    #[test]
    fn reads_parameter_and_learn_commands() {
        assert_eq!(
            parse("param 3 4 800"),
            Ok(Some(ConsoleCommand::Param(TrackId(3), 3, "800".into())))
        );
        assert!(parse("param 3 0 1").is_err());
        assert_eq!(
            parse("params 3"),
            Ok(Some(ConsoleCommand::Params(TrackId(3))))
        );
        assert_eq!(
            parse("learn 3 4"),
            Ok(Some(ConsoleCommand::Learn(TrackId(3), 3)))
        );
        assert_eq!(parse("learn off"), Ok(Some(ConsoleCommand::LearnOff)));
        assert_eq!(parse("learned"), Ok(Some(ConsoleCommand::Learned)));
        assert_eq!(
            parse("mapkey q slot 2 3"),
            Ok(Some(ConsoleCommand::MapKey(
                "Q".into(),
                LearnTarget::LaunchSlot(TrackId(2), 2)
            )))
        );
        assert_eq!(
            parse("mapkey F5 scene up"),
            Ok(Some(ConsoleCommand::MapKey(
                "F5".into(),
                LearnTarget::SceneUp
            )))
        );
        assert_eq!(
            parse("mapkey 1 mute master"),
            Ok(Some(ConsoleCommand::MapKey(
                "1".into(),
                LearnTarget::Mute(ChannelTarget::Master)
            )))
        );
        assert!(parse("mapkey notakey scene 1").is_err());
        assert!(parse("mapkey q volume 1").is_err());
        assert_eq!(
            parse("history -2"),
            Ok(Some(ConsoleCommand::History(Some(-2))))
        );
        assert_eq!(
            parse("savetemplate My set"),
            Ok(Some(ConsoleCommand::SaveTemplate("My set".into())))
        );
        assert_eq!(parse("template 2"), Ok(Some(ConsoleCommand::Template(1))));
        assert!(parse("template 0").is_err());
    }

    #[test]
    fn reads_sample_and_timeline_commands() {
        assert_eq!(
            parse("sample 2 /tmp/my kick.wav"),
            Ok(Some(ConsoleCommand::Sample(
                TrackId(2),
                0,
                PathBuf::from("/tmp/my kick.wav")
            )))
        );
        assert_eq!(
            parse("sample 2:16 /tmp/hat.wav"),
            Ok(Some(ConsoleCommand::Sample(
                TrackId(2),
                15,
                PathBuf::from("/tmp/hat.wav")
            )))
        );
        assert!(parse("sample 2:17 /tmp/hat.wav").is_err());
        assert!(parse("sample 2").is_err());
        assert_eq!(
            parse("totimeline 1 2 5"),
            Ok(Some(ConsoleCommand::ToTimeline(TrackId(1), 1, 5, 1)))
        );
        assert_eq!(
            parse("totimeline 1 2 5 8"),
            Ok(Some(ConsoleCommand::ToTimeline(TrackId(1), 1, 5, 8)))
        );
    }

    #[test]
    fn reads_note_commands() {
        assert_eq!(
            parse("notes 10:2"),
            Ok(Some(ConsoleCommand::Notes(ClipRef::Slot(TrackId(10), 1))))
        );
        assert_eq!(
            parse("addnote c4 1.2 480 60"),
            Ok(Some(ConsoleCommand::AddNote {
                clip: ClipRef::Timeline(ClipId(4)),
                start: BarPosition {
                    bar: 1,
                    beat: 2,
                    tick: 0
                },
                length: 480.0,
                pitch: 60,
                velocity: 100,
            }))
        );
        assert_eq!(
            parse("delnote c4 3"),
            Ok(Some(ConsoleCommand::DeleteNote(
                ClipRef::Timeline(ClipId(4)),
                2
            )))
        );
        assert_eq!(
            parse("quantize c4 1/16 50 ends swing=40"),
            Ok(Some(ConsoleCommand::Quantize(
                ClipRef::Timeline(ClipId(4)),
                Quantization::Sixteenth,
                0.5,
                0.4,
                true
            )))
        );
        assert_eq!(
            parse("quantize 3:1 1/8"),
            Ok(Some(ConsoleCommand::Quantize(
                ClipRef::Slot(TrackId(3), 0),
                Quantization::Eighth,
                1.0,
                0.0,
                false
            )))
        );
        assert_eq!(
            parse("humanize c4 10 20"),
            Ok(Some(ConsoleCommand::Humanize(
                ClipRef::Timeline(ClipId(4)),
                10.0,
                20
            )))
        );
        assert!(parse("quantize c4 1/16 150").is_err());
        assert!(parse("addnote c4 1 0 60").is_err());
    }

    #[test]
    fn reads_midi_tool_commands() {
        let slot = ClipRef::Slot(TrackId(2), 0);
        assert_eq!(
            parse("transform 2:1 arp 240 down notes=1,3"),
            Ok(Some(ConsoleCommand::Transform(
                slot,
                NoteTool::Arpeggiate(240.0, ArpOrder::Down),
                Some(vec![0, 2])
            )))
        );
        assert_eq!(
            parse("transform 2:1 humanize 10 5 20"),
            Ok(Some(ConsoleCommand::Transform(
                slot,
                NoteTool::Humanize {
                    timing: 10.0,
                    velocity: 5,
                    length: 0.2
                },
                None
            )))
        );
        assert_eq!(
            parse("transform 2:1 mute on"),
            Ok(Some(ConsoleCommand::Transform(
                slot,
                NoteTool::Mute(true),
                None
            )))
        );
        for (text, kind, value) in [
            ("pitchoffset -7", OffsetKind::Pitch, -7),
            ("panoffset 30", OffsetKind::Pan, 30),
            ("decayoffset -100", OffsetKind::Decay, -100),
        ] {
            assert_eq!(
                parse(&format!("transform 2:1 {text}")),
                Ok(Some(ConsoleCommand::Transform(
                    slot,
                    NoteTool::Offset(kind, value),
                    None
                )))
            );
        }
        assert!(parse("transform 2:1 pitchoffset 25").is_err());
        assert!(parse("transform 2:1 panoffset").is_err());
        assert_eq!(
            parse("bouncerange 1,3 5-8 inplace"),
            Ok(Some(ConsoleCommand::BounceRange(
                vec![TrackId(1), TrackId(3)],
                ExportRange::Bars(5, 8),
                true,
                true
            )))
        );
        assert!(parse("bouncerange 1 5-8 wrong").is_err());
        assert_eq!(
            parse("savetrack 2 My kick"),
            Ok(Some(ConsoleCommand::SaveTrackPreset(
                TrackId(2),
                "My kick".into()
            )))
        );
        assert!(parse("transform 2:1 wobble").is_err());
        assert!(parse("transform 2:1 stretch").is_err());
        let Ok(Some(ConsoleCommand::Generate(clip, Generator::Chords(chords), from, to, add))) =
            parse("generate 2:1 chords 1,6,4,5 seventh inv=1 to=3 add")
        else {
            panic!("a chord generator");
        };
        assert_eq!(clip, slot);
        assert_eq!(chords.degrees, [1, 6, 4, 5]);
        assert_eq!(chords.kind, ChordKind::Seventh);
        assert_eq!(chords.inversion, 1);
        assert_eq!(from, None);
        assert_eq!(to.map(|p| p.bar), Some(3));
        assert!(add);
        assert!(matches!(
            parse("generate c1 euclid 16 5 0 36 240"),
            Ok(Some(ConsoleCommand::Generate(
                _,
                Generator::Euclid(_),
                None,
                None,
                false
            )))
        ));
        assert_eq!(
            parse("scale f# harmonic minor"),
            Ok(Some(ConsoleCommand::Scale(Some(Some(ProjectScale {
                root: 6,
                scale: Scale::HarmonicMinor
            })))))
        );
        assert_eq!(
            parse("scale off"),
            Ok(Some(ConsoleCommand::Scale(Some(None))))
        );
        assert!(parse("scale h major").is_err());
        assert!(matches!(
            parse("deletetime 2:1 2 960"),
            Ok(Some(ConsoleCommand::ShiftTime(_, _, ticks))) if ticks == -960.0
        ));
        assert_eq!(
            parse("captureslot 2:1"),
            Ok(Some(ConsoleCommand::CaptureMidiToSlot(TrackId(2), 0)))
        );
        assert_eq!(
            parse("recslot 2:3"),
            Ok(Some(ConsoleCommand::RecordSlot(
                TrackId(2),
                2,
                RecordLength::Line
            )))
        );
        for (text, length) in [("8", RecordLength::Bars(8)), ("open", RecordLength::Open)] {
            let command = ConsoleCommand::RecordSlot(TrackId(2), 2, length);
            assert_eq!(parse(&format!("recslot 2:3 {text}")), Ok(Some(command)));
        }
        assert!(parse("recslot 2:3 long").is_err());
        for (text, bars) in [("newclip 2:3", None), ("newclip 2:3 8", Some(8))] {
            let command = ConsoleCommand::NewClip(TrackId(2), 2, bars);
            assert_eq!(parse(text), Ok(Some(command)));
        }
        let all = |place| ConsoleCommand::ToSong(GridPart::AllLines, place);
        let one = |place| ConsoleCommand::ToSong(GridPart::Lines(vec![1]), place);
        for (text, command) in [
            ("scenerepeats 2 3", ConsoleCommand::SceneRepeats(1, 3)),
            ("playlines", ConsoleCommand::PlayLines(None)),
            ("playlines 2", ConsoleCommand::PlayLines(Some(1))),
            ("playlines off", ConsoleCommand::LeaveLineOrder),
            ("tosong all", all(ArrangePlace::End)),
            ("tosong all replace", all(ArrangePlace::Replace)),
            (
                "tosong all replace nocopy",
                all(ArrangePlace::ReplaceNoCopy),
            ),
            ("tosong 2 end", one(ArrangePlace::End)),
            ("tosong 2 9", one(ArrangePlace::Bar(9))),
            ("sectiontoscene 1", ConsoleCommand::SectionToLine(0)),
        ] {
            assert_eq!(parse(text), Ok(Some(command)), "{text}");
        }
        assert!(parse("tosong").is_err() && parse("tosong 1 x").is_err());
        assert!(parse("tosong 1 3 nocopy").is_err() && parse("tosong all nocopy").is_err());
        for (text, bars) in [("scenelength 1 auto", None), ("scenelength 1 8", Some(8))] {
            assert_eq!(parse(text), Ok(Some(ConsoleCommand::SceneBars(0, bars))));
        }
        assert_eq!(
            parse("cancelrec 2"),
            Ok(Some(ConsoleCommand::CancelRecord(TrackId(2))))
        );
        assert_eq!(
            parse("overdubclip 2:3"),
            Ok(Some(ConsoleCommand::OverdubClip(TrackId(2), 2)))
        );
        assert_eq!(
            parse("keystrack 2"),
            Ok(Some(ConsoleCommand::KeysTrack(TrackId(2))))
        );
        assert_eq!(
            parse("noterepeat 3 1/16"),
            Ok(Some(ConsoleCommand::NoteRepeat(
                TrackId(3),
                Some(f64::from(TICKS_PER_QUARTER) / 4.0)
            )))
        );
        assert_eq!(
            parse("noterepeat 3 off"),
            Ok(Some(ConsoleCommand::NoteRepeat(TrackId(3), None)))
        );
        assert!(parse("noterepeat 3 1/3").is_err());
    }

    #[test]
    fn reads_automation_commands() {
        let Ok(Some(ConsoleCommand::AutoPoint(owner, target, position, value))) =
            parse("autopoint 2 volume 3.1 -6db")
        else {
            panic!("`autopoint` must give a point");
        };
        assert_eq!(owner, AutomationOwner::Track(TrackId(2)));
        assert_eq!(target, AutomationTarget::Volume);
        assert_eq!(position.bar, 3);
        assert_eq!(value, "-6db");
        assert!((parse_automation_value(&value).unwrap() - 0.501).abs() < 1e-3);
        assert_eq!(
            parse("autopoint 2:1 mute 1 on"),
            Ok(Some(ConsoleCommand::AutoPoint(
                AutomationOwner::Slot(TrackId(2), 0),
                AutomationTarget::Mute,
                BarPosition {
                    bar: 1,
                    beat: 1,
                    tick: 0
                },
                "on".into()
            )))
        );
        assert_eq!(
            parse("autodel 2 d3:1 2"),
            Ok(Some(ConsoleCommand::AutoDelete(
                AutomationOwner::Track(TrackId(2)),
                AutomationTarget::Device(DeviceId(3), 0),
                1
            )))
        );
        assert_eq!(
            parse("autoclear 2"),
            Ok(Some(ConsoleCommand::AutoClear(
                AutomationOwner::Track(TrackId(2)),
                None
            )))
        );
        assert_eq!(
            parse("autorec on"),
            Ok(Some(ConsoleCommand::AutoRecord(true)))
        );
        assert_eq!(parse("reenable"), Ok(Some(ConsoleCommand::Reenable)));
        assert_eq!(
            parse("auto 4"),
            Ok(Some(ConsoleCommand::Automation(AutomationOwner::Track(
                TrackId(4)
            ))))
        );
        assert!(parse("autopoint 2 gain 1 0.5").is_err());
    }

    #[test]
    fn reads_project_commands() {
        assert_eq!(parse("save"), Ok(Some(ConsoleCommand::Save(None))));
        assert_eq!(
            parse("save /tmp/my song.sounder"),
            Ok(Some(ConsoleCommand::Save(Some(PathBuf::from(
                "/tmp/my song.sounder"
            )))))
        );
        assert_eq!(
            parse("open \"/a b/x.sounder\""),
            Ok(Some(ConsoleCommand::Open(PathBuf::from("/a b/x.sounder"))))
        );
        assert!(parse("open").is_err());
        assert_eq!(parse("new"), Ok(Some(ConsoleCommand::New)));
        assert_eq!(
            parse("relink 2 /x/y.wav"),
            Ok(Some(ConsoleCommand::Relink(2, PathBuf::from("/x/y.wav"))))
        );
        assert!(parse("relink 0 /x").is_err());
        assert!(parse("saveas x").is_err());
    }

    #[test]
    fn reads_export_options_and_path() {
        let Ok(Some(ConsoleCommand::Export(request))) =
            parse("export 16 loop tail=0.5 stems /tmp/a b.wav")
        else {
            panic!("export must parse");
        };
        assert_eq!(request.format, WavFormat::Int16);
        assert_eq!(request.range, ExportRange::Loop);
        assert_eq!(request.tail_seconds, 0.5);
        assert_eq!(request.content, ExportContent::Stems);
        assert_eq!(request.path, PathBuf::from("/tmp/a b.wav"));

        let Ok(Some(ConsoleCommand::Export(request))) =
            parse("export 16 5-8 dither session /tmp/x.flac")
        else {
            panic!("export must parse");
        };
        assert_eq!(request.range, ExportRange::Bars(5, 8));
        assert!(request.dither);
        assert_eq!(request.file_type, FileType::Flac);
        assert_eq!(request.content, ExportContent::SessionClips);
        assert!(parse("export 32f x.flac").is_err());

        let Ok(Some(ConsoleCommand::Export(request))) = parse("export mix.wav") else {
            panic!("export must parse");
        };
        assert_eq!(request.format, WavFormat::Int24);
        assert_eq!(request.range, ExportRange::Arrangement);
        assert_eq!(request.tail_seconds, DEFAULT_EXPORT_TAIL);
        assert_eq!(request.content, ExportContent::Mix);
        assert!(!request.dither);
        assert!(parse("export 24").is_err());
        assert!(parse("export tail=99 x.wav").is_err());
    }

    #[test]
    fn reads_mp3_export_options() {
        let Ok(Some(ConsoleCommand::Export(request))) =
            parse(r#"export mp3 320 "/tmp/my song.mp3""#)
        else {
            panic!("export must parse");
        };
        assert_eq!(request.file_type, FileType::Mp3);
        assert_eq!(request.mp3.bitrate, Mp3Bitrate::Cbr320);
        assert_eq!(request.mp3.sample_rate, 44_100);
        assert_eq!(request.path, PathBuf::from("/tmp/my song.mp3"));

        let Ok(Some(ConsoleCommand::Export(request))) =
            parse(r#"export v0 48k stems artist="The Band" album=Demo title="A b" /tmp/mix"#)
        else {
            panic!("export must parse");
        };
        assert_eq!(request.file_type, FileType::Mp3);
        assert_eq!(request.mp3.bitrate, Mp3Bitrate::V0);
        assert_eq!(request.mp3.sample_rate, 48_000);
        assert_eq!(request.content, ExportContent::Stems);
        assert_eq!(
            (request.mp3.artist.as_str(), request.mp3.album.as_str()),
            ("The Band", "Demo")
        );
        assert_eq!(request.mp3.title, "A b");
        assert_eq!(request.path, PathBuf::from("/tmp/mix"));

        let Ok(Some(ConsoleCommand::Export(request))) = parse("export x.mp3") else {
            panic!("export must parse");
        };
        assert_eq!(request.file_type, FileType::Mp3);
        assert_eq!(request.mp3.margin_db, 0.0);
        // D118: a margin under the encoder.
        let Ok(Some(ConsoleCommand::Export(request))) = parse("export margin=0.5 x.mp3") else {
            panic!("export must parse");
        };
        assert_eq!(request.mp3.margin_db, 0.5);
        assert!(parse("export margin=9 x.mp3").is_err());
        let Ok(Some(ConsoleCommand::Export(request))) = parse("export lufs=-8.5 tp=-0.5 x.mp3")
        else {
            panic!("export must parse");
        };
        let target = request.target.unwrap();
        assert_eq!((target.lufs, target.true_peak), (-8.5, -0.5));
        for wrong in [
            "export tp=-1 x.wav",
            "export lufs=9 x.wav",
            "export lufs=loud x.wav",
            "export lufs=-9 session x.wav",
            "export lufs=-9 margin=1 x.mp3",
        ] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
        assert!(parse("export margin=1 x.wav").is_err());
        assert!(parse("export 192 x.wav").is_err());
        assert!(parse("export wav 48k x").is_err());
        // D126: the error tells why WAV takes no sample rate.
        let error = parse("export wav 24 48k x.wav").unwrap_err();
        assert!(error.contains("sample rate of the audio engine"), "{error}");
        assert!(HELP.contains("MP3 only"));
    }

    #[test]
    fn path_commands_take_quoted_paths_like_export() {
        // D125: `exportsong "PATH"` kept the quotes in the path.
        assert_eq!(
            parse(r#"exportsong "/tmp/my song.mid""#),
            Ok(Some(ConsoleCommand::ExportSong("/tmp/my song.mid".into())))
        );
        assert_eq!(
            parse("exportsong /tmp/my song.mid"),
            Ok(Some(ConsoleCommand::ExportSong("/tmp/my song.mid".into())))
        );
        assert!(matches!(
            parse(r#"kit 2 "/tmp/a kit.sounderkit""#),
            Ok(Some(ConsoleCommand::LoadKit(_, path))) if path == std::path::Path::new("/tmp/a kit.sounderkit")
        ));
    }

    #[test]
    fn patch_load_takes_a_factory_name_with_spaces() {
        // D112: `patch d23 load factory:Spectral smear` failed without quotes.
        use crate::controller::PatchOwner;
        for line in [
            "patch d23 load factory:Spectral smear",
            r#"patch d23 load "factory:Spectral smear""#,
        ] {
            let Ok(Some(ConsoleCommand::Patch(PatchOwner::Device(_), PatchCommand::Load(name)))) =
                parse(line)
            else {
                panic!("{line} must parse");
            };
            assert_eq!(name, "factory:Spectral smear");
        }
        assert!(matches!(
            parse("patch 2 sample 1 /tmp/a word.wav"),
            Ok(Some(ConsoleCommand::Patch(_, PatchCommand::Sample(0, path)))) if path == std::path::Path::new("/tmp/a word.wav")
        ));
    }

    #[test]
    fn reads_synth_fx_commands() {
        use super::SynthFxCommand;
        use sounder_dsp::synth2::Fx;
        let command = |words| match parse(words) {
            Ok(Some(ConsoleCommand::SynthFx(TrackId(2), command))) => command,
            other => panic!("{words}: {other:?}"),
        };
        assert_eq!(command("synthfx 2"), SynthFxCommand::List);
        assert_eq!(
            command("synthfx 2 order ott Dimension eq"),
            SynthFxCommand::Order(vec![Fx::Compressor, Fx::Hyper, Fx::Eq])
        );
        assert_eq!(
            command("synthfx 2 off reverb"),
            SynthFxCommand::On(Fx::Reverb, false)
        );
        for bad in ["synthfx 2 order", "synthfx 2 on nope", "synthfx 2 up eq"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn reads_route_commands() {
        use super::RouteCommand;
        use crate::controller::RoutePreset;
        use sounder_core::route::Node;
        let command = |words| match parse(words) {
            Ok(Some(ConsoleCommand::Route(TrackId(3), command))) => command,
            other => panic!("{words}: {other:?}"),
        };
        assert_eq!(command("route 3"), RouteCommand::List);
        assert_eq!(
            command("route 3 preset fx"),
            RouteCommand::Preset(RoutePreset::FilterIntoFx)
        );
        assert_eq!(
            command("route 3 link osc1 filter1"),
            RouteCommand::Link(Node::Osc(0), Node::Filter(0), 1.0)
        );
        assert_eq!(
            command("route 3 link fx2 \"Osc 3\" -0.5"),
            RouteCommand::Link(Node::Insert(1), Node::Osc(2), -0.5)
        );
        assert_eq!(
            command("route 3 unlink filter2 out"),
            RouteCommand::Unlink(Node::Filter(1), Node::Out)
        );
        assert_eq!(
            command("route 3 response 2 0:0.5,1:0.2"),
            RouteCommand::Response(1, vec![[0.0, 0.5], [1.0, 0.2]])
        );
        assert_eq!(
            command("route 3 response 1 off"),
            RouteCommand::Response(0, Vec::new())
        );
        for bad in [
            "route 3 link osc4 out",
            "route 3 preset nope",
            "route 3 response 3 off",
            "route 3 link osc1",
            "route 3 response 1 0.5",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn reads_wavetable_commands() {
        use super::WavetableCommand;
        use sounder_dsp::wavebank::TableForm;
        let command = |words| match parse(words) {
            Ok(Some(ConsoleCommand::Wavetable(TrackId(2), command))) => command,
            other => panic!("{words}: {other:?}"),
        };
        assert_eq!(command("wavetable 2"), WavetableCommand::List);
        assert_eq!(
            command("wavetable 2 1 import \"/tmp/my table.wav\""),
            WavetableCommand::Import(0, PathBuf::from("/tmp/my table.wav"), TableForm::Auto)
        );
        assert_eq!(
            command("wavetable 2 3 import a.wav frames=600"),
            WavetableCommand::Import(2, PathBuf::from("a.wav"), TableForm::Frames(600))
        );
        assert_eq!(
            command("wavetable 2 2 clip c4 cut=16"),
            WavetableCommand::Clip(1, ClipId(4), TableForm::Cut(16))
        );
        assert_eq!(command("wavetable 2 2 clear"), WavetableCommand::Clear(1));
        assert_eq!(
            command("wavetable 2 1 remap 0:0,0.4:0.9,1:1"),
            WavetableCommand::Remap(0, vec![[0.0, 0.0], [0.4, 0.9], [1.0, 1.0]])
        );
        assert_eq!(
            command("wavetable 2 1 remap off"),
            WavetableCommand::Remap(0, Vec::new())
        );
        use sounder_dsp::wavedit::{FormulaFrames, MorphMode, WaveEdit};
        assert_eq!(
            command("wavetable 2 1 factory Basic Shapes"),
            WavetableCommand::Factory(0, Some("Basic Shapes".into()))
        );
        assert_eq!(
            command("wavetable 2 1 factory"),
            WavetableCommand::Factory(0, None)
        );
        assert_eq!(
            command("wavetable 2 2 formula \"sin(2*pi*x) * y\""),
            WavetableCommand::Edit(
                1,
                WaveEdit::Formula {
                    text: "sin(2*pi*x) * y".into(),
                    frames: FormulaFrames::Table(64)
                }
            )
        );
        assert_eq!(
            command("wavetable 2 2 formula x frame=3"),
            WavetableCommand::Edit(
                1,
                WaveEdit::Formula {
                    text: "x".into(),
                    frames: FormulaFrames::One(2)
                }
            )
        );
        assert_eq!(
            command("wavetable 2 1 morph spectral keys=1,8 frames=32"),
            WavetableCommand::Morph(0, Some(vec![0, 7]), Some(32), MorphMode::Spectral)
        );
        assert_eq!(
            command("wavetable 2 1 frame copy 2"),
            WavetableCommand::Edit(0, WaveEdit::DuplicateFrame(1))
        );
        assert_eq!(
            command("wavetable 2 1 stretch 0.5"),
            WavetableCommand::Edit(0, WaveEdit::Stretch(0.5))
        );
        assert_eq!(
            command("wavetable 2 1 dc"),
            WavetableCommand::Edit(0, WaveEdit::RemoveDc)
        );
        for wrong in [
            "wavetable 2 1 formula \"sin(\"",
            "wavetable 2 1 morph blend",
            "wavetable 2 1 frame remove 0",
            "wavetable 2 4 clear",
            "wavetable 2 1 import a.wav size=3",
            "wavetable 2 1 remap 0.5",
            "wavetable 2 1 play",
        ] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn reads_mod_routes() {
        use super::{ModCommand, RouteOption};
        assert_eq!(
            parse("mod 3"),
            Ok(Some(ConsoleCommand::Mod(TrackId(3), ModCommand::List)))
        );
        assert_eq!(
            parse(r#"mod 3 add "LFO 1" "Filter 1 cutoff" 0.4 bipolar aux="Mod wheel""#),
            Ok(Some(ConsoleCommand::Mod(
                TrackId(3),
                ModCommand::Add(
                    "LFO 1".into(),
                    "Filter 1 cutoff".into(),
                    vec![
                        RouteOption::Amount(0.4),
                        RouteOption::Bipolar(true),
                        RouteOption::Aux(Some("Mod wheel".into())),
                    ]
                )
            )))
        );
        assert_eq!(
            parse("mod 2 set 1 amount=-0.5 curve=0.3 aux=off off"),
            Ok(Some(ConsoleCommand::Mod(
                TrackId(2),
                ModCommand::Set(
                    0,
                    vec![
                        RouteOption::Amount(-0.5),
                        RouteOption::Curve(0.3),
                        RouteOption::Aux(None),
                        RouteOption::On(false),
                    ]
                )
            )))
        );
        assert_eq!(
            parse("mod 2 remove 4"),
            Ok(Some(ConsoleCommand::Mod(TrackId(2), ModCommand::Remove(3))))
        );
        assert_eq!(
            parse("mod 2 lfo 3 rate=4 shape=square"),
            Ok(Some(ConsoleCommand::Mod(
                TrackId(2),
                ModCommand::Modulator(
                    crate::controller::mods::Modulator::Lfo,
                    3,
                    vec![
                        ("rate".into(), "4".into()),
                        ("shape".into(), "square".into())
                    ]
                )
            )))
        );
        assert!(parse("mod 2 env 4 attack").is_err());
        assert!(parse("mod 2 remove 0").is_err());
        assert!(parse("mod 2 set 1 loud").is_err());
        assert!(parse(r#"mod 2 add "LFO 1 cutoff 0.4"#).is_err());
    }
}
