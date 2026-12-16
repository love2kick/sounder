//! The CLAP plugin file of the Workstation synth (`Workstation.clap`).
//!
//! The synth code is in `sounder-workstation`. Sounder links that crate and has the
//! synth built in. This crate only exports the CLAP entry for other hosts: a
//! `clap_entry` symbol in the `sounder-workstation` library would clash with the
//! entries of the other synths in the Sounder program.

sounder_synths::export_synth!(sounder_workstation::Workstation);
