# Demo sounds: sources and licenses

The files from the sample pack and `bass_sounder_120.wav` are free to use,
change and distribute for any purpose. You do not have to give attribution.
The synthesized drum samples in the group folders of `audio/drums/` have
the license of the Sounder repository (see the last section).

## Files from the Stargate sample pack

- Source: <https://github.com/stargatedaw/stargate-sample-pack> (branch `main`)
- License: CC0 1.0 Universal (public domain dedication). See the `LICENSE`
  file of the sample pack.

| File in `audio/`             | Original file in the sample pack                                   | Author (per the pack)  |
|------------------------------|--------------------------------------------------------------------|------------------------|
| `drums_main_120.wav`         | `stargate-sample-pack/microlag/Loops/Drums_120BPM.wav`             | microlag               |
| `beat_funky_120.wav`         | `stargate-sample-pack/fugue-state-audio/loops/120-funkybeat.wav`   | Fugue State Audio      |
| `hats_filtered_120.wav`      | `stargate-sample-pack/fugue-state-audio/loops/120-filterhats.wav`  | Fugue State Audio      |
| `perc_crossed_120.wav`       | `stargate-sample-pack/fugue-state-audio/loops/120-crossed.wav`     | Fugue State Audio      |
| `vocal_count_in.wav`         | `stargate-sample-pack/microlag/One-Shots/Vocals/One_Two_Three_Let's_Go.wav` | microlag      |
| `vocal_word_up.wav`          | `stargate-sample-pack/microlag/One-Shots/Vocals/Word_Up.wav`       | microlag               |
| `vocal_check_this_out.wav`   | `stargate-sample-pack/microlag/One-Shots/Vocals/Vocal_Check_This_Out.wav` | microlag        |
| `fx_alien_shot.wav`          | `stargate-sample-pack/microlag/One-Shots/FX/Alien_Shotgun_G.wav`   | microlag               |

Changes to the original files:

- The sample format changed from 24-bit to 16-bit PCM. The sample rate
  (44.1 kHz) and the channels (stereo) did not change.
- `beat_funky_120.wav`: the last 10 frames are removed. Now the loop is
  exactly 2 bars at 120 BPM (176400 frames).
- The files have new names.

## Drum one-shots in `audio/drums/` (from the Stargate sample pack)

- Source: the same sample pack and license as above (CC0 1.0 Universal).
- Author (per the pack): Fugue State Audio, kit "x0xproc1".
- `demo/drums.sounderkit` (the default drum kit) and the "Drum machine"
  track of the demo use these files.

| File in `audio/drums/` | Original file in the sample pack                                             |
|------------------------|------------------------------------------------------------------------------|
| `kick.wav`             | `stargate-sample-pack/fugue-state-audio/drums/kicks/x0xproc1-kick.wav`       |
| `snare.wav`            | `stargate-sample-pack/fugue-state-audio/drums/snares/x0xproc1-snare.wav`     |
| `clap.wav`             | `stargate-sample-pack/fugue-state-audio/drums/claps/x0xproc1-clap.wav`       |
| `rim.wav`              | `stargate-sample-pack/fugue-state-audio/drums/percussion/x0xproc1-rimshot.wav` |
| `hat_closed.wav`       | `stargate-sample-pack/fugue-state-audio/drums/hihats/x0xproc1-hatclsd.wav`   |
| `hat_open.wav`         | `stargate-sample-pack/fugue-state-audio/drums/hihats/x0xproc1-hatopen.wav`   |
| `crash.wav`            | `stargate-sample-pack/fugue-state-audio/drums/cymbals/x0xproc1-crash.wav`    |
| `ride.wav`             | `stargate-sample-pack/fugue-state-audio/drums/cymbals/x0xproc1-ride.wav`     |

Changes to the original files:

- The sample format changed from 24-bit to 16-bit PCM. The sample rate
  (44.1 kHz) and the channels (stereo) did not change.
- The files have new names. The length did not change (all files are
  shorter than 1.2 seconds).

The other pads of the default kit use the synthesized voices of the drum
machine. They have no audio file.

## Files made for Sounder

| File in `audio/`        | Description                                                         |
|-------------------------|---------------------------------------------------------------------|
| `bass_sounder_120.wav`  | A synthesized bass loop: 4 bars at 120 BPM, eighth notes A, A, F, G. |

