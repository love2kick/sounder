# Dead Signal v3 (TBM)

140 BPM, 4/4, F minor (Fm Fm Db Eb), 64 bars, 1:53 with the tail.
`build_v3.py` makes the full project through MCP. Run it from the repo root:
`python3 demo/tbm/build_v3.py` (about 4 minutes). Version 1 and 2 stay as they were.

## Files

- `tbm_v3.sounder`: the project. All sample paths are relative (`../audio/drums/...`).
- `tbm_v3.mid`: the MIDI of all tracks (console `exportsong`).
- `Dead Signal v3 (TBM).wav` (24 bit, 48 kHz) and `Dead Signal v3 (TBM).mp3` (320 kbit/s):
  console `export`. Both are git-ignored.
- `Agent/Pictures/v3_*.png`: loudness, low end and stem panel of the final mix.
- The drum samples and kits come from `demo/kits/make_drums.py` (see `demo/SOURCES.md`).

## Structure

| Bars | Section | What plays |
|---|---|---|
| 1-8 | Intro | Vowel pad, FM bells, pedal hats, gong. Acid line from bar 5, its cutoff opens. |
| 9-16 | Build | Industrial kick (quarters, 8ths in 15, 16ths in 16), hats. Snare from 13, roll 15-16. Bass 1 from 13 (Macro 1 at 0). Riser and reverse cymbal into 17. |
| 17-24 | Drop A1 | Fold kick, snare and dirty clap, hats, bass 1, table lead riff, FM metal stabs. Impact and crash on 17. |
| 25-32 | Drop A2 | Open hats, rim ghosts, acid line, wide lead one octave up. Macro 1 of bass 1 opens to 0.6. Tom fills on 24 and 32. |
| 33-40 | Break | Gong, pad, bells, Workstation metal chords, low-passed lead. Acid from 37. Snare roll and kick 8ths 39-40. The limiter gain is 3 dB lower. |
| 41-48 | Drop B1 | Gabber kick, half-time snare in each second bar, ride. Bass 1 plays the first half of each bar, bass 2 (reese) answers. Metal keys on the offbeats. |
| 49-56 | Drop B2 | Acid line and wide lead come back, more rim ghosts. Macro 1 goes from 0.7 to 0.95. |
| 57-64 | Outro | Fold kick (57-60), bass 1, snare, pad, bells. Fade 61-65. |

## Scenes

The Session view has one scene for each section of the arrangement (Intro, Build, Drop A1,
Drop A2, Break, Drop B1, Drop B2, Outro).
Each scene has one clip for each track that plays in the section, made with the console
command `sectiontoscene`. "▶ In order" plays the full song from the scenes.
A scene has no automation of the master and of a track without a clip in the section. Thus the
Break is 1.7 dB louder than in the arrangement, and the Outro does not fade.

## Tracks, synths and features

| Track | Instrument | Features |
|---|---|---|
| Kick | Drum machine, kit `hardcore` | Pad 3 gets `kick_industrial.wav`. Pads 1-2: sustain 0, decay 320 ms. EQ, tape saturator. |
| Snare | Drum machine, kit `industrial` | Industrial snare, dirty clap, rim ghosts, noise snare, tom fills. EQ. |
| Hats | Drum machine, kit `industrial` | Dirty closed hat, pedal hat, open metal hat (choke group), ride, metal hit line, noise burst. |
| FX hits | Drum machine, kit `hardcore` | Crash, reverse cymbal, riser. Pads 1-2 get the gong and the impact. |
| Bass table | Synth v2 | Bass 1, see below. |
| Bass reese | Supernova "Fold Table Bass" | Bass 2, see below. |
| Acid seq | Mono "Seq Acid Line" | Note sequencer (16 steps, slides, accents) on a held F3. Filter 2 SVF morph in series, metalizer. Kit LFO 3 on the cutoff, cutoff automation. Overdrive. |
| Lead table | Supernova "Sync Lead" | Factory table "Sync Saw" (table mix 0.6, table unison 4). Inserts: hard drive, formant. Kit Env 4 on the table position. Low-pass automation in the break. |
| Lead wide | Synth v2 "Hyper saw lead" | Unison 16 (spread 100 %). FX chain: Hyper (dimension 80 %), Compressor as OTT (depth 60 %, up 60 %), Distortion (tube). Comb insert. |
| Metal FM | FM6, matrix of 8 operators | 6 links (feedback 7→7, cross link 3→5), 4 outputs, ratios 3.53, 7.13, 5.19. Stabs in the drops, bells in intro, break and outro. Redux. |
| Metal keys | Workstation | 3 zones from the new samples (`fm_bell`, `steel_hit`, `metal_hit`). Room effect. Chords in the break, offbeat stabs in drop B. |
| Pad vowel | Synth v2 "Glass hyper pad" | Factory table "Vowels AEIOU", unison 16, formant insert. Drawn kit LFO 5 (16 beats) on the table position. |

