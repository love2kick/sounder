# Demo sounds: sources and licenses

All files in `audio/` are free to use, change and distribute for any
purpose. You do not have to give attribution.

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
