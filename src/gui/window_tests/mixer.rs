//! Window tests of the mixer (phase 143): the selection of a channel, the
//! effects, the sends, the peaks and the keys of a strip, the groups, the
//! routing rows and the mixer of a new project.

use sounder_engine::{ChannelParam, ReturnId};
use sounder_model::{AutomationTarget, DeviceKind};

use super::*;
use crate::controller::{DeviceChoice, InstrumentChoice, NewTrack};
use crate::gui::theme::Palette;

pub(super) type Window = Harness<'static, SounderApp>;

/// The names of the menu of a track strip.
const TRACK_MENU: [&str; 14] = [
    "Add instrument…",
    "Add audio track",
    "Duplicate track",
    "Rename…",
    "Save track as preset…",
    "Color",
    "Routing",
    "Show instrument",
    "Freeze to audio",
    "Bounce to new track",
    "Freeze all MIDI tracks",
    "Open the devices as a tab",
    "Ask the agent",
    "Delete the track",
];

/// Make a mixer with the tracks Kick and Snare (with an EQ and a saturator)
/// in the group Drums, the track Lead, and the return tracks Reverb and Delay.
/// Give the IDs of Kick, Snare, Lead and Drums, and of the return tracks.
pub(super) fn small_mixer() -> (Window, [TrackId; 4], [ReturnId; 2]) {
    let mut live = offline_controller();
    live.stop_autosave();
    let synth = || NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth2)));
    let ids: Vec<TrackId> = ["Kick", "Snare", "Lead"]
        .into_iter()
        .map(|name| {
            let id = live.add_track(synth(), None).unwrap();
            live.rename_track(id, name).unwrap();
            id
        })
        .collect();
    let group = live.group_tracks(&ids[..1]).unwrap();
    live.rename_track(group, "Drums").unwrap();
    live.set_track_output(ids[1], Some(group)).unwrap();
    for kind in [DeviceKind::Eq, DeviceKind::Saturator] {
        let target = ChannelTarget::Track(ids[1]);
        let choice = DeviceChoice::Builtin(kind);
        live.insert_device(target, None, &choice).unwrap();
    }
    let returns = [live.add_return("Reverb"), live.add_return("Delay")];
    let mut saved = crate::settings::Settings::default();
    whats_new_title().clone_into(&mut saved.whats_new_seen);
    let mut harness = open_window(live, saved, View::Mixer);
    harness.set_size(Vec2::new(1400.0, 860.0));
    frames(&mut harness, 4);
    (harness, [ids[0], ids[1], ids[2], group], returns)
}

/// The rectangle of the name in the strip of `target`.
pub(super) fn name_rect(harness: &Window, target: ChannelTarget) -> Rect {
    let project = controller(harness).project();
    let name = match target {
        ChannelTarget::Track(id) => format!("{id} {}", project.track(id).unwrap().name),
        ChannelTarget::Return(id) => format!("{id} {}", project.return_track(id).unwrap().name),
        ChannelTarget::Master => "Master".to_owned(),
    };
    let view = harness.state().layout_rects.0;
    *rects_of(harness, &name)
        .iter()
        .find(|rect| view.contains_rect(**rect))
        .unwrap_or_else(|| panic!("no strip {name}"))
}

/// The control `label` in the strip of `target`.
pub(super) fn control(harness: &Window, target: ChannelTarget, label: &str) -> Rect {
    let name = name_rect(harness, target);
    let column = name.x_range().expand(16.0);
    *rects_of(harness, label)
        .iter()
        .find(|rect| rect.top() > name.top() && column.contains(rect.center().x))
        .unwrap_or_else(|| panic!("no {label} in the strip"))
}

/// Tell if the strip of `target` has a control `label`.
fn has_control(harness: &Window, target: ChannelTarget, label: &str) -> bool {
    let column = name_rect(harness, target).x_range().expand(16.0);
    let view = harness.state().layout_rects.0;
    let place = Rect::from_x_y_ranges(column, view.y_range());
    rects_of(harness, label)
        .iter()
        .any(|rect| place.contains(rect.center()))
}

fn volume_db(harness: &Window, target: ChannelTarget) -> f32 {
    let channel = controller(harness).project().channel(target).unwrap();
    sounder_ui::level::gain_to_fader(channel.volume)
}

