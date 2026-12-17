# Factory impulse responses

Sounder made these files with code: noise with an exponential decay, early
reflections and a low-pass filter that closes over time
(`sounder_dsp::effects::convolution::factory_impulse`). They are 48 kHz stereo
WAV files with 32-bit float samples.

| File | Space | Decay (RT60) |
|------|-------|--------------|
| Room.wav | Small room | 0.6 s |
| Plate.wav | Plate | 1.8 s |
| Hall.wav | Hall | 3.0 s |

License: CC0 1.0 (public domain). No third-party recording is in this folder.

To make the files again, run `SOUNDER_WRITE_IMPULSES=1 cargo test factory_impulse_files`.
