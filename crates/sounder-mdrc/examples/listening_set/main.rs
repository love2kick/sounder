//! Write the listening sets of the chip: short WAV files at 48 kHz.
//!
//! `cargo run --release -p sounder-mdrc --example listening_set -- <chip|filter> <folder>`

use std::path::Path;

mod chip_set;
mod filter_set;
mod phrase;
mod player;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// The level for one voice alone.
const SOLO: f32 = 1.2;

/// The level for three voices together.
const FULL: f32 = 0.55;

fn main() -> Result<()> {
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    let [set, folder] = &arguments[..] else {
        return Err("give the set (chip or filter) and the folder".into());
    };
    let folder = Path::new(folder);
    std::fs::create_dir_all(folder)?;
    match set.as_str() {
        "chip" => chip_set::write_all(folder),
        "filter" => filter_set::write_all(folder),
        _ => Err(format!("no set has the name {set}").into()),
    }
}
