//! The window of the tests, and the clicks, drags and texts that the tests share.

use super::*;

/// The window size of the tests: the size of the plan (1400 × 860 points).
pub(super) const SIZE: Vec2 = Vec2::new(1400.0, 860.0);

/// The most frames that the tests wait for a worker thread (a scan, an import).
pub(super) const WAIT_FRAMES: usize = 400;

/// The shortest time that the tests wait for a worker thread. Frames with
/// optimized dependencies are fast: 400 frames can end before a render of the
/// unoptimized engine.
pub(super) const WAIT_TIME: Duration = Duration::from_secs(20);

/// Make the Sounder window for a test with the demo project, in the Session view.
pub(super) fn window() -> Harness<'static, SounderApp> {
    window_with(|_| {})
}

/// Make the Sounder window like [`window`], with changed settings.
pub(super) fn window_with(
    change: impl FnOnce(&mut crate::settings::Settings),
) -> Harness<'static, SounderApp> {
    let mut controller = offline_controller();
    let dir = crate::demo::find_dir().expect("the source tree has the demo");
    controller
        .open_template(&dir.join(crate::demo::PROJECT_FILE), crate::demo::NAME)
        .expect("the demo opens");
    controller.stop_autosave();
    let mut saved = crate::settings::Settings::default();
    whats_new_title().clone_into(&mut saved.whats_new_seen);
    change(&mut saved);
    open_window(controller, saved, View::Session)
}

/// Open the Sounder window for a test with `controller` and the settings `saved`.
pub(super) fn open_window(
    controller: Controller,
    saved: crate::settings::Settings,
    view: View,
) -> Harness<'static, SounderApp> {
    let builder = Harness::builder().with_size(SIZE);
    build_window(builder, controller, saved, view)
}

/// Open the Sounder window with `builder`, which gives the size and the pixel ratio.
pub(super) fn build_window(
    builder: egui_kittest::HarnessBuilder<SounderApp>,
    controller: Controller,
    saved: crate::settings::Settings,
    view: View,
) -> Harness<'static, SounderApp> {
    let look = saved.clone();
    let mut harness = builder
        .with_max_steps(WAIT_FRAMES as u64)
        .allow_missing_glyphs()
        .build_eframe(move |cc| {
            settings::apply_interface(&cc.egui_ctx, &saved);
            let mut app = SounderApp::new(controller, SettingsUi::new(saved, None));
            app.view = view;
            app
        });
    // The harness sets its own theme after the build of the app.
    settings::apply_look(&harness.ctx, &look);
    frames(&mut harness, 3);
    harness
}

/// Make the Sounder window for a test with an empty project and two MIDI
/// tracks of the default synth, each with a timeline clip of one bar.
pub(super) fn midi_window() -> (Harness<'static, SounderApp>, [sounder_model::TrackId; 2]) {
    use crate::controller::{ClipRef, NewTrack};
    let mut controller = offline_controller();
    controller.stop_autosave();
    let mut tracks = Vec::new();
    for _ in 0..2 {
        let track = controller.add_track(NewTrack::Midi(None), None).unwrap();
        let clip = controller
            .insert_timeline_midi_clip(track, 0.0, 3840.0)
            .unwrap();
        controller
            .set_notes(
                ClipRef::Timeline(clip),
                vec![sounder_model::Note::new(0.0, 1920.0, 60, 100)],
                "Notes",
            )
            .unwrap();
        tracks.push(track);
    }
    let mut saved = crate::settings::Settings::default();
    whats_new_title().clone_into(&mut saved.whats_new_seen);
    let harness = open_window(controller, saved, View::Arrangement);
    (harness, [tracks[0], tracks[1]])
}

/// Run frames until the renders of the window end, at most one minute.
pub(super) fn wait_renders(harness: &mut Harness<'static, SounderApp>) {
    let start = std::time::Instant::now();
    while controller(harness).is_rendering() {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "the render hangs"
        );
        frames(harness, 1);
        std::thread::sleep(Duration::from_millis(5));
    }
    frames(harness, 2);
}

