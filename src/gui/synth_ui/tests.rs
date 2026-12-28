use super::*;

/// M-5: the way to a knob opens its page, and selects its operator in FM6.
/// The page that shows the knob already stays.
#[test]
fn the_page_of_a_knob_opens_with_its_operator() {
    use crate::gui::{synth_hero, synth_layouts};
    let layout = synth_layouts::plugin_layout(sounder_fm6::ID).unwrap();
    let infos: Vec<ParamInfo> = sounder_fm6::PARAMS
        .iter()
        .map(|p| ParamInfo::linear(p.name, 0.0, 1.0, 0.0, sounder_dsp::param::Unit::None))
        .collect();
    let track = TrackId(1);
    let ctx = egui::Context::default();
    let index = infos
        .iter()
        .position(|info| info.name.starts_with("Op 5 "))
        .unwrap();
    let page = param_page(&ctx, track, layout, &infos, 0, index);
    let op = synth_hero::operator(&ctx, track);
    let blocks = layout.pages[page].blocks.iter();
    assert_eq!(op, 5);
    assert!(
        blocks
            .flat_map(|block| block.params_of(&infos, op))
            .any(|i| i == index)
    );
    assert_eq!(param_page(&ctx, track, layout, &infos, page, index), page);
}
