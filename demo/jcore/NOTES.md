# Neon Sakura Overdrive (J-Core)

180 BPM, 4/4, A major (drops on F#m colors), 128 bars, 2:51 (2:53 with the tail).
The build script `build_jcore.py` makes the full project through MCP. Run it from the repo root.

## Files

- `neon_sakura_overdrive.sounder`: the project. Since phase 122 (format 23) the file keeps
  the recipe of the "Sakura growl" table, not its samples: 0.83 MB instead of 1.5 MB, with
  the same WAV bytes.
- `neon_sakura_overdrive.mid`: the MIDI of all tracks (console `exportsong`).
- `Neon Sakura Overdrive (J-Core).wav`: the final render (24 bit, console `export`).
- `build_jcore.py`, `mcp.py`: the build script and the MCP client.
- `Agent/Pictures`: the pictures of the final checks.

## Structure

| Bars | Section | What plays |
|---|---|---|
| 1-16 | Intro | Amen with a low-pass that opens (350 Hz to 20 kHz), pad; piano from 9; Amen chops at 15-16; vocal chops 13-16 |
| 17-24 | Build 1 | Kick in quarters, offbeat bass, chip teaser, piano, Amen chop phrase, snare roll 21-24, riser |
| 25-40 | Drop A | Beat A: hardcore kick, clap+snare on 2 and 4, open hat offbeats; offbeat bass; supersaw hook; piano stabs; arp and vocal chops from 33 |
| 41-56 | Drop A2 | Beat A2 (Amen ride and ghost notes on top, no Amen kick), rolling bass, hook one octave up, chip square from 49 |
| 57-72 | Breakdown | Piano, pad, half-time Amen (filtered), vocal chops; filtered supersaw hook 65-72 |
| 73-80 | Build 2 | Kick 1/4, 1/8, 1/16; Amen chops, then Amen snare rolls; snare roll; riser |
| 81-96 | Drop B | Beat B: kick plus full Amen without its kick; chip square lead with chord-tone 16th ornaments plus supersaw; rolling bass; 32nd arp from 89 |
| 97-112 | Drop B2 | Chopped Amen (re-ordered slices, stutters, rolls), gallop kick, vocal chops, hook one octave up 105-112 |
| 113-128 | Outro | Amen with its kick, piano, pad; the Amen filter closes; fade 125-129 |

Crashes on bars 25, 33, 41, 49, 57, 81, 89, 97, 105, 113.

## Scenes

The Session view has one scene for each section of the arrangement (Intro, Build, Drop A,
Breakdown, Build 2, Drop B, Outro).
Each scene has one clip for each track that plays in the section, made with the console
command `sectiontoscene`. "▶ In order" plays the full song from the scenes.
A scene has no automation of the master and of a track without a clip in the section. Thus the
quiet sections (Intro, Breakdown, Outro) are 1.5 to 2.5 dB louder than in the arrangement,
and the Outro does not fade.

## Tracks and presets

| Track | Instrument / preset | Effects |
|---|---|---|
| Kick | synth2 "Kick", note A1 (55 Hz), decay 200 ms, drive | overdrive, hard saturator, EQ |
| Beat | drum machine, `demo/drums.sounderkit` | EQ |
| Amen | drum machine, same kit | low-pass filter (automated), glue, parallel overdrive |
| Bass | synth2 "FM bass", mono | gain, overdrive, side-chain compressor |
| Hook saw | Supernova "Rave Stack" | gain, side-chain compressor |
| Saw layer | synth2 "Supersaw lead", attack 1 ms | gain, low-pass (automated), side-chain compressor |
| Piano | Workstation "Bright Piano" | gain, EQ, side-chain compressor |
| Chip square | synth2 "Square lead" | gain, redux (6 bit), side-chain compressor |
| Arp | synth2 "Arp pulse" | gain, side-chain compressor |
| Vox chop | synth2 "Vocal lead" | gain |
| Pad | Supernova "Super Pad" | gain, EQ, side-chain compressor |
| Riser | Supernova "Noise Sweep" | high-pass (automated) |

Kick, Beat and Amen go to "Drum bus" (glue). Returns: reverb, ping-pong delay.
Master: high-pass 25 Hz (DC), EQ, glue, limiter (ceiling -1.2 dB, true peak on).
The limiter gain is automated: intro and breakdown 4 dB lower than the drops.

## Beats and the Amen

1. Amen alone (intro, outro): the classic 2-bar figure (kick on steps 1, 3, 11, 12;
   snare on 5 and 13; ghost snares on 8, 10, 16 at velocity 58-66), bar 3 with a
   late snare on 15, the famous bar 4 (ghost on 2, kick on 3, crash on 11). Ride in 8ths.
2. Beat A: four-on-the-floor hardcore kick, clap+snare on 2 and 4, open hat offbeats.
3. Beat A2: beat A plus the Amen ride and ghost notes (main Amen snares and kick removed).
4. Half-time Amen (breakdown): each 16th of the figure becomes an 8th.
5. Beat B: kick plus the full Amen without its kick (the kick does not fight the hardcore kick).
6. Beat B2: chopped Amen. The 16 beat slices play in a new order, with stutters
   (one 16th four times) and 1/16 and 1/32 snare rolls; gallop kick (16th pickups).
7. Builds: Amen chop phrase, then Amen snare rolls; kick 1/4, 1/8, 1/16.

## Final measurements (exported WAV, `analyze_file`)

- Integrated loudness -8.6 LUFS, true peak -1.3 dBTP, LRA 2.5 LU, no clipped samples, DC 0.0003.
- `mix_audit` drop A (25-56): kick 68 %, bass 54 %, hook saw 45 %, beat 41 % (good);
  saw layer 26 %, piano 26 %, chip 25 %, vox 30 %, arp 20 %, pad 17 % (low). Nothing "not heard".
- `mix_audit` drop B (81-112): kick 61 %, Amen 43 %, bass 48 % (good); hook saw 38 %,
  chip 28 % (low, they share the hook); pad 14 % "not heard" (background pad).
- `masking`: the strong pairs are in 500 Hz-2 kHz (piano, chip, arp, pad). The hook leads
  are 3-6 dB over them. No pair in the low end.
- `rhythm_check`: on the grid (+0.5 ms, spread 2 ms). Kick punchy (5.8 dB). Beat and Amen
  "soft" (3.5-3.8 dB). Bass rests on each kick hit. Leads duck 3-5 dB on the kick.
- `music_check`: notes A major (0.87), audio A major (0.85), no note out of the scale,
  62 clashes (was 230), bass notes in the chords.
- `repetition_check`: longest stretch without a change 5 bars; repeats only with a
  4-bar period inside the sections.

## Hearing tools: what helped

- `render` with `stems: "leaf"`: the stem table showed the kick at 79 % of the energy
  and the synths 13-20 LU under it in round 1. Gain before the effects fixed it.
- `mix_audit`: the best guide. It named the beat (hats, 4-8 kHz) over the hook and the
  piano under the hook (500 Hz-1 kHz). Hats down and piano one octave up followed.
- `music_check`: found 230 minor-ninth clashes from the chip ornaments (scale neighbor
  over the held hook note). Chord-tone ornaments made it 62.
- `render_variants`: chose the arp level (-15 dB: 28 % heard, the chip keeps its room).
- `rhythm_check`: confirmed the grid, the kick punch and the bass rest on the kick.
- `masking`: confirmed no clash in the low end; pairs in the mids were known from `mix_audit`.
- Pictures: the loudness picture showed the breakdown as loud as the drops. That led to
  the automated limiter gain.

## Hearing tools: weak or wrong

- `render_variants` with `change: "volume"` on the piano gave three identical variants
  (23.4 % heard). The piano had volume automation, and the automation overrides the fader.
  The tool did not warn. Expected: a warning or a change of the automation.
- `render_variants` with `Pad 4 Decay` (drum machine, one-shot pad) gave no difference
  and no warning that the parameter has no effect in one-shot mode.
- `stem_panel` (in `render`): the Riser row shows the sound at bars 25-38 and 113-125.
  The track plays at 17-24 and 73-80 (single-track render, `mix_audit`, song map).
  Some other rows (Hook saw and Chip square in drop B) look 1-5 bars late.
- `music_check` (round 2, bars 25-40): "the notes fit C# minor" with D major chords in
  each 4 bars. The whole song gives A major. Audio chords mix relative chords
  (A major against F# m7, D maj7 against B m7) in 9 bars.
- `sound_check` on "Vocal lead": pitch moves of 1900-2400 cents and notes "an octave down".
  The formant sweep confuses the pitch detection.
- `sound_check` on Hook saw (Rave Stack): "0 single notes checked".
- `rhythm_check`: layered hits on one beat (clap on the kick, 3-5 ms) count as flams.
  32nd rolls and half-time 8ths count as "off grid" (25 Amen hits).
- `timbre_compare` (kick against `demo/audio/drums/kick.wav`): it suggests a higher filter
  cutoff of the synth. For a distorted kick the overdrive tone is the better control.
- `analyze_file` and `render`: tempo 90 BPM (half of 180).

## Tool defects

- `device_add` with a plugin preset (Supernova, Workstation) in `--no-audio` mode:
  "Cannot load the preset: the plugin does not run". `preset_preview` of the same preset
  works. Workaround in the build script: decode the preset state and set each parameter.
- Supernova: `param_set` of "Voice mode" to Legato (2) makes the track silent (-70 LUFS).
- Console `export` returns at once and runs in the background. If the MCP client closes
  the session at once, only a `.tmp` file stays. Expected: an answer when the file is done,
  or a progress message.

## Master v2 (2026-12-19, after the user listened)

The user heard the kick push through the mix and break the groove, most in the second
half. The hearing tools showed two causes:

- `rhythm_check` on bars 97-104: the 16th kick pickups of the gallop beat pulled beat 4
  of each second bar 16.9 ms early, and the kick spread was 5.3 ms.
- `render` loudness: each section had a loudness range of 0.1-0.3 LU. The limiter took
  about 8 dB on each kick and pumped the whole mix.

Changes in `build_jcore.py`:

- The gallop beat has one 8th pickup at the end of each fourth bar.
- The kick is 1.5 dB lower and its decay is 150 ms (was 200 ms).
- The Amen is 1.5 dB lower and has a low shelf of -9 dB at 150 Hz.
- The drum bus glue is softer: 2:1, threshold -8 dB, attack 10 ms.
- The master has a tape saturator (3 dB) before the limiter. The limiter gain is 3 dB
  (was 8 dB), and its release is 150 ms (was 60 ms).

Result: the beat spread in drop B is 1.2 ms. The song is -8.7 LUFS with a true peak of
-1.3 dBTP. The loudness range of the song went from 2.5 LU to 4.2 LU. The drops are
about -7.4 LUFS.

## Master v3 (2026-12-19, after the user listened again)

- Drop B2 (bars 97-112) has a new bass pattern (`bass_bounce`): the offbeat root, the
  octave on the last 16th of each beat, and a run (root, fifth, octave, next root) at the
  end of each fourth bar. The bass is 1.5 dB louder in drop B (volume automation).
- The 32nd pluck arp of drop B (bars 89-112) is now a "Vibrato Whistle" (Supernova)
  counter melody two octaves over the hook, with long notes. The first try at -14 dB
  was the loudest synth (`mix_audit`: hook and chip "low" under it, drop B -6.3 LUFS).
  At -22 dB it is "good" (47 % heard) and drop B is -7.2 LUFS, like drop A (-7.4 LUFS).
- The song is -8.7 LUFS, true peak -1.3 dBTP, loudness range 4.2 LU.

## v2 (2026-12-21)

`build_jcore.py` now builds v2. The structure, the harmony, the Amen patterns, the hook
and the master idea (tape soft clip before a light limiter) stay. The sections above
describe v1; this section gives the changes. New files: `Neon Sakura Overdrive (J-Core).mp3`
(320 kbit/s) and `Agent/Pictures/v2_*.png` (loudness, low end, stem panel).

### The snare problem

Cause (found with `render_variants` on the pad levels, `analyze_file`, `mix_audit`):

- The v1 snare (`audio/drums/snare.wav`) is a noise burst: 75 % of its energy is over
  4 kHz, 2 % in 500 Hz-2 kHz. With the snare pad at -48 dB, drop A changed only by
  -2.8 dB at 8-20 kHz. The snare was a hiss under the open hats, not a backbeat.
- The EQ of the Beat track cut its body (-10 dB under 180 Hz). The Amen EQ cut it too (-9 dB under 150 Hz).
- In the breakdown the only snare was in the Amen, behind the 2.5 kHz low-pass
  (bypass of the filter: +21 dB at 16 kHz).
- Not the cause: the pad numbers, the mute, the sample paths, the side-chain (the drums are not ducked).

Fix: a new "Snare" drum machine (kit `hardcore`): gated snare (pad 5, body), big clap
(pad 4, tail cut to 260 ms) and tight snare (pad 3, crack and rolls) on 2 and 4 in all
drops, on beat 3 (half time) in the breakdown. It is outside the Amen filter. EQ +4 dB at
2.2 kHz, glue. The Amen kit is `acoustic-ish` with `snare_industrial` on pad 3.
Result (`mix_audit`): snare 42 % "good" in drop A, 36 % "low" in the breakdown, 32 % "low" in drop B (v1: no audible part).

### Tracks, synths and features

| Track | Instrument | Features |
|---|---|---|
| Kick | Drum machine, kit `hardcore` | Hardcore kick (drop A, builds, outro), gabber kick (drop B). Sustain 0, decay 300 ms. |
| Snare | Drum machine, kit `hardcore` | See above. |
| Hats | Drum machine, kit `electro` | Open and closed metal hats, pedal hat, shaker, ride bell, clave, laser. |
| Amen | Drum machine, kit `acoustic-ish` | 909 kick, industrial snare (+2 st, 220 ms), ride with a 600 Hz high-pass. +3 dB in drop B. |
| FX hits | Drum machine, kit `hardcore` | Crash, reverse cymbal, riser hit, zap; pad 1 impact, pad 2 downer. |
| Bass | Synth v2 | See "The bass". |
| Reese | Synth v2 "Morph reese" | Drop B. Unison 6 (28 ct), FX 1 tube drive, kit LFO 3 (saw, 1 bar) on the table position, LFO 4 on the cutoff. Low cut 180 Hz. |
| Hook | Supernova "Hyper Table Saw" | Factory table "Sync Saw", table unison 8, inserts hard drive and formant, kit Env 4 on the table position. |
| Saw layer | Synth v2 "Hyper saw lead" | Unison 16 (spread 100 %), FX chain Hyper (dimension 80 %), Compressor as OTT, Distortion (tube). |
| Piano | Workstation "Bright Piano" | As v1. |
| FM chip | FM6, matrix of 8 operators | Square-like voice (op 2 at 2x with self feedback into op 1), bell chime (op 4 at 3.5x into op 3), sub sine (op 5), noise click (op 7). Redux 8 bit. |
| FM bells | FM6 "Matrix Bell 8" | Intro, breakdown, outro. |
| Mono arp | Mono | Note sequencer: 16 steps of root, fifth, octave (0 12 7 12 19 ...) on one held root per bar. Filter 2 SVF morph in series, kit LFO 3 (8 bars) on the cutoff, cutoff automation. |
| Vox shots | Workstation, 4 zones | `vocal_check_this_out` (bar 23), `vocal_count_in` (into drop B), `vocal_word_up` (bar 104), `fx_alien_shot`. |
| Cloud | Sounder Patch, factory "Granular cloud" | Sample 1 = `vocal_word_up.wav`, knob 1 (position) 0 %. Intro, breakdown, outro. |
| Pad | Supernova "Table Glass Pad" | Factory table "Choir Ooh Aah", drawn kit LFO 5 (16 beats) on the table position. +4 dB in drop B. |
| Whistle | Supernova "Vibrato Whistle" | As master v3 (-22 dB). |

Breakdown bars 65-72 now play the chords of the drops under the filtered hook.
The limiter gain is 2.5 dB in drop A and 0 dB in drop B.

### The bass

- Oscillator 1: a formula wavetable "Sakura growl" (64 frames, `wavetable_make`): a sine
  with FM that grows with the frame and gets a saw part. Warp "Bend +". Oscillator 2:
  factory "Sync Saw" with a "Phase dist" warp. Sub: sine, one octave down.
- Voice route: oscillators → filter 1 (SVF morph) → FX 1 (fold) → FX 2 (hard drive) → out.
  The sub goes directly to the output: the low end stays clean.
- Movement: a drawn kit LFO 3 (1 bar) on the table position, kit LFO 4 (triangle, 2 bars)
  on the filter morph, lane 1 (16ths) on the warp depth. Macro 1 (cutoff and fold) is
  automated: 0.05-0.3 in build 1, 0.25-0.55 in drop A, 0.45-0.75 in drop A2, 0.5-0.75 in
  drop B, 0.7-1.0 in drop B2.
- Patterns as v1: offbeat 8ths, rolling octaves (drop A2, drop B), bounce (drop B2).
  The bass is silent on each kick (`rhythm_check`, `masking`).
- The reese of drop B plays a chord tone (F#3, G#3, E3, A3) over the bass, not the root:
  the root one octave up made 1400 unisons with the octave notes of the bass.

### Measurements (final export, `analyze_file`)

- WAV: -8.4 LUFS, true peak -1.3 dBTP, LRA 3.9 LU, no clipped samples, 180.0 BPM.
  Drop A -7.4 LUFS, drop B -7.1 LUFS, breakdown -9.3, intro -10.9, outro -11.2.
  MP3: -8.4 LUFS, true peak -0.5 dBTP.
- `mix_audit` 25-56: kick 43 %, snare 42 %, bass 50 % (good); hook 33 %, saw layer 30 %,
  FM chip 29 %, piano 23 %, hats 20 %, Amen 16 %, pad 16 % (low).
  57-72: snare 36 %, Amen 24 %, cloud 29 %, pad 38 % (low). 81-112: bass 46 %, hats 46 %
  (good); kick 36 %, snare 32 %, hook 31 %, reese 23 %, Amen 21 % (low). No part is "not heard".
- `masking`: all pairs are in 500 Hz-4 kHz. No pair in the low end. Bass silent on the kick.
- `rhythm_check`: on the grid (+0.1 to +1.1 ms, spread 0.8-2.2 ms). Kick, snare, Amen punchy.
- `repetition_check`: longest stretch without a change 1 bar; 4-bar repeats in the drops (90-94 %).
- `music_check`: notes A major (0.86), 0 notes out of the scale, 0 bass notes outside the
  chord, 52 clashes (round 2: 133). The audio fits E major (0.76) a little better than
  A major (0.73); 15 of 128 bars differ (relative chords).

### Rounds

1. Cloud silent, reese, arp, vox and hats "not heard", drop B -6.6 LUFS. Levels up, drop B
   limiter gain down. `music_check`: the speech zone on C4 out of the scale; zones moved to A4-A5.
2. `render_variants` (3 values each, bars 81-84): snare volume -3/0/+3 dB (29/35/40 %
   heard, 0 dB chosen), reese -9/-5/-2 dB (13/19/24 %, -2 dB), FM chip -14/-11/-8 dB
   (29/34/40 %, -12 dB). The low end picture showed a constant line at 220 Hz (A3).
3. `render_variants` on the Amen pads found it: the industrial snare body (+2 st), not the
   ride. It is in the key; a decay of 220 ms keeps it short. Breakdown 65-72 to the drop chords.
4. Amen +3 dB and limiter -0.5 dB in drop B, arp teaser on the piano chords. Export.

### Tools that helped

- `render_variants` with a pad level of -48 dB: it isolates one drum pad in the mix (snare cause, A3 tone).
- `mix_audit`: the levels of all rounds. `rhythm_check`: snare and clap punchy and on the grid.
- `render` with the low end and stem panel pictures: the A3 line and the silent cloud row.
- `music_check`: the vocal zone key, the reese unisons, the hook against the breakdown chords.
- `synth_patch_write` (params, route, fm_routing, sequencer, zones) worked on the first try.
- `device_add` with a plugin preset works now in `--no-audio` mode (v1 defect is gone).

### Defects and weak spots (new, not in `demo/tbm/NOTES_v3.md`)

- Console `patch N sample 1 FILE`: the answer is "The import of sample 1 started." A render
  right after it plays without the sample, with no message. Expected: an answer when the
  import is done, or a state to read.
- Factory patch "Granular cloud" with a short sample (`vocal_word_up.wav`, 2 s): silent
  (-70 LUFS). The grain position (0.4 of the file and the drift) reads the silence after the
  word. No tool warned (`sound_check` and `mix_audit` say only "silent"). Knob 1 at 0 % fixed it.
- `music_check` counts the notes of unpitched Workstation zones (speech samples played at
  their root): C4 "out of the scale" and 150 clashes, though its audio part says "Vox shots
  fits its notes only 14 %: a noise sound". Expected: no clash check for such parts.
- Console `exportsong "PATH"` keeps the quotes in the path ("Cannot write .../\"/home/...").
  `export` takes the same quoted path. Expected: the same quote rules.
- Console `export wav 24 48k ...`: "`48k` is for MP3 files". The help shows `[44.1k|48k]`
  without this limit.
- Console `export mp3 320`: the answer gives "true peak -1.3 dBTP"; `analyze_file` of the MP3
  gives -0.5 dBTP. The answer gives the value before the encoder.
- `render_variants` with `change: "volume"`: the values are track volumes, not changes to
  the current volume. The description does not say it. A pad level of "-60 dB" became
  -48 dB (the minimum) with no note.
- `sound_check` on Mono arp: "D4 moves 701.5 cents in the note": the sequencer steps count
  as a pitch move of one held note.
- `music_check` audio key: E major (0.76) against A major (0.73) for a song in A major with
  D E C#m F#m drops. The v1 notes found C# minor for drop A.