/// Click the AccessKit node with exactly the label `label`.
pub(super) fn click_exact(harness: &mut Harness<'static, SounderApp>, label: &str) {
    let rect = *rects_of(harness, label)
        .first()
        .unwrap_or_else(|| panic!("no widget {label}"));
    click_at(harness, rect.center(), Modifiers::NONE);
}

/// Run `count` frames. Each frame first runs the input hook of the app, as
/// `eframe` does.
pub(super) fn frames(harness: &mut Harness<'static, SounderApp>, count: usize) {
    for _ in 0..count {
        let ctx = harness.ctx.clone();
        let mut input = std::mem::take(harness.input_mut());
        eframe::App::raw_input_hook(harness.state_mut(), &ctx, &mut input);
        *harness.input_mut() = input;
        harness.step();
    }
}

/// Run frames until `done` tells that the window is ready, at most
/// [`WAIT_FRAMES`] frames or [`WAIT_TIME`], what takes longer.
///
/// # Panics
///
/// Panics with `what` if the window is not ready after that.
pub(super) fn wait_for(
    harness: &mut Harness<'static, SounderApp>,
    what: &str,
    mut done: impl FnMut(&mut Harness<'static, SounderApp>) -> bool,
) {
    let start = std::time::Instant::now();
    let mut count = 0;
    while count < WAIT_FRAMES || start.elapsed() < WAIT_TIME {
        if done(harness) {
            return;
        }
        frames(harness, 1);
        count += 1;
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the window does not show {what}");
}

/// Run one frame for each list of input events, then one more frame for the result.
pub(super) fn play(harness: &mut Harness<'static, SounderApp>, events: VecDeque<Vec<Event>>) {
    for list in events {
        harness.input_mut().events.extend(list);
        frames(harness, 1);
    }
    frames(harness, 1);
}

/// Click at `pos` with `modifiers`, as a person does (see [`ui_driver::click_events`]).
pub(super) fn click_at(
    harness: &mut Harness<'static, SounderApp>,
    pos: Pos2,
    modifiers: Modifiers,
) {
    play(
        harness,
        ui_driver::click_events(pos, PointerButton::Primary, modifiers, 1),
    );
}

/// Press and release `key` with `modifiers`.
pub(super) fn press_key(
    harness: &mut Harness<'static, SounderApp>,
    key: Key,
    modifiers: Modifiers,
) {
    play(harness, ui_driver::key_events(key, modifiers));
}

/// Give the rectangles of the AccessKit nodes with exactly the label `label`.
pub(super) fn rects_of(harness: &Harness<'static, SounderApp>, label: &str) -> Vec<Rect> {
    harness
        .query_all_by_label(label)
        .map(|node| node.rect())
        .collect()
}

/// Give the labels of all AccessKit nodes that start with `prefix`.
pub(super) fn labels_with(harness: &Harness<'static, SounderApp>, prefix: &str) -> Vec<String> {
    harness
        .query_all_by(|node| node.label().is_some_and(|l| l.starts_with(prefix)))
        .filter_map(|node| node.accesskit_node().label())
        .collect()
}

/// Give the pairs of text rectangles in `nodes` that overlap by more than one point.
pub(super) fn overlaps(nodes: &[(String, Rect)]) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for (index, (a, ra)) in nodes.iter().enumerate() {
        for (b, rb) in &nodes[index + 1..] {
            let common = ra.intersect(*rb);
            // A text inside the area of another text (a hint in its field) is not an overlap.
            let nested = ra.contains_rect(*rb) || rb.contains_rect(*ra);
            if !nested && common.width() > 1.0 && common.height() > 1.0 {
                found.push((a.clone(), b.clone()));
            }
        }
    }
    found
}

/// Give the screen rectangle of the timeline clip `id` in the Arrangement view.
pub(super) fn timeline_clip(harness: &Harness<'static, SounderApp>, id: ClipId) -> Rect {
    let controller = controller(harness);
    let tempo = controller.settings().tempo;
    let (track, clip) = controller.project().clip(id).expect("the clip exists");
    harness
        .state()
        .arrangement
        .timeline_rect(track, clip.start(), clip.end(tempo))
        .filter(|rect| rect.is_positive())
        .expect("the clip shows in the view")
}

/// Give the number of clips on the timeline of all tracks.
pub(super) fn timeline_clip_count(harness: &Harness<'static, SounderApp>) -> usize {
    controller(harness)
        .project()
        .tracks()
        .iter()
        .map(|t| t.clips.len())
        .sum()
}

/// Drag with the primary button from `from` to `to` in steps, as a person does.
pub(super) fn drag(harness: &mut Harness<'static, SounderApp>, from: Pos2, to: Pos2) {
    play(harness, ui_driver::drag_events(from, to, Modifiers::NONE));
}

/// Search the browser for `text` (Ctrl+F, then the text).
pub(super) fn find_in_browser(harness: &mut Harness<'static, SounderApp>, text: &str) {
    press_key(harness, Key::F, Modifiers::COMMAND);
    type_text(harness, text);
    press_key(harness, Key::Escape, Modifiers::NONE);
    frames(harness, 2);
}

/// Type `text` into the widget with the keyboard focus.
pub(super) fn type_text(harness: &mut Harness<'static, SounderApp>, text: &str) {
    play(
        harness,
        VecDeque::from([vec![Event::Text(text.to_owned())]]),
    );
}

/// Give the painted texts of the last frame inside `area`, as (text, rectangle).
pub(super) fn texts_in(harness: &Harness<'static, SounderApp>, area: Rect) -> Vec<(String, Rect)> {
    harness
        .output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::epaint::Shape::Text(text) if !text.galley.text().trim().is_empty() => {
                let rect = text.visual_bounding_rect().intersect(clipped.clip_rect);
                Some((text.galley.text().to_owned(), rect))
            }
            _ => None,
        })
        .filter(|(_, rect)| rect.is_positive() && area.intersects(*rect))
        .collect()
}

