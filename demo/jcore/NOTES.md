# Neon Sakura Overdrive (J-Core)

180 BPM, 4/4, A major (drops on F#m colors), 128 bars, 2:51 (2:53 with the tail).
The build script `build_jcore.py` makes the full project through MCP. Run it from the repo root.

## Files

- `neon_sakura_overdrive.sounder`: the project.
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