Returns: reverb, ping-pong delay (1/8 dotted), "Smear": a Sounder Patch effect with the
factory patch "Spectral smear" (blur 70 %, whisper 30 %). The FM bells, the metal keys and
the pad send to it. Drum bus: glue 2:1, parallel overdrive (mix 0.3). Master: EQ, glue,
tape saturator, limiter (true peak, ceiling -1 dB, gain 4.5 dB, 1.5 dB in bars 33-38).
Each synth except the drums has a side-chain compressor on the kick.

## The bass

- Bass 1 "Bass table" (Synth v2, mono, legato glide 30 ms). Oscillator 1 plays a formula
  wavetable of 64 frames (`wavetable_make`): a sine with FM that grows with the frame and
  gets a saw part. Warp 1 "Bend +". Oscillator 2: factory table "Wavefold" with a "Phase
  dist" warp. Sub: sine, one octave down.
- Voice route (`synth_patch_write` `route`): oscillators → filter 1 → FX 1 (fold) → FX 2
  (hard drive) → out. The sub goes directly to the output: the low end stays clean under the dirt.
- Movement: a drawn kit LFO 3 over one bar on the table position (0.7), kit LFO 4 (triangle,
  2 beats) on the filter morph (SVF: low pass to band pass), lane 1 (16 steps of a 16th) on
  the warp depth. Macro 1 moves the cutoff and the fold amount. The automation of Macro 1
  opens the bass section by section (0 in the build, 0.25 to 0.6 in drop A, 0.7 to 0.95 in drop B2).
- Pattern: the TBM roll (root, octave, root on the 16ths after each kick), a run Bb-C-Eb at
  the end of each fourth bar. The bass is silent on each kick (pattern and side-chain).
- Bass 2 "Bass reese" (Supernova, drop B): a harmonic wavetable with 3 key frames and a
  spectral morph to 32 frames, table unison 6 (28 ct), inserts comb and hard drive, kit
  LFO 3 (saw, 1 bar) on the table position. It plays the second half of each bar, one
  octave over bass 1, with chord tones of each bar. A low cut at 160 Hz keeps it out of the sub.

## Measurements (final export, `analyze_file`)

- Loudness -8.2 LUFS, true peak -1.1 dBTP, LRA 6.6 LU, no clipped samples, DC -0.001,
  correlation 0.72, tempo 140.1 BPM. The MP3: -8.3 LUFS, true peak -0.6 dBTP.
- `mix_audit` drop A (17-32): kick 53 %, bass 1 52 % (good). Snare 33 %, wide lead 33 %,
  table lead 31 %, metal FM 30 %, acid 29 %, hats 27 %, FX hits 27 % (low).
- `mix_audit` drop B (41-56): kick 50 %, bass 1 48 %, bass 2 44 % (good). Hats 37 %,
  snare 32 %, table lead 29 %, acid 28 %, wide lead 28 %, metal keys 27 %, metal FM 26 %,
  FX hits 22 % (low). No part is "not heard" or "too loud".
- `masking` 41-48: all pairs are in 500 Hz-8 kHz (hats, metal keys, metal FM, reese). No pair
  in the low end. Both basses are silent on each kick.
- `rhythm_check` 17-24: on the grid (-0.1 ms, spread 2.9 ms). Kick punchy (9.5 dB), snare
  punchy (5.9 dB), hats soft (1.8 dB).