/// Tell if a painted text in the last frame starts with `prefix`.
pub(super) fn shows_text(harness: &Harness<'static, SounderApp>, prefix: &str) -> bool {
    let all = Rect::from_min_size(Pos2::ZERO, SIZE);
    texts_in(harness, all)
        .iter()
        .any(|(text, _)| text.starts_with(prefix))
}

/// Click the switch "Envelope" of the clip editor. The browser has an "Envelope follower".
pub(super) fn click_envelope(harness: &mut Harness<'static, SounderApp>) {
    let mut labels = labels_with(harness, "Envelope");
    labels.retain(|label| label != "Envelope follower");
    click_exact(harness, labels.first().expect("the clip editor is open"));
}

/// Click the AccessKit node with the label that starts with `prefix`.
pub(super) fn click_label(harness: &mut Harness<'static, SounderApp>, prefix: &str) {
    let label = labels_with(harness, prefix)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("no widget {prefix}"));
    let rect = rects_of(harness, &label)[0];
    click_at(harness, rect.center(), Modifiers::NONE);
}

/// Open the browser section "Samples" and close the sections above it, so
/// that the samples are in the view.
pub(super) fn open_samples(harness: &mut Harness<'static, SounderApp>) {
    wait_for(harness, "the samples", |h| {
        !labels_with(h, "Samples (").is_empty()
    });
    for prefix in ["Instruments (", "Audio effects (", "Samples ("] {
        click_label(harness, prefix);
    }
}

/// Give the controller of the window.
pub(super) fn controller<'h>(harness: &'h Harness<'static, SounderApp>) -> &'h Controller {
    harness
        .state()
        .controller
        .as_ref()
        .expect("the window runs")
}

/// Run a tool call of an agent, with all its checks, and give its answer.
pub(super) fn agent_call(
    harness: &mut Harness<'static, SounderApp>,
    tool: &str,
    args: serde_json::Value,
) -> Answer {
    let mut answer = send_agent_call(harness, tool, args);
    for _ in 0..WAIT_FRAMES {
        frames(harness, 1);
        if let Ok(answer) = answer.try_recv() {
            return answer;
        }
    }
    panic!("no answer for {tool}");
}

