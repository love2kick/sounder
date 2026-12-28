//! The help text of the console.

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
