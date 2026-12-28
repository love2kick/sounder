use super::*;

/// Give a route of `source` with `color`.
fn route(source: &'static str, color: Color32) -> CardRoute {
    CardRoute {
        id: RouteId::Kit {
            owner: ModOwner::Track(sounder_engine::TrackId(1)),
            index: 0,
            source: Source::Lfo(0),
        },
        source: Cow::Borrowed(source),
        color,
        mark: 0,
        amount: 0.5,
        both_sides: true,
        bipolar: None,
        on: true,
        now: None,
    }
}

#[test]
fn the_tooltip_lists_the_routes() {
    let route = route("LFO 1", Color32::WHITE);
    let off = CardRoute {
        amount: -0.25,
        on: false,
        ..route.clone()
    };
    let one = CardRoute {
        both_sides: false,
        ..route.clone()
    };
    let text_at = |position: f32| format!("{:.0}", position * 100.0);
    assert_eq!(tooltip(&[], 0.4, &text_at), "");
    let text = tooltip(&[route, one, off], 0.4, &text_at);
    let lines = "LFO 1 +50 %: 0 to 90\nLFO 1 +50 %: 40 to 90\nLFO 1 -25 %: off\n";
    assert!(text.starts_with(lines), "{text}");
}

/// RP-10: sources with one color have different marks, one source has one mark.
#[test]
fn sources_of_one_color_have_different_marks() {
    let (white, red) = (Color32::WHITE, Color32::RED);
    let mut routes = [
        route("LFO 1", white),
        route("Env 1", red),
        route("LFO 5", red),
        route("LFO 1", white),
        route("LFO 1 (chain)", red),
        route("LFO 5", red),
    ];
    set_marks(&mut routes);
    assert_eq!(routes.map(|r| r.mark), [0, 0, 1, 0, 2, 1]);
    assert_eq!(chain_name("LFO 1".into(), true), "LFO 1 (chain)");
    assert_eq!(chain_name("LFO 1".into(), false), "LFO 1");
}

#[test]
fn a_mark_cuts_the_ring_into_parts_inside_its_range() {
    assert_eq!(ring_parts((0.25, 0.75), 0), [(0.25, 0.5)]);
    let counts = [1, 2].map(|mark| {
        let parts = ring_parts((0.25, 0.75), mark);
        assert_eq!(parts[0].0, 0.25);
        for (start, length) in &parts {
            assert!(*length > 0.0 && start + length <= 0.75 + 1e-6, "{parts:?}");
        }
        parts.len()
    });
    assert!(counts[0] > 1 && counts[1] > counts[0], "{counts:?}");
    assert_eq!(ring_parts((0.5, 0.5), 1).len(), 1, "a depth of 0");
}