/// Send a tool call of an agent. Give the receiver of its answer.
pub(super) fn send_agent_call(
    harness: &mut Harness<'static, SounderApp>,
    tool: &str,
    args: serde_json::Value,
) -> tokio::sync::oneshot::Receiver<Answer> {
    let (reply, answer) = tokio::sync::oneshot::channel();
    let serde_json::Value::Object(args) = args else {
        panic!("the input is an object");
    };
    let call = Call {
        tool: tool.to_owned(),
        args,
        client: None,
        reply,
        progress: Default::default(),
    };
    let ctx = harness.ctx.clone();
    let app = harness.state_mut();
    let controller = app.controller.as_mut().expect("the window runs");
    app.agents.run_call(&ctx, controller, call);
    answer
}

/// Open the clip of the editor as a tab with the "Open as a tab" button of
/// the detail area, and give the tab.
pub(super) fn open_clip_tab(harness: &mut Harness<'static, SounderApp>, clip: ClipRef) -> ViewTab {
    harness.state_mut().editor.open(clip);
    harness.state_mut().show_detail(DetailTab::Clip);
    frames(harness, 2);
    click_exact(harness, "Open as a tab");
    tabs::clip_tab(clip)
}

/// Give the rectangle with exactly the label `label` that is nearest to `near`.
pub(super) fn nearest_rect(
    harness: &Harness<'static, SounderApp>,
    label: &str,
    near: Pos2,
) -> Rect {
    rects_of(harness, label)
        .into_iter()
        .min_by(|a, b| {
            a.center()
                .distance(near)
                .total_cmp(&b.center().distance(near))
        })
        .unwrap_or_else(|| panic!("no widget {label}"))
}

/// Search the browser for a demo sample and give the center of its row.
pub(super) fn sample_row(harness: &mut Harness<'static, SounderApp>, name: &str) -> Pos2 {
    find_in_browser(harness, name);
    let browser = harness.state().browser.rect().expect("the browser shows");
    let row = |h: &Harness<'static, SounderApp>| {
        rects_of(h, name)
            .into_iter()
            .find(|r| browser.contains(r.center()))
    };
    wait_for(harness, "the sample row", |h| row(h).is_some());
    row(harness).expect("the row shows").center()
}

/// Make the window like [`window`] with the detail area at the height "S":
/// the grid of the demo (3 scenes and 5 free rows) and its "Stop clip" row
/// fit into the Session view with free area under them.
pub(super) fn short_panel_window() -> Harness<'static, SounderApp> {
    window_with(|s| s.device_panel_height = crate::settings::PANEL_HEIGHTS[0].1)
}

/// Give the role and the rectangle of each widget of the AccessKit tree
/// that a person clicks or drags.
pub(super) fn controls(harness: &Harness<'static, SounderApp>) -> Vec<(String, egui::Role, Rect)> {
    use egui::Role;
    harness
        .query_all_by(|node| {
            matches!(
                node.role(),
                Role::Button
                    | Role::CheckBox
                    | Role::Slider
                    | Role::SpinButton
                    | Role::ComboBox
                    | Role::Link
                    | Role::TextInput
            )
        })
        .map(|node| {
            let label = node.accesskit_node().label().unwrap_or_default();
            (label, node.accesskit_node().role(), node.rect())
        })
        .collect()
}

/// Give the controller of the window to change it like an agent does.
pub(super) fn controller_mut<'h>(
    harness: &'h mut Harness<'static, SounderApp>,
) -> &'h mut Controller {
    harness
        .state_mut()
        .controller
        .as_mut()
        .expect("the window runs")
}

/// Move the pointer to `at` with no button.
pub(super) fn hover(harness: &mut Harness<'static, SounderApp>, at: Pos2) {
    play(harness, VecDeque::from([vec![Event::PointerMoved(at)]]));
    frames(harness, 2);
}

/// Click the button with exactly the label `label`.
pub(super) fn click_button(harness: &mut Harness<'static, SounderApp>, label: &str) {
    let rect = harness
        .query_all_by(|node| {
            node.label().as_deref() == Some(label) && node.role() == egui::accesskit::Role::Button
        })
        .map(|node| node.rect())
        .next()
        .unwrap_or_else(|| panic!("no button {label}"));
    click_at(harness, rect.center(), Modifiers::NONE);
}

