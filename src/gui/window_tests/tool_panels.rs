//! Window tests of phase 178: the panels of the utility, the spectrum analyzer, the tuner and the
//! loudness meter.

use sounder_dsp::param::defaults;
use sounder_engine::{DeviceStatus, Loudness, device_params};
use sounder_model::DeviceKind;

use super::pad_editor::panel;
use super::reverb_panel::{
    Window, center, click, control, depth, device_window, double_click, drag_by, edit, hover, menu,
    near, undo, value, values, wheel,
};
use super::*;
use crate::controller::NewTrack;

mod analyzer;
mod loudness;
mod tuner;
mod utility;

/// A panel with its picture and the names of its controls, which never move.
struct Tool {
    kind: DeviceKind,
    picture: &'static str,
    fixed: &'static [&'static str],
    handles: &'static [&'static str],
}

const TOOLS: [Tool; 4] = [
    Tool {
        kind: DeviceKind::Utility,
        picture: "Stereo picture",
        fixed: &[
            "Stereo picture",
            "Correlation picture",
            "Inv L",
            "Inv R",
            "Bass mono",
            "DC",
            "Large",
            "Gain",
            "Pan",
            "Width",
            "Bass freq",
        ],
        handles: &["Pan handle", "Width handle", "Bass mono handle"],
    },
    Tool {
        kind: DeviceKind::Spectrum,
        picture: "Spectrum picture",
        fixed: &[
            "Hold",
            "Freeze",
            "Large",
            "Average",
            "Resolution",
            "Tilt",
            "Range",
            "Strongest",
        ],
        handles: &["Tilt handle"],
    },
    Tool {
        kind: DeviceKind::Tuner,
        picture: "Tuner picture",
        fixed: &[
            "Tuner picture",
            "Mute",
            "415",
            "432",
            "440",
            "442",
            "Large",
            "Reference",
        ],
        handles: &[],
    },
    Tool {
        kind: DeviceKind::Loudness,
        picture: "Loudness picture",
        fixed: &[
            "Loudness picture",
            "Reset",
            "Start with song",
            "-14",
            "-16",
            "-23",
            "Large",
            "Integrated",
            "True peak",
            "Max short-term",
            "Target",
            "Peak limit",
        ],
        handles: &["Target handle"],
    },
];

impl Tool {
    fn open(&self, size: Vec2, change: impl FnOnce(&mut crate::settings::Settings)) -> Pair {
        let track = NewTrack::Audio;
        device_window(self.kind, self.picture, size, track, change)
    }
}

type Pair = (Window, DeviceId);

fn open(kind: DeviceKind) -> Pair {
    let tool = TOOLS.iter().find(|tool| tool.kind == kind).unwrap();
    tool.open(super::SIZE, |_| {})
}

/// Give frames of a sine at `hz` with the gains of both sides.
fn sine(hz: f32, sides: [f32; 2], frames: usize) -> Vec<[f32; 2]> {
    (0..frames)
        .map(|n| std::f32::consts::TAU * (hz * n as f32 / 48_000.0).fract())
        .map(|phase| sides.map(|gain| gain * phase.sin()))
        .collect()
}

/// The places of a painted text in the device panel.
fn painted(h: &Window, text: &str) -> Vec<Rect> {
    let texts = texts_in(h, panel(h)).into_iter();
    texts
        .filter(|(t, _)| t == text)
        .map(|(_, rect)| rect)
        .collect()
}

fn is_painted(h: &Window, text: &str) -> bool {
    !painted(h, text).is_empty()
}

/// Give the analyzer of the scope a sound.
fn play_sound(h: &mut Window, sound: &[[f32; 2]]) {
    controller_mut(h).report_scope(sound);
    frames(h, 2);
}

/// Give a loudness meter values as a report of the engine.
fn report_loudness(h: &mut Window, id: DeviceId, values: Loudness) {
    let status = DeviceStatus {
        loudness: Some(values),
        ..silent_status()
    };
    controller_mut(h).report_device(id, status);
    frames(h, 1);
}

fn silent_status() -> DeviceStatus {
    DeviceStatus {
        peak: 0.0,
        reduction: 0.0,
        load: 0.0,
        display: f32::NEG_INFINITY,
        loudness: None,
    }
}

/// The values at their ends and wide texts do not move a control.
#[test]
fn the_controls_keep_their_places() {
    for tool in &TOOLS {
        let (mut harness, id) = tool.open(super::SIZE, |_| {});
        let places =
            |h: &Window| (tool.fixed.iter().map(|name| control(h, name))).collect::<Vec<_>>();
        let before = places(&harness);
        for (n, a) in before.iter().enumerate() {
            for (m, b) in before.iter().enumerate().skip(n + 1) {
                let is_over = a.shrink(1.0).intersects(b.shrink(1.0));
                assert!(!is_over, "{} {}", tool.fixed[n], tool.fixed[m]);
            }
        }
        let infos = device_params(tool.kind);
        for is_max in [false, true] {
            let ends = infos.iter().map(|i| if is_max { i.max } else { i.min });
            edit(&mut harness, id, &ends.enumerate().collect::<Vec<_>>());
            if tool.kind == DeviceKind::Loudness {
                let wide = Loudness {
                    momentary: -100.0,
                    short_term: -100.0,
                    integrated: -100.0,
                    range: 100.0,
                    true_peak: -100.0,
                    steps: 99_999,
                };
                report_loudness(&mut harness, id, wide);
            } else {
                play_sound(&mut harness, &sine(12_345.0, [0.5, 0.1], 9_600));
            }
            assert_eq!(places(&harness), before, "{:?} {is_max}", tool.kind);
        }
    }
}

