//! A plugin process without the rest of Sounder:
//! `sounder-plugin-host --plugin-host <FILE>`, or a scan of one plugin file:
//! `sounder-plugin-host --clap-scan <FILE>`.
//!
//! The tests of `sounder-plugin` use it. The `sounder` program has the same
//! functions as `sounder --plugin-host <FILE>` and `sounder --clap-scan <FILE>`.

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
        (Some(flag), Some(path)) if flag == sounder_plugin::SCAN_FLAG => {
            println!("{}", sounder_plugin::catalog::scan_output(Path::new(&path)));
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("Usage: sounder-plugin-host --plugin-host <FILE> | --clap-scan <FILE>");
            ExitCode::from(2)
        }
    }
}
