# Workstation samples: sources and licenses

All files in this folder are free to use, change and distribute for any
purpose. You do not have to give attribution.

No file comes from the reference instrument of Workstation or from a sample
set that was made from it.

`scripts/workstation-samples.sh` makes all files and `map.txt` again. The
script downloads the source files and runs
`crates/sounder-workstation/examples/make_samples.rs`.

## Recorded files: VSCO 2 Community Edition

- Source: <https://github.com/sgossner/VSCO-2-CE> (branch `master`), by
  Versilian Studios. The upright piano was sampled by Simon Dalzell of Ivy
  Audio (see `Keys/Upright Piano/Info.txt` in the set).
- License: CC0 1.0 Universal (public domain dedication). See the `LICENSE`
  file of the set.

| Files in this folder | Multisample | Source files in VSCO 2 CE |
|---|---|---|
| `piano_mf_<key>.wav` | Piano (velocity 1 to 100) | `Keys/Upright Piano/Player_dyn2_rr1_<nnn>.wav`, every fourth file |
| `piano_f_<key>.wav` | Piano (velocity 101 to 127) | `Keys/Upright Piano/Player_dyn3_rr1_<nnn>.wav`, every fourth file |
| `strings_<key>.wav` | Strings | `Strings/Violin Section/susVib/VlnEns_susVib_<note>_v2.wav` |
| `cello_<key>.wav` | Cello | `Strings/Cello Section/susvib/susvib_<note>_v3_1.wav` |
| `trumpet_<key>.wav` | Trumpet | `Brass/Trumpet/sus/Sum_SHTrumpet_sus_<note>_v3_rr1.wav` |
| `horn_<key>.wav` | Horn | `Brass/F Horn/sus/MOHorn_sus_<note>_v2_1.wav` |
| `flute_<key>.wav` | Flute | `Woodwinds/Flute/susNV/LDFlute_susNV_<note>_v1_1.wav` |
| `harp_<key>.wav` | Harp | `Strings/Harp/KSHarp_<note>_mf.wav` |
| `marimba_<key>.wav` | Marimba | `Percussion/Marimba/Marimba_hit_Outrigger_<note>_loud_01.wav` |
| `glock_<key>.wav` | Glockenspiel | `Percussion/Glock/glock_medium_<note>.wav` |

`<key>` is the MIDI key of the root (60 is middle C). The exact list of the
source files is in `make_samples.rs` (`make_samples --list` prints it).

Changes to the recorded files:

- One channel (the mean of the channels), 44.1 kHz, 16-bit PCM.
- The silence at the start is removed (2 ms stay before the sound).
- One-shot sounds (piano, harp, marimba, glockenspiel) are shorter (1 to
  2.5 s) and have a fade-out at the end.
- Sustained sounds (strings, cello, trumpet, horn, flute) end after the loop.
  The last part of the loop has a crossfade into the part before the loop
  start, so the loop has no click.
- Each file has a new gain: its peak is at -1 dBFS. The soft piano layer is
  6 dB lower.
- The files have new names.

## Drum files: the Sounder demo

`drum_<key>.wav` (Drum Kit) come from `demo/audio/drums` (Stargate sample
pack, CC0 1.0, see `demo/SOURCES.md`). Changes: one channel, at most 2 s with
a fade-out, one gain for all drum files.

## Synthesized files

These files were made for Sounder by `make_samples.rs`. Author: the Sounder
project. License: CC0 1.0 Universal (public domain dedication).

| Files | Multisample | How they are made |
|---|---|---|
| `organ_<key>.wav` | Organ | Additive synthesis: drawbars 16', 8' and 5 1/3', one loop of whole cycles |
| `organ_bright_<key>.wav` | Bright Organ | Additive synthesis: drawbars 8', 4', 2 2/3', 2' and 1' |
| `choir_<key>.wav` | Choir | Five singers: harmonics with the formants of the vowel "ah", small detune and vibrato, a crossfade loop |
| `bell_<key>.wav` | Bell | Inharmonic partials with different decay times (after J.-C. Risset) |
| `bass_<key>.wav` | Pick Bass | A plucked string (Karplus-Strong) |
| `saw_`, `square_`, `pulse_`, `sine_<key>.wav` | Saw, Square, Pulse, Sine | Additive synthesis without aliasing, one loop of whole cycles |
| `noise_60.wav` | Noise | White noise with a crossfade loop |

No good CC0 recordings of an organ, a choir, a bell or an electric bass were
found in the sources above. These sounds are synthesized.
