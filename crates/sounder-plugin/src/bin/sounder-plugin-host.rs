//! A plugin process without the rest of Sounder:
//! `sounder-plugin-host --plugin-host <FILE>`.
//!
//! The tests of `sounder-plugin` use it. The `sounder` program has the same
//! function as `sounder --plugin-host <FILE>`.

use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    match (args.next(), args.next()) {
        (Some(flag), Some(path)) if flag == sounder_plugin::PLUGIN_HOST_FLAG => {
            match sounder_plugin::isolation::run_child(Path::new(&path)) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("{error}");
                    ExitCode::FAILURE
                }
            }
        }
        _ => {
            eprintln!("Usage: sounder-plugin-host --plugin-host <FILE>");
            ExitCode::from(2)
        }
    }
}