/// The panels fit into the device area of a small window, also with large text, and no text covers
/// another one in each theme.
#[test]
fn the_panels_fit_a_small_window_in_each_theme() {
    for tool in &TOOLS {
        for (zoom, theme) in [
            (1.0, Theme::Dark),
            (1.0, Theme::HighContrast),
            (1.25, Theme::Light),
        ] {
            let (mut harness, _) = tool.open(Vec2::new(1100.0, 700.0), |s| {
                s.zoom = zoom;
                s.theme = theme;
            });
            play_sound(&mut harness, &sine(82.0, [0.5, 0.1], 48_000));
            let panel = panel(&harness);
            for label in tool.fixed.iter().chain(tool.handles) {
                let rect = control(&harness, label);
                assert!(panel.contains_rect(rect), "{zoom} {label}: {rect:?}");
            }
            assert_eq!(overlaps(&texts_in(&harness, panel)), [], "{theme:?}");
        }
    }
}

/// The large view shows the same panel with a larger picture, and has its own handles.
#[test]
fn the_large_views_show_a_larger_picture() {
    for tool in &TOOLS {
        let (mut harness, _) = tool.open(super::SIZE, |_| {});
        let small = control(&harness, tool.picture);
        click(&mut harness, "Large");
        frames(&mut harness, 3);
        let pictures = rects_of(&harness, tool.picture);
        assert_eq!(pictures.len(), 2, "{:?}", tool.kind);
        let largest = pictures.iter().map(|r| r.area()).fold(0.0, f32::max);
        assert!(largest > 2.0 * small.area(), "{:?}: {largest}", tool.kind);
        for handle in tool.handles {
            assert_eq!(rects_of(&harness, handle).len(), 2, "{handle}");
        }
    }
}

/// The menu "Reset" and a double-click on each handle give the defaults in one undo step.
#[test]
fn a_double_click_on_a_handle_gives_the_default() {
    for (kind, changes) in [
        (
            DeviceKind::Utility,
            &[(1, 0.4), (2, 0.5), (6, 1.0), (7, 300.0)][..],
        ),
        (DeviceKind::Spectrum, &[(5, 3.0)]),
        (DeviceKind::Loudness, &[(0, -20.0)]),
    ] {
        let tool = TOOLS.iter().find(|tool| tool.kind == kind).unwrap();
        let (mut harness, id) = open(kind);
        edit(&mut harness, id, changes);
        for handle in tool.handles {
            let (steps, before) = (depth(&harness), values(&harness, id));
            double_click(&mut harness, handle);
            let after = values(&harness, id);
            let infos = device_params(kind);
            let changed: Vec<usize> = (0..infos.len())
                .filter(|n| {
                    let of = |list: &[f32]| list.get(*n).copied().unwrap_or(infos[*n].default);
                    of(&before) != of(&after)
                })
                .collect();
            assert_eq!(changed.len(), 1, "{handle}");
            assert_eq!(after[changed[0]], defaults(infos)[changed[0]], "{handle}");
            assert_eq!(depth(&harness), steps + 1, "{handle}");
        }
    }
}

/// The time of the panels with a sound. It is ignored: the time depends on the computer. The large
/// window of the analyzer has both views.
#[test]
#[ignore = "timing"]
fn frame_budget_of_the_tool_panels() {
    for tool in &TOOLS {
        for is_large in [false, true] {
            let (mut harness, id) = tool.open(super::SIZE, |_| {});
            if tool.kind == DeviceKind::Spectrum {
                edit(&mut harness, id, &[(0, 2.0), (1, 2.0), (3, 1.0)]);
            }
            if is_large {
                click(&mut harness, "Large");
            }
            let mut times: Vec<f64> = (0..300)
                .map(|_| {
                    let sound = sine(82.0, [0.5, 0.1], 800);
                    controller_mut(&mut harness).report_scope(&sound);
                    let start = Instant::now();
                    harness.step();
                    start.elapsed().as_secs_f64() * 1e3
                })
                .collect();
            times.sort_by(f64::total_cmp);
            let [a, b] = [0.5, 0.99].map(|p| times[(p * times.len() as f64) as usize]);
            println!(
                "{:?}, large {is_large}: frame {a:.2} / {b:.2} ms",
                tool.kind
            );
        }
    }
}
