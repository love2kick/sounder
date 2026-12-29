# Sounder terms

The documentation uses these terms. Each term has one meaning.

| Term       | Meaning                                                                 |
|------------|-------------------------------------------------------------------------|
| Audio thread | The real-time thread that the audio driver calls to get samples.      |
| Block      | The group of samples that the audio thread makes in one callback.       |
| Graph block | A part of a block (at most 256 frames) that the render graph processes in one step. |
| Worker thread | A thread of the worker pool that processes tracks with the audio thread. |
| CPU load   | The processing time as a part of the audio time. At 100 %, the output has gaps. |
| Settings file | The RON file with the user settings in the user configuration folder. |
| Start marker | The "▶" in the ruler of the Arrangement view. In the Arrangement view, Space and "Play" start the song there. A stop puts it at the play head. |
| Insert marker | The place on a track where a paste or an insert puts its clips. |
| Clip       | A part of audio or MIDI data that a track can play.                     |
| Project file | A `.sounder` file: the model of a project as RON text, with paths to the audio files. |
| Autosave   | A copy of a project with unsaved changes that Sounder writes every 30 seconds. |
| Version    | The state of a project at a time, as a file in the archive. It opens as a copy. |
| Archive    | The folder in the data folder with the versions of all projects. |
| Collect    | The copy of all audio files of a project into the `audio` folder of the project. |
| Packed project | One ZIP file with a project file and all its audio files. |
| Stem       | An export file with one track only.                                     |
| Offline render | A render of the project by its own engine, without an audio device, faster than real time. |
| Device     | A unit that changes or makes a signal: an instrument or an effect.      |
| Track      | A line of clips with one device chain and one mixer channel.            |
| Channel    | The mixer part of a track, a return track or the master: volume, pan, mute. |
| Strip      | The column of a channel in the Mixer view.                              |
| Return track | A channel with shared effects. The tracks send a part of their signal to it. |
| Held peak  | The highest peak of a channel since the last clear, in dB.              |
| Scene      | A row in the Session view. A scene starts one clip on each track.       |
| Line       | A row of the Session view as a part of the song. A line is a scene. Its length in bars is the length of new clips and recordings. |
| Repeats    | The number of times that a line plays in order and in the song. |
| Order      | The playback of the lines one after the other. |
| Session grid (grid) | All clip slots of the Session view. The grid or the arrangement plays, not the two together. |
| Clip slot  | A cell of the Session view. It can hold a clip that the user launches.  |
| Launch grid | The note value or bar count that launches and stops wait for (launch quantization). |
| Launch mode | What a press and a release of a clip slot do: trigger, gate, toggle or repeat. |
| Follow action | An action that launches another clip or scene by itself after a time. |
| Legato     | A launch that continues at the play position of the clip that stops.  |
| Group      | The full clip slots of a track next to each other, without an empty slot between them. |
| Arrangement clip | A clip of a track on the timeline (timeline clip).               |
| Timeline   | The Arrangement view: the clips of each track in time.                  |
| Snap       | The grid that the positions of timeline edits go to.                    |
| Split      | The cut of a clip into two clips at a position.                         |
| Trim       | A change of the start or the end of a clip. The content stays in place. |
| Try        | A sound that a person hears in the song before the choice. Enter keeps it, Esc takes it back. |
| Undo step  | A copy of the project before an edit. Undo puts it back.                |
| Warp       | The time-stretch of an audio clip, so it follows the project tempo.     |
| Arrangement recording | The recording of the audio input and of the session clips onto the timeline. |
| Transport  | The global play position, tempo and time signature.                     |
| Tick       | The musical time unit: 1/960 of a quarter note.                         |
| Beat       | One note value of the time signature denominator, for example a quarter note in 4/4. |
| Loop       | A range of the timeline that the transport plays again and again.      |
| Import     | The conversion of an audio file to the engine format: decode, sample rate conversion, storage. |
| Cache file | A raw copy of a long audio file at the engine sample rate. The disk thread reads it. |
| Stream cache | The set of chunk slots between the disk thread and the audio thread.  |
| Render graph | The compiled mix that the audio thread processes without allocation. |
| Channel    | The volume, pan, mute and solo of a track, a return track or the master track. |
| Return track | A channel that gets its signal from the sends of the tracks.         |
| Send       | A part of the track signal that goes to a return track.                 |
| Pre-fader  | Before the volume, pan, mute and solo of a channel.                     |
| Post-fader | After the volume, pan, mute and solo of a channel.                      |
| Monitor (output) | The last stage before the outputs 1 and 2: "Dim", "Mono" and "Ref". It changes only what the person hears. Do not confuse it with the input monitoring of a track. |
| Reference  | A known song that the person hears in place of the mix, to compare. |
| Note (text) | An idea or an open point in the project, with a place in the song. The window "Notes" shows the text notes. Do not confuse it with a MIDI note. |
| Latency    | The delay of a device in frames.                                        |
| Band       | A part of the frequency range that a device processes on its own. The bands of the Distortion have numbers, from the low to the high frequencies. |
| Split      | The frequency between two bands next to each other. |
| Type (distortion) | The curve that a band of the Distortion uses, for example Soft, Hard or Fold. |
| Thick, Sharp | The two sides of the control "Dynamics" of a Distortion band. Thick lifts quiet parts. Sharp lifts attacks and shortens tails. |
| Decay      | The time in which the tail of a reverb loses 60 dB. |
| Early reflections | The first echoes of a reverb. They come from the walls and tell the size of the room. |
| Tail       | The dense sound of a reverb after the early reflections. |
| Pre-delay  | The time between the dry sound and the first sound of a reverb. |
| Impulse    | The sound of a space or of a device after one very short click. The convolution reverb plays each sound through it. |
| Stretch (impulse) | The impulse plays slower or faster: the space sounds larger and darker, or smaller and brighter. |
| Diffusion  | How much a reverb or a delay spreads each echo in the time. More diffusion gives softer echoes. |
| Damping    | The faster decay of the high sound in a reverb. |
| Ducking    | The wet sound goes down while the input is loud, and comes back after it. |
| Freeze (reverb, delay) | A switch that holds the tail or the loop without a decay. Do not confuse it with the freeze of a track. |
| Feedback   | A part of the output of a device or a band that goes back to its input. |
| Repeat     | One echo of a delay. Repeat 1 is the first sound after the dry sound. |
| Ping-pong  | The repeats of a delay go from the left side to the right side and back. |
| Drive      | The gain into the curve of a device. More drive gives more overtones. |
| Reverse    | The delay plays each part of the sound backwards. |
| Repeat (beat repeat) | One play of the recorded part. The recorded part itself is not a repeat. |
| Time curve | The curve of the time shaper: how far back in time the output plays at each place of the pattern. |
| Volume curve | The curve of the time shaper with a level for each place of the pattern. |
| Modulator (vocoder) | The input of the vocoder, for example a voice. Its level in each band opens the same band of the carrier. |
| Carrier    | The sound that the vocoder shapes and that you hear: the side-chain, noise, or a saw at the pitch of the modulator. |
| Formant shift | Moves the bands of the carrier against the bands of the modulator. The voice gets smaller or larger, the notes stay. |
| Consonant (vocoder) | A part of the modulator with most of its power at high frequencies, for example s, t or f. |
| Transfer curve | The output level for each input level of a device. |
| Device chain | The devices of a channel, in signal order.                            |
| Effect     | A device that changes or shows a signal, for example an EQ, a compressor, a delay or a tuner. |
| Bypass     | The state of a device that is off: the signal goes around it.           |
| Lookahead  | The delay of the compressor audio, so the gain falls before a peak arrives. |
| Transfer curve | The output level of a device for each input level. |
| Slope      | How much a filter lowers the sound for each octave from the cutoff, in dB/octave. |
| Grain      | A short part of a sound, 10 to 500 ms long, that fades in and out. |
| Notch      | A narrow gap in the frequencies of a sound. |
| Tremolo    | A level that goes up and down on both sides at the same time. |
| Comb filter | A filter with peaks at the harmonics of its cutoff. |
| Vowel filter | A filter with the peaks of a voice: the cutoff selects the vowel. |
| Free curve | The transfer curve of a saturator that you draw with points. |
| Tilt       | A tone control that lifts the high sound and lowers the low sound by the same value, or the other way round. |
| DC filter  | A filter that removes a constant offset from a sound. |
| Knee       | The range around the threshold in which a compressor starts softly. |
| Detector   | The part of a compressor that measures the level. It follows the peaks or the RMS level. |
| RMS        | The mean level of a sound over a short time. |
| Side-chain filter | The cuts of the sound that the detector hears. The sound of the device does not change. |
| Auto release | The release follows the sound: fast after a short peak, slow after a long loud part. |
| Listen (side-chain) | You hear the sound of the detector in place of the sound of the device. The project does not keep this state. |
| Correlation | How much the left and the right side have in common: 1 is mono, 0 is nothing, under 0 the sound gets quiet in mono. |
| Mid, Side  | The sum and the difference of the left and the right side.             |
| Spectrogram | A picture of the level of each frequency over the time.               |
| Tilt       | A change of the picture of a spectrum: the levels go up by the same number of dB for each octave. |
| Modulator  | A device that moves parameters of other devices: LFO, envelope follower, step modulator, random modulator. |
| MIDI effect | A device that changes the notes before the instrument gets them.       |
| Pattern    | The steps of an arpeggiator. Each step has a velocity, a transposition and a tie. |
| Rest       | A step of an arpeggiator that plays nothing.                            |
| Tie        | A step of an arpeggiator that holds the note of the step before.        |
| Strum      | The time between the starts of the voices of a chord.                   |
| Voice (chord effect) | A note that the Chord effect adds at a fixed interval to each played note. |
| Retrigger  | A note starts the cycle of a modulator again.                           |
| Floor (envelope follower) | The input level that gives the output 0.                 |
| Hold       | The time that a gate stays open after the level fell. |
| Return (gate) | The distance in dB from the threshold down to the level at which a gate closes. |
| Ceiling    | The highest peak that a limiter or a clipper lets through. |
| Compression up | The gain that makes sound under a threshold louder. Compression without this word makes sound over a threshold quieter. |
| Crossover  | The frequency between two bands of a device. |
| MIDI track | A track with an instrument. MIDI clips give notes to the instrument.    |
| Instrument | A device that makes sound from notes: the synth, the sampler or the drum machine. |
| Pad        | One sound of the drum machine: a sample or a synthesized voice, played by one MIDI note. |
| Pad editor | The part of the device panel with the pictures, the controls and the effects of the selected pad. |
| Handle     | A part of a picture that you drag to change a value, for example the attack of a pad. |
| Spectrogram | A picture of a sound: time to the right, frequency up, and the color gives the level. |
| Step view  | The editor of a drum clip: a grid of pads and steps. It edits the notes of the clip. |
| Arm        | The state of a track that records: a MIDI track gets the MIDI input, an audio track gets the audio input. |
| Keys track | The MIDI track that the computer keyboard and the MIDI inputs play without the arm. It follows the selection. |
| Note       | A MIDI note in a clip: start, length, pitch, velocity and chance.      |
| MIDI learn | A connection from a MIDI controller (CC) to a parameter, or from a button of a MIDI device to a button, a switch or a list. |
| Key mapping | A connection from a computer key to a parameter, a scene, a clip slot or a program button. |
| Program button | A button of the program that belongs to no project, for example play, stop or undo. |
| Template   | A project file in the templates folder. A new project starts as a copy of it. |
| Dither     | Low noise before the rounding to fewer bits. It removes the distortion of quiet signals. |
| Oversampling | A device calculates at a multiple of the sample rate, for example 2x or 4x. This gives less aliasing. |
| Aliasing   | Wrong tones: harmonics that are too high for the sample rate come back at other frequencies. |
| Info view  | The line above the status bar that tells what the control under the pointer does. |
| Moving lines | The thin lines between the parts of the window that change their color with the music. |
| Record quantization | The grid for the note starts of a recording.                   |
| Piano roll | The editor of the notes of a MIDI clip: pitch from top to bottom, time from left to right. |
| Quantize   | The move of notes toward a grid. The strength is the part of the way.   |
| Automation lane | An envelope that changes one parameter of a track on the timeline. |
| Clip envelope | An automation envelope of a slot clip. It repeats with the clip.     |
| Point      | A position and a value on an automation lane.                           |
| Override   | The state of a lane that a manual change turned off.                    |
| Automation recording | The write of manual changes into lanes while the transport plays. |
| Touch      | A series of changes of one parameter during automation recording.       |
| UI thread  | The thread that shows the interface and reads user input.               |
| CLAP       | An open plugin format for audio effects and instruments (`.clap` files). |
| Plugin     | An external device in a `.clap` file or a `.vst3` bundle. A device or an instrument can be a plugin. |
| VST3       | The plugin format of Steinberg (`.vst3` bundles). Sounder hosts it next to CLAP. |
| Plugin state | The data that a plugin saves about itself (CLAP state extension). The project file keeps it. |
| Stand-in   | A device in place of a plugin: a running plugin during a graph swap, or a missing plugin. |
