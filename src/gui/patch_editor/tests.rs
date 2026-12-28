use eframe::egui::pos2;
use sounder_patch::ModuleKind;
use sounder_patch::library::Rate;

use super::cache::local_id;
use super::graph::fit;
use super::layout::{curve, distance_to_segment};
use super::*;

#[test]
fn cables_and_problems_map_to_the_open_graph() {
    assert_eq!(local_id("5/2", "5/"), Some(ModuleId(2)));
    assert_eq!(local_id("5/2/7", "5/"), Some(ModuleId(2)));
    assert_eq!(local_id("4", "5/"), None);
    assert_eq!(fit("Oscillator", 4), "Osc…");
    let curve = curve(pos2(0.0, 0.0), pos2(100.0, 50.0), 1.0);
    assert_eq!(curve.first(), Some(&pos2(0.0, 0.0)));
    assert_eq!(curve.last(), Some(&pos2(100.0, 50.0)));
    assert!(distance_to_segment(pos2(5.0, 1.0), pos2(0.0, 0.0), pos2(10.0, 0.0)) < 1.01);
    let mut patch = sounder_patch::factory::init_instrument();
    let osc = patch.graph.modules[1].id;
    let lfo = patch.graph.add(ModuleKind::Lfo).unwrap();
    patch.graph.connect_named(osc, "Out", lfo, "Rate").unwrap();
    let cache = Cache::new(&patch, &[]);
    assert!(cache.problems.contains_key(&lfo));
    assert_eq!(cache.bad_cables.len(), 1);
    assert_eq!(
        cache.signal(&patch.graph, osc, 0),
        Some((Rate::Audio, true))
    );
}
