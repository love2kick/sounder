use sounder_dsp::filter::SvfTap;
use sounder_dsp::lfo::LfoShape;

use super::block_display::filter_tap;
use super::lfos::lfo_shape;
use super::page_view::common_words;
use super::*;
use crate::gui::synth_displays::named_wave;

#[test]
fn named_waves_have_their_shapes() {
    assert_eq!(named_wave("saw", 0.5, 0.0), 1.0);
    assert_eq!(named_wave("square", 0.1, 0.4), 1.0);
    assert_eq!(named_wave("pulse", 0.1, 0.4), -1.0);
    assert!((named_wave("triangle", 0.5, 0.5) - 1.0).abs() < 1e-6);
    assert!((named_wave("sine", 0.5, 0.25) - 1.0).abs() < 1e-6);
    let noise = named_wave("noise", 0.5, 0.3);
    assert!((-1.0..=1.0).contains(&noise));
    // The supersaw is a ramp with the steps of its side saws.
    let cycle: Vec<f32> = (0..128)
        .map(|n| named_wave("supersaw", 0.5, n as f32 / 128.0))
        .collect();
    let steps = cycle.windows(2).filter(|w| w[1] - w[0] > 0.05).count();
    assert_eq!(steps, 6);
    assert!(cycle[0] > 0.5 && cycle[120] < -0.5);
    assert_eq!(filter_tap("High pass"), SvfTap::High);
    assert_eq!(filter_tap("Low pass 24"), SvfTap::Low);
    assert_eq!(lfo_shape("saw down"), LfoShape::SawDown);
    assert_eq!(common_words(&["Filter attack", "Filter decay"]), "Filter");
    assert_eq!(common_words(&["Op 1 rate 1", "Op 1 level 1"]), "Op 1");
    assert_eq!(common_words(&["Amp attack", "Volume"]), "");
    assert_eq!(common_words(&["Cutoff"]), "");
    assert_eq!(lfo_shape("Wobble"), LfoShape::Sine);
}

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
            .flat_map(|block| block_params_of(block, &infos, op))
            .any(|i| i == index)
    );
    assert_eq!(param_page(&ctx, track, layout, &infos, page, index), page);
}
