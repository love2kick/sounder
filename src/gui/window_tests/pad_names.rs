//! Window tests of the names on the drum pads (phase 197): a long name stays in its pad.

use sounder_core::buffer::AudioBuffer;
use sounder_dsp::drums::PADS;
use sounder_test_dir::TestDir;

use super::space::step_window;
use super::*;

/// The files of the first pads: two names that are too long, and one that fits.
const NAMES: [&str; 3] = ["reverse_cymbal", "kick_808_long", "hat"];

type Window = Harness<'static, SounderApp>;

/// One text of a pad: the full text, the painted rectangle, and if it is cut.
type PadText = (String, Rect, bool);

/// Load a sample with each of the [`NAMES`] into the first pads of `track`.
fn load_names(harness: &mut Window, track: TrackId, dir: &TestDir) {
    let live = controller_mut(harness);
    for (pad, name) in NAMES.iter().enumerate() {
        let file = dir.join(format!("{name}.wav"));
        let buffer = AudioBuffer::new(48_000, vec![vec![0.1; 480]]);
        crate::audio_edit::write_wav(&file, &buffer).unwrap();
        live.load_sample(track, pad, file).unwrap();
    }
    assert!(live.wait_for_imports(WAIT_TIME));
    frames(harness, 3);
}

/// Give the rectangles of the pads that the window drew last.
fn pad_rects(harness: &Window, track: TrackId) -> Vec<Rect> {
    (0..PADS)
        .map(|pad| drums::pad_rect(&harness.ctx, track, pad).expect("the pads show"))
        .collect()
}

/// Give the texts that start in `pad`, with their full size: a clip of the painter hides
/// no part of them.
fn pad_texts(harness: &Window, pad: Rect) -> Vec<PadText> {
    let shapes = harness.output().shapes.iter();
    shapes
        .filter_map(|clipped| match &clipped.shape {
            egui::epaint::Shape::Text(text) if pad.contains(text.pos) => Some((
                text.galley.text().to_owned(),
                text.visual_bounding_rect(),
                text.galley.elided,
            )),
            _ => None,
        })
        .collect()
}

/// Check the pads of `track`: the names stay in them, and the long ones are cut.
fn check_names(harness: &Window, track: TrackId, what: &str) {
    for (pad, name) in NAMES.iter().enumerate() {
        let rect = drums::pad_rect(&harness.ctx, track, pad).unwrap();
        let texts = pad_texts(harness, rect);
        let (_, _, cut) = (texts.iter())
            .find(|(text, ..)| text == name)
            .unwrap_or_else(|| panic!("{what}: {name} is not on its pad: {texts:?}"));
        assert_eq!(*cut, name.len() > 3, "{what}: {texts:?}");
        for (text, place, _) in &texts {
            assert!(
                rect.contains_rect(*place),
                "{what}: {text}: {place:?} in {rect:?}"
            );
        }
        // The two lines have their own place.
        let at = |text: &str| texts.iter().find(|t| t.0.starts_with(text)).unwrap().1;
        assert!(at(name).top() >= at(&(pad + 1).to_string()).bottom() - 1.0);
    }
}

/// Point at `at` and wait for a hint with `part`.
fn wait_hint(harness: &mut Window, at: Pos2, part: &str) {
    harness.input_mut().events.push(Event::PointerMoved(at));
    wait_for(harness, part, |h| {
        let texts = texts_in(h, h.ctx.content_rect());
        texts.iter().any(|(text, _)| text.contains(part))
    });
}

/// A drum machine with the default sounds in the device panel.
fn panel(zoom: f32, larger: bool) -> (Window, TrackId) {
    use crate::controller::{InstrumentChoice, NewTrack};
    let mut harness = window_with(|s| {
        s.zoom = zoom;
        s.larger_text = larger;
    });
    let drums = InstrumentChoice::Builtin(InstrumentKind::Drums);
    let track = controller_mut(&mut harness)
        .add_track(NewTrack::Midi(Some(drums)), None)
        .unwrap();
    let channel = sounder_engine::ChannelTarget::Track(track);
    harness.state_mut().devices.show_channel(channel);
    frames(&mut harness, 4);
    (harness, track)
}

/// LS-32: a long name ends with "…" in its pad, at each text and interface size. The hint
/// has all of it, and no pad moves. The name follows "Larger text".
#[test]
fn a_long_name_stays_in_its_pad() {
    for zoom in [1.0, 1.25] {
        let heights = [false, true].map(|larger| {
            let what = format!("{zoom} {larger}");
            let dir = TestDir::new("pad-names");
            let (mut harness, track) = panel(zoom, larger);
            let before = pad_rects(&harness, track);
            load_names(&mut harness, track, &dir);
            assert_eq!(pad_rects(&harness, track), before, "{what}: no pad moves");
            check_names(&harness, track, &what);

            // The marks "M" and "S" keep their place, and the first line ends before them.
            let live = controller_mut(&mut harness);
            live.set_pad_mute(track, 0, true).unwrap();
            live.set_pad_solo(track, 0, true).unwrap();
            frames(&mut harness, 2);
            check_names(&harness, track, &what);
            let texts = pad_texts(&harness, before[0]);
            let at = |start: &str| texts.iter().find(|t| t.0.starts_with(start)).unwrap().1;
            assert!(at("1 ·").right() <= at("M").left(), "{what}: {texts:?}");

            wait_hint(&mut harness, before[0].center(), ": reverse_cymbal. ");
            at("reverse_cymbal").height()
        });
        assert!(heights[1] > heights[0], "{zoom}: {heights:?}");
    }
}

/// LS-32: the same for the small pads next to the steps. The hint of a row has the full
/// name, and the piano roll cuts the name at the end of its key.
#[test]
fn a_long_name_stays_in_the_small_pads_and_the_keys() {
    for (zoom, larger) in [(1.0, false), (1.0, true), (1.25, false), (1.25, true)] {
        let what = format!("{zoom} {larger}");
        let dir = TestDir::new("small-pads");
        let (mut harness, _, track) = step_window();
        harness.state_mut().update_settings(|s| {
            s.zoom = zoom;
            s.larger_text = larger;
        });
        frames(&mut harness, 4);
        let before = pad_rects(&harness, track);
        load_names(&mut harness, track, &dir);
        assert_eq!(pad_rects(&harness, track), before, "{what}: no pad moves");
        check_names(&harness, track, &what);

        let row = rects_of(&harness, "1 reverse_cymbal")[0];
        wait_hint(
            &mut harness,
            row.center(),
            "1 reverse_cymbal. Click to play",
        );

        click_exact(&mut harness, "Piano roll");
        frames(&mut harness, 3);
        let keys = texts_in(&harness, harness.ctx.content_rect()).into_iter();
        let keys: Vec<_> = keys.filter(|(t, _)| t == "1 reverse_cymbal").collect();
        assert_eq!(keys.len(), 1, "{what}: {keys:?}");
        let cut = pad_texts(&harness, keys[0].1.expand(6.0));
        assert!(cut.iter().any(|t| t.0 == keys[0].0 && t.2), "{cut:?}");
    }
}
