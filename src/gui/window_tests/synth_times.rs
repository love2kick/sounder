//! The time of the synth panels with a picture for one frame.

use super::*;
use crate::controller::mods::ModOwner;

/// Give the lowest of 5 mean times: other programs only add time.
fn best_ms(harness: &mut Harness<'static, SounderApp>) -> f64 {
    let times = (0..5).map(|_| mean_ui_ms(harness));
    times.fold(f64::INFINITY, f64::min)
}

/// Give the files of the zones of the test: drum samples of the demo.
pub(super) fn drum_files() -> Vec<std::path::PathBuf> {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("demo/audio/drums");
    let mut files: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "wav"))
        .collect();
    files.sort();
    files
}

/// Print the mean `ui` time of each synth panel with a picture. Run it with
/// `cargo test --profile fast -- --ignored synth_picture_times --nocapture`.
#[test]
#[ignore = "a timing test: cargo test --profile fast -- --ignored synth_picture_times"]
fn synth_picture_times() {
    let mut harness = window();
    let fm6 = plugin_track(&mut harness, sounder_fm6::ID);
    synth_ui::set_plugin_page(&harness.ctx, fm6, 1);
    println!("FM6, page Ops: {:.3} ms", best_ms(&mut harness));
    plugin_track(&mut harness, sounder_sketch::ID);
    println!("Sketch: {:.3} ms", best_ms(&mut harness));
    plugin_track(&mut harness, sounder_mono::ID);
    println!("Mono: {:.3} ms", best_ms(&mut harness));
    let ws = plugin_track(&mut harness, sounder_workstation::ID);
    println!("Workstation, no zones: {:.3} ms", best_ms(&mut harness));
    let files = drum_files();
    let live = controller_mut(&mut harness);
    live.add_zone_files(ModOwner::Track(ws), &files, 36)
        .unwrap();
    frames(&mut harness, 60);
    let time = best_ms(&mut harness);
    println!("Workstation, {} zones: {time:.3} ms", files.len());
}
