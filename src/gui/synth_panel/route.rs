//! The Route page: the graph of the voice route and the knobs of its selected block.

use eframe::egui::Ui;
use sounder_core::route::Node;
use sounder_dsp::synth2 as s2;

use super::Panel;
use crate::controller::LearnTarget;
use crate::gui::actions::Action;
use crate::gui::route_page;

impl<L, A> Panel<'_, L, A>
where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    /// Show the voice route: the preset buttons and the graph, with the
    /// knobs of the selected block next to it.
    pub(super) fn route_page(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.horizontal_top(|ui| {
            route_page::presets(ui, self.controller, self.track, actions);
            route_page::graph(ui, self.controller, self.track, actions);
            ui.separator();
            let node = route_page::selected(ui, self.track);
            let params = node_params(node);
            // Two rows of knobs fit next to the graph.
            let columns = params.len().div_ceil(2).max(1);
            self.section(ui, node.name(), params, columns, actions);
        });
    }
}

/// Give the knobs of a block of the voice route.
fn node_params(node: Node) -> Vec<usize> {
    match node {
        Node::Osc(n) => (0..s2::OSC_PARAMS)
            .map(|offset| s2::osc_param(usize::from(n), offset))
            .collect(),
        Node::Sub => vec![s2::SUB_LEVEL, s2::SUB_WAVE, s2::SUB_OCTAVE],
        Node::Noise => vec![
            s2::NOISE_LEVEL,
            s2::NOISE_TYPE,
            s2::NOISE_PITCH,
            s2::NOISE_KEY_TRACK,
        ],
        Node::Ring => vec![s2::RING],
        Node::Filter(n) => {
            let first = [s2::FILTER1, s2::FILTER2][usize::from(n)];
            (first..first + s2::FILTER_PARAMS)
                .chain([s2::morph_param(first)])
                .collect()
        }
        Node::Insert(n) => (0..s2::INSERT_PARAMS)
            .map(|offset| s2::insert_param(usize::from(n), offset))
            .collect(),
        Node::Out => vec![s2::AMP_LEVEL, s2::FILTER_BALANCE, s2::VOLUME],
    }
}