- `repetition_check`: the longest stretch without a change is 1 bar. Repeats have a 4-bar period
  (drop A2 96 %, drop B 93 %).
- `music_check`: F minor (correlation 0.97-0.98), 0 notes out of the scale, 0 bass notes
  outside the chord, 26 clashes (C#5 of the riff against the G5 stab in the Eb bars: the
  tritone of Eb7).

## Rounds

1. Kick 79 % of the energy, the long tails of the gabber and fold kicks made a constant tone
   at 55-65 Hz (low end picture). Kick pads got sustain 0 and a short decay, synths up.
2. Bass 1 "too loud" (53 % of the energy). Levels set again.
3. The loudness picture showed the break as loud as the drops. The acid starts at 37 in the
   break, and the limiter gain is 3 dB lower there.
4. `render_variants` (3 values each, bars 41-44): drive of bass 1 (25/45/70 %: less than
   0.1 LU, 47-52 % heard, 65 % chosen), kick decay (250/320/420 ms: ±2.4 dB at 63 Hz,
   320 ms kept), reese level (-8/-5/-2 dB: 38/43/49 % heard, -3 dB chosen).
   `music_check` found E and F# in the reese line and a C# run over the Eb chord: fixed.
5. Final checks. A last fix moved the FM stab from the root to the third.

## Tools that helped

- `render` with `stems: "leaf"` and the views `low_end`, `loudness`, `stem_panel`: the
  low end picture showed the kick tails as a constant tone; the loudness picture showed the flat break.
- `mix_audit`: the main guide for the levels in rounds 1-3.
- `music_check`: found the out-of-scale reese notes and the tritone in the bass run.
- `synth_patch_write` and `mod_route`: one call for a full synth state, a clear error with the
  path and the allowed values (for example `params.Glide: Use one of: Off, Always, Legato`).
- `wavetable_make` (formula, factory, harmonics with spectral morph) worked on the first try.

## Defects and weak spots

- `device_add` with a Supernova preset key on a track that has Synth v2: Sounder makes a new
  track (`new_tracks: [2]`), but `preset` names track 1, device "Synth", 0 changes.
  Expected: the preset in the plugin of the new track in the answer, or an error.
- `browser_search` (category `kits`): each kit shows two times.
- `analyze_file` on a drum hit shorter than 0.4 s: `loudness_lufs` -70 (the gate of the
  integrated loudness). Expected: a short-term or momentary value for one-shots.
- `mod_route` `settings`: `mode: "Free"` (the text of `synth_patch_read`) fails ("Use
  mode=retrigger, free..."); `points` as the list of `synth_patch_read` fails with
  "Setting `points=[{"x"` has no correct number". Only `"0:0,0.25:1"` works. Expected: the
  read shape is also a write shape.
- Console `patch d23 load factory:Spectral smear` fails with the usage text. It works only with
  quotes (`"factory:Spectral smear"`). The help shows `factory:Classic subtractive` without quotes.
- `params_read` on a Sounder Patch effect gives "Knob 1" to "Knob 16", not the knob names
  (Blur, Shift...), and 16 knobs for a patch with 5.
- `project_info`: the group track has `kind: "audio"`. Expected: `group`.
- `automation_write` on an instrument parameter: `"value": "200 Hz"` fails ("not a correct
  number"). Only a number works. A gain text (`-4db`) works for volume.
- `sound_check` on the Mono with its sequencer: it checks the 4 held notes, not the notes
  that the sequencer plays. `music_check` counts the held F3 as unisons with the bass (158).
- `rhythm_check`: the impact and the reverse cymbal of "FX hits" count as flams and "off grid".
- Export MP3 320: true peak -0.6 dBTP with a limiter ceiling of -1.0 dBTP (encoder overshoot),
  with no warning.
- `tbm_v3.sounder` was 1.5 MB (v2: 0.26 MB). The cause was the samples of the
  `wavetable_make` tables "Dead growl" and "Reese keys", not the Workstation zones (phase
  117, D130). Since phase 122 (format 23) the file keeps the recipe of these tables: the
  rebuilt project is 0.33 MB and exports the same WAV bytes.
- Speed: each MCP call takes about 0.45 s with 12 tracks. The build has about 470 calls.