/// X3: a click on the name and on a free place selects each kind of channel,
/// the device panel shows it, and no text is marked. A return track and the
/// master leave the keys on their track, and Delete removes no track.
#[test]
fn a_click_selects_each_kind_of_channel() {
    let (mut harness, [kick, snare, _, group], [reverb, _]) = small_mixer();
    let targets = [
        ChannelTarget::Track(snare),
        ChannelTarget::Track(group),
        ChannelTarget::Return(reverb),
        ChannelTarget::Master,
    ];
    let keys = |h: &Window| controller(h).keys_track();
    let at = name_rect(&harness, ChannelTarget::Track(kick)).center();
    click_at(&mut harness, at, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(keys(&harness), Some(kick));
    let tracks = controller(&harness).project().tracks().len();
    for target in targets {
        for free in [false, true] {
            let first = ChannelTarget::Track(kick);
            let at = name_rect(&harness, first).center();
            click_at(&mut harness, at, Modifiers::NONE);
            frames(&mut harness, 2);
            assert_eq!(harness.state().selected_channel(), Some(first));
            let name = name_rect(&harness, target);
            // The free place at the left of the volume value, under the fader.
            let at = if free {
                let pan = control(&harness, target, "Pan");
                pan.left_top() - egui::vec2(0.0, 3.0)
            } else {
                name.center()
            };
            click_at(&mut harness, at, Modifiers::NONE);
            frames(&mut harness, 2);
            assert_eq!(
                harness.state().selected_channel(),
                Some(target),
                "free {free}"
            );
            assert_eq!(harness.state().devices.channel(), Some(target));
            let marked = harness
                .ctx
                .plugin::<egui::text_selection::LabelSelectionState>()
                .lock()
                .has_selection();
            assert!(!marked, "no text is marked");
        }
    }
    assert_eq!(harness.state().selected_track, None);
    assert_eq!(keys(&harness), Some(kick), "an own track keeps the keys");
    for target in [ChannelTarget::Master, ChannelTarget::Return(reverb)] {
        let at = name_rect(&harness, target).center();
        click_at(&mut harness, at, Modifiers::NONE);
        frames(&mut harness, 2);
        for (key, modifiers) in [(Key::Delete, Modifiers::NONE), (Key::D, Modifiers::COMMAND)] {
            press_key(&mut harness, key, modifiers);
            frames(&mut harness, 2);
        }
        let project = controller(&harness).project();
        assert_eq!(project.tracks().len(), tracks);
        assert_eq!(project.returns().len(), 2);
    }
    let at = name_rect(&harness, ChannelTarget::Track(snare)).center();
    click_at(&mut harness, at, Modifiers::NONE);
    frames(&mut harness, 2);
    press_key(&mut harness, Key::Delete, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(controller(&harness).project().track(snare).is_none());
}

/// X3: a click on a control changes its value and does not select. A
/// double-click on a free place opens the devices.
#[test]
fn a_click_on_a_control_does_one_thing() {
    let (mut harness, [kick, snare, ..], _) = small_mixer();
    let (first, second) = (ChannelTarget::Track(kick), ChannelTarget::Track(snare));
    let at = name_rect(&harness, first).center();
    click_at(&mut harness, at, Modifiers::NONE);
    frames(&mut harness, 2);
    harness.state_mut().set_detail_hidden(true);
    frames(&mut harness, 3);
    let column = name_rect(&harness, second).x_range().expand(16.0);
    let fader = controls(&harness)
        .into_iter()
        .find(|(_, role, rect)| {
            *role == egui::Role::Slider && rect.height() > 100.0 && column.contains(rect.center().x)
        })
        .expect("the fader")
        .2;
    click_at(&mut harness, fader.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(volume_db(&harness, second) < -10.0, "the fader moved");
    for label in ["M", "Pan", "Saturator on or off"] {
        let at = control(&harness, second, label).center();
        click_at(&mut harness, at, Modifiers::NONE);
        frames(&mut harness, 2);
    }
    assert_eq!(harness.state().selected_channel(), Some(first));
    let model = controller(&harness).project().track(snare).unwrap();
    assert!(model.channel.mute && model.devices[1].bypass);
    assert_eq!(model.channel.pan, 0.0, "a click does not move the pan");
    // The double-click on the fader sets 0 dB, the right-click opens the learn menu.
    space::double_click(&mut harness, fader.center());
    frames(&mut harness, 2);
    assert_eq!(volume_db(&harness, second), 0.0);
    let right = |at| ui_driver::click_events(at, PointerButton::Secondary, Modifiers::NONE, 1);
    play(&mut harness, right(fader.center()));
    frames(&mut harness, 2);
    assert!(shows_text(&harness, "MIDI learn"));
    assert_eq!(rects_of(&harness, "Add automation").len(), 1);
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(harness.state().detail_state().hidden);
    let free = control(&harness, second, "Pan").left_top() - egui::vec2(0.0, 3.0);
    space::double_click(&mut harness, free);
    frames(&mut harness, 3);
    assert!(!harness.state().detail_state().hidden);
    assert_eq!(harness.state().selected_channel(), Some(second));
}

/// X4: a click on the name of an effect opens it, also in the list of a low
/// mixer area. The return tracks and the master show their effects too.
#[test]
fn the_effects_of_all_strips_open_with_a_click() {
    let (mut harness, [_, snare, ..], [reverb, _]) = small_mixer();
    let mut devices = Vec::new();
    for target in [ChannelTarget::Return(reverb), ChannelTarget::Master] {
        let choice = DeviceChoice::Builtin(DeviceKind::Limiter);
        let live = controller_mut(&mut harness);
        devices.push((
            target,
            live.insert_device(target, None, &choice).unwrap(),
            "Limiter",
        ));
    }
    let track = ChannelTarget::Track(snare);
    let eq = controller(&harness).project().track(snare).unwrap().devices[0].id;
    devices.push((track, eq, "EQ"));
    harness.state_mut().set_detail_hidden(true);
    frames(&mut harness, 3);
    for (target, device, name) in devices {
        let at = control(&harness, target, name).center();
        click_at(&mut harness, at, Modifiers::NONE);
        frames(&mut harness, 3);
        assert_eq!(
            harness.state().devices.selected_device(),
            Some((target, device))
        );
        assert_eq!(harness.state().selected_channel(), Some(target));
        harness.state_mut().set_detail_hidden(true);
        frames(&mut harness, 3);
    }
    // A low area has one line for the effects.
    harness.set_size(Vec2::new(1400.0, 560.0));
    frames(&mut harness, 4);
    assert!(!has_control(&harness, track, "Saturator"));
    let at = control(&harness, track, "2 effects").center();
    click_at(&mut harness, at, Modifiers::NONE);
    frames(&mut harness, 3);
    click_exact(&mut harness, "Saturator on or off");
    frames(&mut harness, 2);
    let model = |h: &Window| controller(h).project().track(snare).unwrap().devices[1].clone();
    assert!(model(&harness).bypass);
    let row = rects_of(&harness, "Saturator on or off")[0].center();
    let name = nearest_rect(&harness, "Saturator", row);
    click_at(&mut harness, name.center(), Modifiers::NONE);
    frames(&mut harness, 3);
    let device = model(&harness).id;
    assert_eq!(
        harness.state().devices.selected_device(),
        Some((track, device))
    );
}

/// X6: a send bar changes with a drag, a double-click turns it off, and its
/// menu has pre-fader and MIDI learn. The return track names its sources.
#[test]
fn a_send_bar_drags_and_its_menu_has_pre_fader_and_learn() {
    let (mut harness, [_, snare, ..], [reverb, delay]) = small_mixer();
    let target = ChannelTarget::Track(snare);
    let send = |h: &Window, ret: ReturnId| {
        let track = controller(h).project().track(snare).unwrap();
        track.sends.iter().find(|s| s.target == ret).copied()
    };
    let name = |h: &Window, id| {
        controller(h)
            .project()
            .return_track(id)
            .unwrap()
            .name
            .clone()
    };
    assert!(shows_text(&harness, "No track sends here"));
    let label = format!("Send to {}", name(&harness, reverb));
    let bar = control(&harness, target, &label);
    let steps = controller(&harness).history_depth();
    drag(
        &mut harness,
        bar.left_center() + egui::vec2(4.0, 0.0),
        bar.center() + egui::vec2(10.0, 0.0),
    );
    frames(&mut harness, 3);
    let level = send(&harness, reverb)
        .expect("the drag makes the send")
        .level;
    assert!(level > 0.01 && level < 1.0, "{level}");
    assert_eq!(send(&harness, delay), None, "the other send stays");
    assert_eq!(controller(&harness).history_depth(), steps + 1);
    assert!(shows_text(&harness, "from Snare"));

    let right = ui_driver::click_events(bar.center(), PointerButton::Secondary, Modifiers::NONE, 1);
    play(&mut harness, right.clone());
    frames(&mut harness, 2);
    assert_eq!(rects_of(&harness, "Add automation").len(), 1);
    click_exact(&mut harness, "Pre-fader");
    frames(&mut harness, 2);
    let pre = send(&harness, reverb).unwrap();
    assert!(pre.pre_fader && (pre.level - level).abs() < 1e-4);
    click_label(&mut harness, "MIDI learn");
    frames(&mut harness, 2);
    let learn = sounder_model::LearnTarget::Send(snare, reverb);
    assert_eq!(controller(&harness).learn_waiting(), Some(learn));
    controller_mut(&mut harness).cancel_learn();
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, 2);

    space::double_click(&mut harness, bar.center());
    frames(&mut harness, 2);
    let off = send(&harness, reverb).unwrap();
    assert_eq!(off.level, 0.0);
    assert!(off.pre_fader, "the switch stays");
}

/// X5: the held peak shows next to the volume. A click clears one channel, a
/// double-click all channels.
#[test]
fn the_held_peak_clears_with_a_click() {
    let (mut harness, [kick, snare, ..], _) = small_mixer();
    let (first, second) = (ChannelTarget::Track(kick), ChannelTarget::Track(snare));
    let load = |h: &mut Window| {
        let live = controller_mut(h);
        live.report_peak(first, [1.4125, 0.1]);
        live.report_peak(second, [0.1, 0.5]);
        frames(h, 2);
    };
    load(&mut harness);
    let loud = control(&harness, first, "Held peak 3.0");
    control(&harness, second, "Held peak -6.0");
    click_at(&mut harness, loud.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(control(&harness, first, "Held peak -inf"), loud);
    control(&harness, second, "Held peak -6.0");
    load(&mut harness);
    space::double_click(&mut harness, loud.center());
    frames(&mut harness, 2);
    control(&harness, first, "Held peak -inf");
    control(&harness, second, "Held peak -inf");
}

/// X8: Left and Right select the channel, Up and Down change its volume, and
/// many key presses are one undo step. The keys of another place stay there.
#[test]
fn the_arrow_keys_select_and_change_the_volume() {
    let (mut harness, [kick, snare, lead, group], [reverb, delay]) = small_mixer();
    let press = |h: &mut Window, key, modifiers| {
        press_key(h, key, modifiers);
        frames(h, 2);
    };
    let tracks = [group, kick, snare, lead].map(ChannelTarget::Track);
    let buses = [reverb, delay].map(ChannelTarget::Return);
    let order: Vec<ChannelTarget> = (tracks.into_iter().chain(buses))
        .chain([ChannelTarget::Master])
        .collect();
    // The keys start at the channel with the frame: the one of the device panel.
    assert_eq!(harness.state().selected_channel(), None);
    for _ in 0..3 {
        press(&mut harness, Key::ArrowLeft, Modifiers::NONE);
    }
    assert_eq!(harness.state().selected_channel(), Some(order[0]));
    for target in &order[1..] {
        press(&mut harness, Key::ArrowRight, Modifiers::NONE);
        assert_eq!(harness.state().selected_channel(), Some(*target));
    }
    press(&mut harness, Key::ArrowRight, Modifiers::NONE);
    assert_eq!(
        harness.state().selected_channel(),
        Some(ChannelTarget::Master)
    );
    press(&mut harness, Key::ArrowLeft, Modifiers::NONE);
    let target = ChannelTarget::Return(delay);
    assert_eq!(harness.state().selected_channel(), Some(target));

    let steps = controller(&harness).history_depth();
    let before = volume_db(&harness, target);
    for _ in 0..3 {
        press(&mut harness, Key::ArrowDown, Modifiers::NONE);
    }
    press(&mut harness, Key::ArrowUp, Modifiers::SHIFT);
    assert!((volume_db(&harness, target) - before + 2.9).abs() < 0.01);
    assert_eq!(controller(&harness).history_depth(), steps + 1);

    // The device panel has the edit keys after a click on an effect.
    let at = control(&harness, ChannelTarget::Track(snare), "EQ").center();
    click_at(&mut harness, at, Modifiers::NONE);
    frames(&mut harness, 3);
    let now = harness.state().selected_channel();
    let volume = volume_db(&harness, ChannelTarget::Track(snare));
    press(&mut harness, Key::ArrowRight, Modifiers::NONE);
    press(&mut harness, Key::ArrowDown, Modifiers::NONE);
    assert_eq!(harness.state().selected_channel(), now);
    assert_eq!(volume_db(&harness, ChannelTarget::Track(snare)), volume);
    // The other views get no keys of the mixer.
    harness.state_mut().devices.deselect();
    harness.state_mut().view = View::Session;
    frames(&mut harness, 2);
    press(&mut harness, Key::ArrowDown, Modifiers::NONE);
    assert_eq!(volume_db(&harness, ChannelTarget::Track(snare)), volume);
}

/// X8: a key brings the strip of its channel into the view.
#[test]
fn the_arrow_keys_scroll_to_the_channel() {
    let mut harness = space::jcore_mixer(Vec2::new(1200.0, 860.0));
    let view = harness.state().layout_rects.0;
    for _ in 0..18 {
        press_key(&mut harness, Key::ArrowRight, Modifiers::NONE);
        frames(&mut harness, 2);
    }
    frames(&mut harness, 30);
    let last = controller(&harness).project().tracks().last().unwrap().id;
    let target = ChannelTarget::Track(last);
    assert_eq!(harness.state().selected_channel(), Some(target));
    let tracks = view.with_max_x(name_rect(&harness, ChannelTarget::Master).left() - 140.0);
    assert!(tracks.contains(name_rect(&harness, target).center()));
}

/// X7: the band of a group has its name and folds it. The bus has no arm
/// button, and a click on the band selects it.
#[test]
fn the_band_of_a_group_selects_and_folds() {
    let (mut harness, [kick, _, lead, group], _) = small_mixer();
    let bus = ChannelTarget::Track(group);
    assert!(has_control(&harness, bus, "Group"));
    assert!(!has_control(&harness, bus, "●"));
    assert!(has_control(&harness, ChannelTarget::Track(kick), "●"));
    let view = harness.state().layout_rects.0;
    let band = texts_in(&harness, view)
        .into_iter()
        .find(|(text, _)| text == "Drums")
        .expect("the band")
        .1;
    assert!(band.bottom() < name_rect(&harness, bus).top());
    click_at(&mut harness, band.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(harness.state().selected_channel(), Some(bus));
    // Two points in the group, eight to the next track.
    let left = |h: &Window, id| name_rect(h, ChannelTarget::Track(id)).left();
    let inside = left(&harness, kick) - left(&harness, group);
    let outside = left(&harness, lead) - left(&harness, kick);
    assert!((outside - 2.0 * inside - 6.0).abs() < 0.5);
    click_exact(&mut harness, "▾");
    frames(&mut harness, 2);
    assert!(controller(&harness).project().is_hidden(kick));
    assert!(rects_of(&harness, &format!("{kick} Kick")).is_empty());
    click_exact(&mut harness, "▸");
    frames(&mut harness, 2);
    assert!(!controller(&harness).project().is_hidden(kick));
}

/// X2: "Routing" shows the routing of all strips. While it is closed, a mark
/// at the strip names each setting that is not the default, and opens it.
#[test]
fn a_changed_routing_has_a_mark_while_the_rows_are_closed() {
    let (mut harness, [kick, snare, lead, _], _) = small_mixer();
    let mark = "Routing is changed";
    assert!(
        rects_of(&harness, mark).is_empty(),
        "the group has its band"
    );
    let live = controller_mut(&mut harness);
    live.set_track_delay(snare, 12.0).unwrap();
    live.set_crossfade(lead, sounder_model::Crossfade::A)
        .unwrap();
    frames(&mut harness, 2);
    let place = |id| ChannelTarget::Track(id);
    assert!(has_control(&harness, place(snare), mark));
    assert!(has_control(&harness, place(lead), mark));
    assert!(!has_control(&harness, place(kick), mark));
    let faders = |h: &Window| rects_of(h, "Pan").len();
    let count = faders(&harness);
    let at = control(&harness, place(snare), mark).center();
    click_at(&mut harness, at, Modifiers::NONE);
    frames(&mut harness, 3);
    assert!(harness.state().settings.saved().mixer_routing);
    assert_eq!(faders(&harness), count);
    assert!(rects_of(&harness, mark).is_empty());
    // The rows work: the monitor, the side and the output.
    for label in ["Off", "B"] {
        let at = control(&harness, place(kick), label).center();
        click_at(&mut harness, at, Modifiers::NONE);
        frames(&mut harness, 2);
    }
    let at = control(&harness, place(kick), "→ Drums").center();
    click_at(&mut harness, at, Modifiers::NONE);
    frames(&mut harness, 2);
    let item = nearest_rect(&harness, "Master", at);
    click_at(&mut harness, item.center(), Modifiers::NONE);
    frames(&mut harness, 3);
    let model = controller(&harness).project().track(kick).unwrap();
    assert_eq!(model.monitor, sounder_model::Monitor::Off);
    assert_eq!(model.routing.crossfade, sounder_model::Crossfade::B);
    assert_eq!(model.routing.output, None);
    let view = harness.state().layout_rects.0;
    assert_eq!(overlaps(&texts_in(&harness, view)), []);
    click_exact(&mut harness, "Routing");
    frames(&mut harness, 2);
    assert!(!harness.state().settings.saved().mixer_routing);
}

/// X9: a project without tracks has two buttons, and a project with few
/// tracks has "+ Track" after the last strip.
#[test]
fn an_empty_mixer_adds_the_first_tracks() {
    let mut live = offline_controller();
    live.stop_autosave();
    let mut saved = crate::settings::Settings::default();
    whats_new_title().clone_into(&mut saved.whats_new_seen);
    let mut harness = open_window(live, saved, View::Mixer);
    assert!(rects_of(&harness, "+ Track").is_empty());
    click_exact(&mut harness, "+ MIDI track");
    frames(&mut harness, 3);
    assert!(controller(&harness).project().tracks()[0].is_midi());
    assert!(rects_of(&harness, "+ MIDI track").is_empty());
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    frames(&mut harness, 3);
    click_exact(&mut harness, "+ Audio track");
    frames(&mut harness, 3);
    assert!(!controller(&harness).project().tracks()[0].is_midi());
    click_exact(&mut harness, "+ Track");
    frames(&mut harness, 2);
    click_label(&mut harness, "Add audio track");
    frames(&mut harness, 3);
    assert_eq!(controller(&harness).project().tracks().len(), 2);
    let view = harness.state().layout_rects.0;
    for theme in [Theme::Light, Theme::HighContrast, Theme::Dark] {
        settings::apply_theme(&harness.ctx, theme);
        for zoom in [1.0, 1.25] {
            harness.ctx.set_zoom_factor(zoom);
            frames(&mut harness, 4);
            assert_eq!(overlaps(&texts_in(&harness, view)), [], "{theme:?} {zoom}");
        }
    }
}

/// X6: "+" over the return tracks adds one, and a return track without an
/// effect has a button for it.
#[test]
fn the_return_area_adds_a_return_track_and_an_effect() {
    let (mut harness, _, [reverb, _]) = small_mixer();
    let view = harness.state().layout_rects.0;
    let title = texts_in(&harness, view)
        .into_iter()
        .find(|(text, _)| text.starts_with("Shared effects"))
        .expect("the title")
        .1;
    let plus = nearest_rect(&harness, "+", title.right_center());
    click_at(&mut harness, plus.center(), Modifiers::NONE);
    frames(&mut harness, 3);
    assert_eq!(controller(&harness).project().returns().len(), 3);
    let at = control(&harness, ChannelTarget::Return(reverb), "+ Effect").center();
    click_at(&mut harness, at, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(shows_text(&harness, "EQ"));
}

/// The menus of the old strips are still there: each entry of the track menu,
/// of the menus of a return track and of the master, and of the free area.
#[test]
fn each_menu_entry_of_the_strips_is_there() {
    let (mut harness, [_, snare, _, group], [reverb, _]) = small_mixer();
    let open = |h: &mut Window, at: Pos2| {
        press_key(h, Key::Escape, Modifiers::NONE);
        frames(h, 2);
        play(
            h,
            ui_driver::click_events(at, PointerButton::Secondary, Modifiers::NONE, 1),
        );
        frames(h, 2);
    };
    let check = |h: &Window, entries: &[&str]| {
        for entry in entries {
            assert!(shows_text(h, entry), "no entry {entry}");
        }
    };
    let track = ChannelTarget::Track(snare);
    // The name and the grip open one menu, the instrument has its own.
    let name = name_rect(&harness, track);
    let instrument = control(&harness, track, "Synth").center();
    let grip = name.left_center() - egui::vec2(6.0, 0.0);
    for at in [name.center(), grip] {
        open(&mut harness, at);
        check(&harness, &TRACK_MENU);
    }
    open(&mut harness, instrument);
    let items = [
        "Show instrument",
        "Replace instrument…",
        "Add another instrument…",
    ];
    check(&harness, &items);
    open(&mut harness, name.center());
    // "Routing" of the menu is under "Color". The tab bar has a button "Routing" too.
    let open_routing = |h: &mut Window| {
        let texts = texts_in(h, h.ctx.content_rect());
        let place = |name: &'static str| texts.iter().filter(move |(text, _)| text == name);
        let color = place("Color").next().expect("the menu").1;
        let below = |rect: &Rect| (1.0..40.0).contains(&(rect.top() - color.top()));
        let routing = place("Routing").find(|(_, rect)| below(rect)).unwrap().1;
        click_at(h, routing.center(), Modifiers::NONE);
        frames(h, 3);
    };
    open_routing(&mut harness);
    check(
        &harness,
        &["Group track", "Move to group", "Output", "Crossfader"],
    );
    let at = name_rect(&harness, ChannelTarget::Track(group)).center();
    open(&mut harness, at);
    open_routing(&mut harness);
    let group_items = [
        "Fold group",
        "Arm all MIDI tracks",
        "Disarm all MIDI tracks",
        "Ungroup",
    ];
    check(&harness, &group_items);
    let bus = [
        "Add effect",
        "Open the devices as a tab",
        "Add return track",
    ];
    let at = name_rect(&harness, ChannelTarget::Return(reverb)).center();
    open(&mut harness, at);
    check(&harness, &bus);
    check(&harness, &["Solo safe", "Delete the return track"]);
    let at = name_rect(&harness, ChannelTarget::Master).center();
    open(&mut harness, at);
    check(&harness, &bus);
    // The free place between the last track and the return tracks.
    let edge = name_rect(&harness, ChannelTarget::Return(reverb)).left();
    open(&mut harness, Pos2::new(edge - 60.0, 400.0));
    check(
        &harness,
        &["Add instrument…", "Add audio track", "Add return track"],
    );
    // Each learn target of a strip: the pan, M and S.
    for label in ["Pan", "M", "S"] {
        let at = control(&harness, track, label).center();
        open(&mut harness, at);
        check(&harness, &["MIDI learn"]);
    }
}

/// A jump from a modulator to a send scrolls to its strip and marks the bar.
#[test]
fn a_jump_to_a_send_shows_its_strip() {
    let mut harness = space::jcore_mixer(Vec2::new(1200.0, 860.0));
    let project = controller(&harness).project();
    let last = ChannelTarget::Track(project.tracks().last().unwrap().id);
    let send = AutomationTarget::Send(project.returns()[0].id);
    knob_link::go(&harness.ctx, last, send, egui::Color32::RED);
    frames(&mut harness, 30);
    let name = name_rect(&harness, last);
    assert!(harness.state().layout_rects.0.contains(name.center()));
}

/// X3: an old selection does not come back: Ctrl+Z of a new return track also
/// takes its selection away, and a new project selects nothing.
#[test]
fn a_removed_return_track_is_not_selected() {
    let (mut harness, _, [_, delay]) = small_mixer();
    let target = ChannelTarget::Return(delay);
    let at = name_rect(&harness, target).center();
    click_at(&mut harness, at, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(harness.state().selected_channel(), Some(target));
    controller_mut(&mut harness).remove_return(delay).unwrap();
    frames(&mut harness, 2);
    assert_eq!(harness.state().selected_channel(), None);
}

/// A drop on the grip moves the track, as in the old strip.
#[test]
fn the_grip_moves_a_track() {
    let (mut harness, [_, snare, lead, _], _) = small_mixer();
    let from = name_rect(&harness, ChannelTarget::Track(lead)).left_center();
    let to = name_rect(&harness, ChannelTarget::Track(snare)).left_center();
    drag(&mut harness, from - egui::vec2(6.0, 0.0), to);
    frames(&mut harness, 3);
    let index = |id| controller(&harness).project().track_index(id).unwrap();
    assert!(index(lead) < index(snare));
}

/// G-0: the fader has its own 0 dB marks at the place of the handle at 0 dB,
/// and the numbers of the scale stand at the other side of the meter.
#[test]
fn the_fader_and_the_meter_have_their_own_zero() {
    let (mut harness, [kick, ..], _) = small_mixer();
    let target = ChannelTarget::Track(kick);
    let column = name_rect(&harness, target).x_range().expand(16.0);
    let fader = |h: &Window| {
        controls(h)
            .into_iter()
            .find(|(_, role, rect)| {
                *role == egui::Role::Slider
                    && rect.height() > 100.0
                    && column.contains(rect.center().x)
            })
            .expect("the fader")
            .2
    };
    let rect = fader(&harness);
    // The short lines at the sides of the rail.
    let marks: Vec<f32> = harness
        .output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::LineSegment { points: [a, b], .. } => Some((*a, *b)),
            _ => None,
        })
        .filter(|(a, b)| {
            a.y == b.y && (3.0..5.0).contains(&(b.x - a.x)) && rect.contains(a.lerp(*b, 0.5))
        })
        .map(|(a, _)| a.y)
        .collect();
    assert_eq!(marks.len(), 2, "{marks:?}");
    // A click at the marks gives about 0 dB.
    click_at(
        &mut harness,
        Pos2::new(rect.center().x, marks[0]),
        Modifiers::NONE,
    );
    frames(&mut harness, 2);
    let volume = volume_db(&harness, target);
    assert!(volume.abs() < 0.3, "{volume}");
    for number in ["0", "-6", "-12", "-24", "-48"] {
        let view = harness.state().layout_rects.0;
        let found = texts_in(&harness, view).into_iter().any(|(text, place)| {
            text == number
                && column.contains(place.center().x)
                && place.left() > rect.right() + 20.0
                && rect.y_range().contains(place.center().y)
        });
        assert!(found, "{number} is at the right of the meter");
    }
}

/// G-0: after a project opens, the strip of the channel in the device panel has
/// the frame, and a channel from the menu of the panel moves it.
#[test]
fn the_strip_of_the_shown_channel_has_the_frame() {
    let mut harness = space::jcore_mixer(Vec2::new(1400.0, 860.0));
    let framed = |h: &Window| -> Vec<Rect> {
        let white = Palette::of(&h.ctx.global_style().visuals).selected;
        let shapes = h.output().shapes.iter();
        shapes
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect)
                    if rect.stroke.color == white
                        && rect.stroke.width == 2.0
                        && rect.rect.height() > 120.0 =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .collect()
    };
    let shown = |h: &Window| h.state().devices.shown_channel(controller(h));
    assert_eq!(harness.state().selected_channel(), None);
    let name = name_rect(&harness, shown(&harness));
    let frames_now = framed(&harness);
    assert_eq!(frames_now.len(), 1);
    assert!(frames_now[0].contains(name.center()));

    harness.state_mut().set_detail_hidden(false);
    frames(&mut harness, 3);
    let combo = controls(&harness)
        .into_iter()
        .filter(|(_, role, _)| *role == egui::Role::ComboBox)
        .map(|(_, _, rect)| rect)
        .max_by(|a, b| a.top().total_cmp(&b.top()))
        .expect("the channel menu");
    click_at(&mut harness, combo.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    let second = controller(&harness).project().tracks()[1].id;
    let label = format!(
        "{second} {}",
        controller(&harness).project().track(second).unwrap().name
    );
    let item = nearest_rect(&harness, &label, combo.center());
    click_at(&mut harness, item.center(), Modifiers::NONE);
    frames(&mut harness, 3);
    let second = ChannelTarget::Track(second);
    assert_eq!(harness.state().selected_channel(), Some(second));
    let name = name_rect(&harness, second);
    assert!(framed(&harness)[0].contains(name.center()));
}

/// G-0: a double-click and a right-click on the sliders of the Session mixer
/// row. The value box keeps its own click: it opens the text field.
#[test]
fn the_sliders_of_the_session_mixer_row_take_clicks() {
    let mut harness = short_panel_window();
    click_exact(&mut harness, "Mixer row");
    frames(&mut harness, 3);
    let track = controller(&harness).project().tracks()[0].id;
    let target = ChannelTarget::Track(track);
    let column = harness.state().session.slot_rect((track, 0)).unwrap();
    for param in [ChannelParam::Volume(0.25), ChannelParam::Pan(-0.5)] {
        controller_mut(&mut harness)
            .set_channel(target, param)
            .unwrap();
    }
    frames(&mut harness, 2);
    let area = harness.state().layout_rects.0;
    let mut sliders: Vec<Rect> = controls(&harness)
        .into_iter()
        .filter(|(_, role, rect)| {
            *role == egui::Role::Slider
                && area.contains(rect.center())
                && column.x_range().contains(rect.center().x)
        })
        .map(|(_, _, rect)| rect)
        .collect();
    sliders.sort_by(|a, b| a.top().total_cmp(&b.top()));
    let [volume, pan] = sliders[..] else {
        panic!("{sliders:?}")
    };
    let channel = |h: &Window| *controller(h).project().channel(target).unwrap();
    space::double_click(&mut harness, volume.left_center() + egui::vec2(12.0, 0.0));
    frames(&mut harness, 2);
    assert_eq!(channel(&harness).volume, 1.0, "0 dB, not silence");
    space::double_click(&mut harness, pan.left_center() + egui::vec2(12.0, 0.0));
    frames(&mut harness, 2);
    assert_eq!(channel(&harness).pan, 0.0);
    for slider in [volume, pan] {
        let at = slider.center();
        let right = ui_driver::click_events(at, PointerButton::Secondary, Modifiers::NONE, 1);
        play(&mut harness, right);
        frames(&mut harness, 2);
        assert!(shows_text(&harness, "MIDI learn"));
        assert_eq!(rects_of(&harness, "Add automation").len(), 1);
        press_key(&mut harness, Key::Escape, Modifiers::NONE);
        frames(&mut harness, 2);
    }
    let value = Pos2::new(column.right() - 14.0, volume.center().y);
    click_at(&mut harness, value, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(
        harness.ctx.text_edit_focused(),
        "the value box takes a text"
    );
}
