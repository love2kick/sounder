use super::*;

fn note(on: f32, off: Option<f32>) -> VoiceTime {
    VoiceTime { pitch: 60, on, off }
}

#[test]
fn a_voice_walks_through_the_envelope_segments() {
    let times = [0.1, 0.2, 0.5];
    assert_eq!(envelope_place(times, note(0.05, None)), Some((0, 0.5)));
    let (segment, part) = envelope_place(times, note(0.2, None)).unwrap();
    assert_eq!(segment, 1);
    assert!((part - 0.5).abs() < 1e-5);
    assert_eq!(envelope_place(times, note(5.0, None)), Some((2, 1.0)));
    assert_eq!(envelope_place(times, note(5.0, Some(0.25))), Some((3, 0.5)));
    // After the release the voice is silent: no dot.
    assert_eq!(envelope_place(times, note(5.0, Some(0.6))), None);
}

#[test]
fn the_newest_voice_gives_the_envelope_level() {
    let voices = Voices {
        notes: vec![note(5.0, Some(0.25)), note(0.05, None)],
        time: 0.0,
        playing: false,
        tempo: 120.0,
    };
    let level = voices.newest_level([0.1, 0.2, 0.5], 0.6).unwrap();
    assert!((level - 0.5).abs() < 1e-5);
    assert_eq!(voices.envelope_places([0.1, 0.2, 0.5]).len(), 2);
    // A free LFO has one dot while a note is held, a retriggered LFO one for each held note.
    assert_eq!(voices.lfo_phases(2.0, false).len(), 1);
    assert_eq!(voices.lfo_phases(2.0, true), vec![0.1]);
    let quiet = Voices {
        notes: Vec::new(),
        time: 0.0,
        playing: false,
        tempo: 120.0,
    };
    assert!(quiet.lfo_phases(2.0, false).is_empty());
    assert!(quiet.newest_level([0.1, 0.2, 0.5], 0.6).is_none());
}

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

#[test]
fn the_scope_finds_one_period_of_a_steady_wave() {
    let period = 100;
    let wave: Vec<f32> = (0..1_000)
        .map(|n| (std::f32::consts::TAU * (n as f32 + 0.5) / period as f32).sin())
        .collect();
    let found = one_period(&wave).unwrap();
    assert_eq!(found.len(), period);
    assert!(found[0] > 0.0 && found[found.len() - 1] < 0.0);
    let points = resample(found, 64);
    assert_eq!(points.len(), 64);
    assert!((points[0] - found[0]).abs() < 1e-6);
    // Noise with no steady period gives no period.
    let mut seed = 1u32;
    let noise: Vec<f32> = (0..1_000)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5
        })
        .collect();
    assert!(one_period(&noise).is_none());
}

/// M-5: the way to a knob opens its page, and selects its operator in FM6.
/// The page that shows the knob already stays.
#[test]
fn the_page_of_a_knob_opens_with_its_operator() {
    use super::super::{synth_hero, synth_layouts};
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