- Author: the Sounder project. A script made the file from sine waves.
- License: CC0 1.0 Universal (public domain dedication).

## Synthesized drum samples in `audio/drums/<group>/` and the kits in `kits/`

- Author: the Sounder project. Sounder made each sound: one note of a
  synth renders alone through the MCP server (`render` with `track`). No
  sound comes from another sample pack or recording.
- License: the same license as the Sounder repository.
- `kits/make_drums.py` makes all files again (start it from the repository
  folder). It keeps the parameters of each sound.
- Processing after the render (the script): sum to mono (all kicks, snares,
  claps and toms, and each sound with almost no stereo), remove the DC
  (10 Hz high-pass), cut the silence, a short fade-out, true peak at -1 dB,
  24-bit 48 kHz WAV. `fx/reverse_cymbal.wav` is a crash played backwards.

| Group      | Files                                                                                               | Presets and devices used                                                                                     |
|------------|-----------------------------------------------------------------------------------------------------|--------------------------------------------------------------------------------------------------------------|
| `kicks/`   | `kick_909`, `kick_808_long`, `kick_808_short`, `kick_gabber`, `kick_hardcore`, `kick_industrial`, `kick_tight`, `kick_boom` | Synth v2 "Kick" and "Fold kick" (pitch envelope, fold warp, Distortion, Crush insert), Overdrive, Saturator, Redux |
| `snares/`  | `snare_tight`, `snare_fat`, `snare_noise`, `snare_industrial`, `snare_rim`, `snare_808`, `snare_gated` | Synth v2 "Snare" (noise types Pink and Metal, Ring insert, Reverb), Overdrive, Redux                          |
| `claps/`   | `clap_808`, `clap_tight`, `clap_big`, `clap_dirty`                                                  | Synth v2 "Clap" (four notes 11 ms apart), Overdrive, Redux                                                  |
| `hats/`    | `hat_closed_tight`, `hat_closed_metal`, `hat_closed_dirty`, `hat_pedal`, `hat_open`, `hat_open_metal`, `hat_open_trash` | Synth v2 "Hi-hat" and "Metal hat", Redux                                                    |
| `cymbals/` | `ride_metal`, `ride_bell`, `crash_bright`, `crash_dark`, `china`                                    | Synth v2 "Metal hat" and "Hi-hat" (Hyper, Ring insert, Reverb), FM6 "Matrix Bell 8"                          |
| `toms/`    | `tom_low`, `tom_mid`, `tom_high`, `tom_industrial`                                                  | Synth v2 "Tom" (Metal noise, Crush insert), Overdrive                                                       |
| `perc/`    | `cowbell`, `shaker`, `clave`, `zap`, `metal_hit`, `noise_burst`, `fm_bell`, `steel_hit`, `laser`    | Synth v2 "Init", "Zap perc", "Metallic hit"; Supernova noise with a Fold insert; FM6 "Tube Bell", "Steel Drum"; Mono "Laser Zap" |
| `fx/`      | `reverse_cymbal`, `riser_hit`, `impact`, `downer`, `gong`                                           | Synth v2 "Metal hat", "Noise riser", "Kick" (low note, Reverb, Distortion), "Downer"; FM6 "Gong"             |

The kits use these samples on all 16 pads (notes 36 to 51, General MIDI
drum names; the hats on notes 42, 44 and 46 choke each other):
`kits/industrial.sounderkit`, `kits/hardcore.sounderkit`,
`kits/electro.sounderkit` and `kits/acoustic-ish.sounderkit`.

## The song in `synthwave/`

"Cartridge Sunset" has no audio files of its own. Its chords, melodies and patterns were written
for Sounder, and they have the license of the Sounder repository. The song uses these files of
`audio/`, with the sources above:

- From the Stargate sample pack: `vocal_count_in.wav`, `vocal_check_this_out.wav` and the drums
  `kick`, `snare`, `hat_closed`, `hat_open` and `ride`.
- Made with Sounder: `kick_909`, `snare_gated`, `clap_big`, `shaker`, the toms, `crash_dark`,
  `impact`, `reverse_cymbal`, and the other sounds of the kit `electro` on pads without notes.