/// Give the first two tracks of the Session grid.
pub(super) fn first_two_tracks(harness: &Harness<'static, SounderApp>) -> [TrackId; 2] {
    let project = controller(harness).project();
    let shown: Vec<TrackId> = project
        .tracks()
        .iter()
        .filter(|t| !project.is_hidden(t.id))
        .map(|t| t.id)
        .collect();
    [shown[0], shown[1]]
}

/// Press the primary button at `from`, move to `rest` in steps, hold the
/// button there for `hold` frames, then move to `to` and release.
pub(super) fn drag_with_rest(
    harness: &mut Harness<'static, SounderApp>,
    (from, rest, to): (Pos2, Pos2, Pos2),
    hold: usize,
) {
    let mut events = ui_driver::drag_events(from, rest, Modifiers::NONE);
    // Keep the press and the moves: the release comes at `to`.
    let tail = events.split_off(events.len() - 2);
    for _ in 0..hold {
        events.push_back(Vec::new());
    }
    for step in 1..=4 {
        events.push_back(vec![Event::PointerMoved(rest.lerp(to, step as f32 / 4.0))]);
    }
    events.extend(tail.into_iter().map(|frame| {
        frame
            .into_iter()
            .map(|event| match event {
                Event::PointerButton {
                    button, modifiers, ..
                } => Event::PointerButton {
                    pos: to,
                    button,
                    pressed: false,
                    modifiers,
                },
                other => other,
            })
            .collect()
    }));
    play(harness, events);
}

/// The frames of each row of [`frame_budget`].
pub(super) const BUDGET_FRAMES: usize = 200;

/// Run [`BUDGET_FRAMES`] frames after a short warm-up and give the mean `ui`
/// time of the app (the Sounder code of one frame) in ms.
pub(super) fn mean_ui_ms(harness: &mut Harness<'static, SounderApp>) -> f64 {
    frames(harness, 10);
    let total: f64 = (0..BUDGET_FRAMES)
        .map(|_| {
            frames(harness, 1);
            harness.state().frame_times.last_ui().as_secs_f64() * 1000.0
        })
        .sum();
    total / BUDGET_FRAMES as f64
}

/// Give the engine of the window blocks of `load` for the next 2 s.
pub(super) fn load_engine(harness: &mut Harness<'static, SounderApp>, load: f32) {
    let now = std::time::Instant::now();
    let meter = controller_mut(harness).cpu_load_mut();
    for ms in [0, 500, 1_000, 1_500, 2_000] {
        meter.add_block(load, 0.0, true, now + Duration::from_millis(ms));
    }
}

/// The controls outside the load warning: the transport row, the views and
/// the status bar.
pub(super) fn below_the_menu(
    harness: &Harness<'static, SounderApp>,
) -> (Rect, Vec<(String, Rect)>) {
    let top = rects_of(harness, "■ Stop")[0].top();
    let area = Rect::from_min_max(egui::pos2(0.0, top), SIZE.to_pos2());
    (area, control_rects(harness, area))
}

/// One bar of 4/4 in ticks.
pub(super) const BAR: f64 = 3840.0;

/// Give the starts of the timeline clips of a track.
pub(super) fn clip_starts(harness: &Harness<'static, SounderApp>, track: TrackId) -> Vec<f64> {
    let track = controller(harness).project().track(track).unwrap();
    track.clips.iter().map(|c| c.start()).collect()
}

/// The screen place of `tick` in the clip row of `track`.
pub(super) fn row_point(harness: &Harness<'static, SounderApp>, track: TrackId, tick: f64) -> Pos2 {
    let rect = harness
        .state()
        .arrangement
        .timeline_rect(track, tick, tick + 1.0);
    rect.expect("the track has a row").left_center()
}

/// The rectangle of a slot in the Session grid.
pub(super) fn slot(harness: &Harness<'static, SounderApp>, track: TrackId, row: usize) -> Rect {
    let rect = harness.state().session.slot_rect((track, row));
    rect.expect("the slot shows")
}

/// Set the interface size and hide the detail area: a small window keeps
/// room for the tracks then.
pub(super) fn scale_interface(harness: &mut Harness<'static, SounderApp>, zoom: f32) {
    harness.ctx.set_zoom_factor(zoom);
    press_key(harness, Key::D, Modifiers::COMMAND | Modifiers::SHIFT);
    frames(harness, 10);
}
