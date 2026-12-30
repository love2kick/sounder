//! The window tools of agents: find widgets by their label, click, drag and
//! press keys like a person.
//!
//! [`UiDriver`] is an `egui` plugin:
//!
//! 1. [`start`] takes a tool call (`ui_find`, `ui_click`, `ui_drag`, `ui_key`)
//!    and turns on the AccessKit tree, which has the label and the place of
//!    each widget.
//! 2. At the end of each frame the plugin reads the tree, finds the target
//!    widgets and makes the input events of the call, one list for each frame.
//! 3. At the start of each frame the plugin adds the next list to the input,
//!    as if the mouse and the keys made them.
//! 4. After the last list, the plugin answers the call.
//!
//! The tree costs CPU time, so the plugin turns it off when no agent used a
//! window tool for [`IDLE_SECONDS`].

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Event, FullOutput, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Ui, accesskit,
};
use serde_json::{Value, json};

use crate::mcp::tools::{UiClickArgs, UiDragArgs, UiFindArgs, UiKeyArgs, UiPlace};
use crate::mcp::{Answer, Call};

/// The seconds after the last window tool after which the AccessKit tree goes
/// off. The tree costs about 1.5 ms a frame, and an agent that uses the window
/// tools calls them less than 3 s apart.
const IDLE_SECONDS: u64 = 3;

/// The most widgets in the answer of `ui_find`.
const MAX_FOUND: usize = 100;

/// The pointer moves of a drag between its start and its end.
const DRAG_STEPS: usize = 8;

/// The most frames that a call waits for the AccessKit tree.
const TREE_FRAMES: u32 = 10;

/// The answer when an agent wants to use a part of the window from [`person_only`].
const PERSON_ONLY: &str = "This part of the window is only for the person: agents cannot use \
    it. Ask the person.";

/// One widget of the window with a label.
#[derive(Debug, Clone, PartialEq)]
pub struct Widget {
    /// The label for people.
    pub label: String,
    /// The kind of widget, for example `Button` or `CheckBox`.
    pub role: String,
    /// The place in the window in points.
    pub rect: Rect,
    /// Tells if the widget takes input.
    pub enabled: bool,
    /// Tells if the text is the value of the widget (a plain label, a text
    /// field), not its name.
    pub text: bool,
}

/// A tool call that waits for the tree or for its input frames.
struct Job {
    call: Call,
    /// The input events of the call, one list for each frame. Empty until the tree is read.
    frames: VecDeque<Vec<Event>>,
    /// The answer after the last frame, or `None` while the tree is not read.
    answer: Option<Result<Value, String>>,
    /// The frames that the call waited for the tree.
    waited: u32,
}

/// The `egui` plugin that runs the window tools.
#[derive(Default)]
pub struct UiDriver {
    jobs: VecDeque<Job>,
    /// The time of the last window tool, while the tree is on.
    last_use: Option<Instant>,
    /// Tells if the input of this frame has events of an agent.
    acts: bool,
    /// The places of this frame that only the person can use (see [`person_only`]).
    person_only: Vec<Rect>,
}

/// Start a window tool call. The answer goes to the agent after some frames.
pub fn start(ctx: &egui::Context, call: Call) {
    ctx.add_plugin(UiDriver::default());
    ctx.enable_accesskit();
    ctx.with_plugin(|driver: &mut UiDriver| {
        driver.last_use = Some(Instant::now());
        driver.jobs.push_back(Job {
            call,
            frames: VecDeque::new(),
            answer: None,
            waited: 0,
        });
    });
    ctx.request_repaint();
}

/// Tell if a window tool call runs now.
pub fn busy(ctx: &egui::Context) -> bool {
    ctx.with_plugin(|driver: &mut UiDriver| !driver.jobs.is_empty())
        .unwrap_or(false)
}

/// Refuse the calls that wait for their turn and that `check` does not allow any more. A call
/// that already acts goes on, so that it releases its button. A call without a receiver of
/// its answer goes away.
pub fn check_waiting(ctx: &egui::Context, check: impl Fn(&str) -> Result<(), String>) {
    ctx.with_plugin(|driver: &mut UiDriver| {
        for job in std::mem::take(&mut driver.jobs) {
            if job.answer.is_some() {
                driver.jobs.push_back(job);
            } else if let Err(message) = check(&job.call.tool) {
                // The agent is gone if the receiver is gone: no answer is needed.
                let _ = job.call.reply.send(Answer::Error(message));
            } else if !job.call.reply.is_closed() {
                driver.jobs.push_back(job);
            }
        }
    });
}

/// Show controls that only the person can use: they set what an agent can do, or start
/// something that agents cannot start.
///
/// The window tools refuse a place in them, and keys while one of them has the focus. In a
/// frame with events of an agent the controls are off, because the window can change between
/// the check of a call and its events.
pub fn person_only<R>(ui: &mut Ui, show: impl FnOnce(&mut Ui) -> R) -> R {
    let acts = ui.ctx().with_plugin(|driver: &mut UiDriver| driver.acts);
    let shown = ui.scope(|ui| {
        if acts == Some(true) {
            ui.disable();
        }
        show(ui)
    });
    let rect = shown.response.rect.intersect(ui.clip_rect());
    ui.ctx()
        .with_plugin(|driver: &mut UiDriver| driver.person_only.push(rect));
    shown.inner
}

impl egui::Plugin for UiDriver {
    fn debug_name(&self) -> &'static str {
        "Sounder UI driver"
    }

    fn input_hook(&mut self, ctx: &egui::Context, input: &mut RawInput) {
        self.person_only.clear();
        self.acts = false;
        if let Some(mut events) = self.jobs.front_mut().and_then(|job| job.frames.pop_front()) {
            // The Tab of an agent changes the view as the Tab of a person does.
            super::hold_tab_keys(ctx, &mut events);
            self.acts = !events.is_empty();
            input.events.extend(events);
        }
    }

    fn output_hook(&mut self, ctx: &egui::Context, output: &mut FullOutput) {
        if let Some(job) = self.jobs.front_mut() {
            if job.answer.is_none() {
                match output.platform_output.accesskit_update.as_ref() {
                    Some(update) => {
                        let widgets = widgets(update);
                        let limits = Limits {
                            person_only: &self.person_only,
                            focus: focus_rect(ctx, update),
                        };
                        let (frames, answer) = plan(&job.call, &widgets, &limits);
                        job.frames = frames;
                        job.answer = Some(answer);
                    }
                    None if job.waited >= TREE_FRAMES => {
                        job.answer = Some(Err("The window gives no widget list.".into()));
                    }
                    None => job.waited += 1,
                }
            }
            if job.answer.is_some()
                && job.frames.is_empty()
                && let Some(job) = self.jobs.pop_front()
                && let Some(answer) = job.answer
            {
                // The agent is gone if the receiver is gone: no answer is needed.
                let _ = job.call.reply.send(Answer::of(answer));
            }
            ctx.request_repaint();
        } else if let Some(at) = self.last_use {
            let idle = Duration::from_secs(IDLE_SECONDS);
            if at.elapsed() > idle {
                self.last_use = None;
                ctx.disable_accesskit();
            } else {
                // The idle window draws no frame of its own: one frame turns the tree off.
                ctx.request_repaint_after(
                    idle.saturating_sub(at.elapsed()) + Duration::from_millis(10),
                );
            }
        }
    }
}

/// Give the widgets with a label or a text of a tree update, from the top left to the bottom right.
fn widgets(update: &accesskit::TreeUpdate) -> Vec<Widget> {
    let mut widgets: Vec<Widget> = update
        .nodes
        .iter()
        .filter(|(_, node)| !node.is_hidden())
        .filter_map(|(_, node)| {
            // A plain egui label keeps its text in the value, not in the label.
            let named = node.label().filter(|l| !l.trim().is_empty());
            let label = named
                .or_else(|| node.value())
                .filter(|l| !l.trim().is_empty())?;
            let bounds = node.bounds()?;
            Some(Widget {
                label: label.to_owned(),
                role: format!("{:?}", node.role()),
                rect: Rect::from_min_max(
                    Pos2::new(bounds.x0 as f32, bounds.y0 as f32),
                    Pos2::new(bounds.x1 as f32, bounds.y1 as f32),
                ),
                enabled: !node.is_disabled(),
                text: named.is_none(),
            })
        })
        .collect();
    widgets.sort_by(|a, b| {
        (a.rect.top(), a.rect.left())
            .partial_cmp(&(b.rect.top(), b.rect.left()))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    widgets
}

/// The places of the window that an agent cannot use.
struct Limits<'a> {
    /// The places that only the person can use.
    person_only: &'a [Rect],
    /// The place of the widget with the keyboard focus, or `None`.
    focus: Option<Rect>,
}

impl Limits<'_> {
    /// Check that an agent can use the point `at`.
    fn check(&self, at: Pos2) -> Result<(), String> {
        if self.person_only.iter().any(|rect| rect.contains(at)) {
            return Err(PERSON_ONLY.into());
        }
        Ok(())
    }
}

/// Give the place of the widget with the keyboard focus.
fn focus_rect(ctx: &egui::Context, update: &accesskit::TreeUpdate) -> Option<Rect> {
    // Without a focus the tree names its root.
    ctx.memory(|memory| memory.focused())?;
    let (_, node) = update.nodes.iter().find(|(id, _)| *id == update.focus)?;
    let bounds = node.bounds()?;
    Some(Rect::from_min_max(
        Pos2::new(bounds.x0 as f32, bounds.y0 as f32),
        Pos2::new(bounds.x1 as f32, bounds.y1 as f32),
    ))
}

/// Read the input of a call.
fn input<T: serde::de::DeserializeOwned>(call: &Call) -> Result<T, String> {
    serde_json::from_value(Value::Object(call.args.clone()))
        .map_err(|error| format!("Incorrect input: {error}"))
}

/// Give the input frames and the answer of a call for the widgets of the window.
fn plan(
    call: &Call,
    widgets: &[Widget],
    limits: &Limits,
) -> (VecDeque<Vec<Event>>, Result<Value, String>) {
    let result = match call.tool.as_str() {
        "ui_find" => input::<UiFindArgs>(call).map(|args| (VecDeque::new(), find(widgets, &args))),
        "ui_click" => input::<UiClickArgs>(call).and_then(|args| click(widgets, &args, limits)),
        "ui_drag" => input::<UiDragArgs>(call).and_then(|args| drag(widgets, &args, limits)),
        "ui_key" => input::<UiKeyArgs>(call).and_then(|args| key(&args, limits)),
        other => Err(format!("`{other}` is not a window tool.")),
    };
    match result {
        Ok((mut frames, answer)) => {
            if !frames.is_empty() {
                // One more frame: the window acts on the input before the answer.
                frames.push_back(Vec::new());
            }
            (frames, Ok(answer))
        }
        Err(message) => (VecDeque::new(), Err(message)),
    }
}

/// Give the widgets with `args.label` in their label.
fn find(widgets: &[Widget], args: &UiFindArgs) -> Value {
    let text = args.label.to_lowercase();
    let found: Vec<&Widget> = widgets
        .iter()
        .filter(|w| w.label.to_lowercase().contains(&text))
        .collect();
    let list: Vec<Value> = found
        .iter()
        .take(MAX_FOUND)
        .map(|w| {
            json!({
                "label": w.label,
                "role": w.role,
                "x": w.rect.center().x.round(),
                "y": w.rect.center().y.round(),
                "width": w.rect.width().round(),
                "height": w.rect.height().round(),
                "enabled": w.enabled,
            })
        })
        .collect();
    json!({ "count": found.len(), "widgets": list })
}

/// Give the point of a place: the center of its widget, or its x and y.
fn point(widgets: &[Widget], place: &UiPlace) -> Result<(Pos2, String), String> {
    match (&place.label, place.x, place.y) {
        (Some(label), None, None) => {
            let text = label.to_lowercase();
            let found: Vec<&Widget> = widgets
                .iter()
                .filter(|w| w.label.to_lowercase().contains(&text))
                .collect();
            let widget = match place.index {
                Some(index) => found.get(index).copied(),
                // A widget that takes input before a plain text with the same words.
                None => found
                    .iter()
                    .find(|w| w.label.to_lowercase() == text && !w.text)
                    .or_else(|| found.iter().find(|w| w.label.to_lowercase() == text))
                    .or(found.first())
                    .copied(),
            };
            widget
                .map(|w| (w.rect.center(), format!("`{}`", w.label)))
                .ok_or_else(|| {
                    format!(
                        "No widget with the label `{label}` (found {}). Call `ui_find` to see the labels.",
                        found.len()
                    )
                })
        }
        (None, Some(x), Some(y)) => Ok((Pos2::new(x, y), format!("({x}, {y})"))),
        _ => Err("Give a `label`, or `x` and `y`.".into()),
    }
}

/// Read the modifier names: `ctrl`, `shift` and `alt`.
fn modifiers(names: &[String]) -> Result<Modifiers, String> {
    let mut modifiers = Modifiers::NONE;
    for name in names {
        match name.to_lowercase().as_str() {
            "ctrl" | "control" | "cmd" | "command" => modifiers |= Modifiers::COMMAND,
            "shift" => modifiers |= Modifiers::SHIFT,
            "alt" | "option" => modifiers |= Modifiers::ALT,
            other => {
                return Err(format!(
                    "`{other}` is not a modifier. Use ctrl, shift or alt."
                ));
            }
        }
    }
    Ok(modifiers)
}

/// Give the input frames of a click and the answer.
fn click(
    widgets: &[Widget],
    args: &UiClickArgs,
    limits: &Limits,
) -> Result<(VecDeque<Vec<Event>>, Value), String> {
    let (pos, name) = point(widgets, &args.target)?;
    limits.check(pos)?;
    let button = match args.button.as_deref().unwrap_or("left") {
        "left" => PointerButton::Primary,
        "right" => PointerButton::Secondary,
        "middle" => PointerButton::Middle,
        other => {
            return Err(format!(
                "`{other}` is not a button. Use left, right or middle."
            ));
        }
    };
    let modifiers = modifiers(&args.modifiers)?;
    let frames = click_events(pos, button, modifiers, if args.double { 2 } else { 1 });
    let what = if args.double {
        "Double-clicked"
    } else {
        "Clicked"
    };
    Ok((frames, json!(format!("{what} {name}."))))
}

/// Give the input frames of `count` clicks at `pos`, one list for each frame:
/// the move and the press, the release, the next press and release, then the
/// release of the modifier keys. A person releases the mouse button before
/// the modifier keys.
pub fn click_events(
    pos: Pos2,
    button: PointerButton,
    modifiers: Modifiers,
    count: usize,
) -> VecDeque<Vec<Event>> {
    let event = |pressed| Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers,
    };
    let mut frames = VecDeque::from([vec![
        Event::ModifiersChanged(modifiers),
        Event::PointerMoved(pos),
    ]]);
    for _ in 0..count {
        frames.push_back(vec![event(true)]);
        frames.push_back(vec![event(false)]);
    }
    frames.push_back(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    frames
}

/// Give the input frames of a drag and the answer.
fn drag(
    widgets: &[Widget],
    args: &UiDragArgs,
    limits: &Limits,
) -> Result<(VecDeque<Vec<Event>>, Value), String> {
    let (from, from_name) = point(widgets, &args.from)?;
    let (to, to_name) = point(widgets, &args.to)?;
    limits.check(from)?;
    limits.check(to)?;
    let modifiers = modifiers(&args.modifiers)?;
    Ok((
        drag_events(from, to, modifiers),
        json!(format!("Dragged from {from_name} to {to_name}.")),
    ))
}

/// Give the input frames of a drag from `from` to `to` with the primary
/// button: the press, [`DRAG_STEPS`] moves and the release.
pub fn drag_events(from: Pos2, to: Pos2, modifiers: Modifiers) -> VecDeque<Vec<Event>> {
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers,
    };
    let mut frames = VecDeque::from([
        vec![
            Event::ModifiersChanged(modifiers),
            Event::PointerMoved(from),
        ],
        vec![button(from, true)],
    ]);
    for step in 1..=DRAG_STEPS {
        let pos = from.lerp(to, step as f32 / DRAG_STEPS as f32);
        frames.push_back(vec![Event::PointerMoved(pos)]);
    }
    frames.push_back(vec![button(to, false)]);
    frames.push_back(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    frames
}

/// Give the input frames of a key press and a text, and the answer.
fn key(args: &UiKeyArgs, limits: &Limits) -> Result<(VecDeque<Vec<Event>>, Value), String> {
    if let Some(focus) = limits.focus {
        limits.check(focus.center())?;
    }
    let mut frames = VecDeque::new();
    let mut done = Vec::new();
    if let Some(text) = &args.key {
        let (key, modifiers) = parse_key(text)?;
        frames.extend(key_events(key, modifiers));
        done.push(format!("Pressed {text}."));
    }
    if let Some(text) = &args.text {
        frames.push_back(vec![Event::Text(text.clone())]);
        done.push(format!("Typed {} characters.", text.chars().count()));
    }
    if done.is_empty() {
        return Err("Give a `key`, a `text`, or both.".into());
    }
    Ok((frames, json!(done.join(" "))))
}

/// Read a key with modifiers, for example `Ctrl+Shift+P`.
pub(super) fn parse_key(text: &str) -> Result<(Key, Modifiers), String> {
    let parts: Vec<&str> = text.split('+').map(str::trim).collect();
    let (name, names) = parts.split_last().ok_or("Give a key.")?;
    let names: Vec<String> = names.iter().map(|n| (*n).to_owned()).collect();
    let key = Key::from_name(name)
        .or_else(|| {
            Key::ALL
                .iter()
                .copied()
                .find(|key| key.name().eq_ignore_ascii_case(name))
        })
        .ok_or_else(|| {
            format!("`{name}` is not a key. Examples: A, Space, Enter, Escape, Tab, F1, ArrowDown.")
        })?;
    Ok((key, modifiers(&names)?))
}

/// Give the input frames of a key press with `modifiers`: the press and the
/// release in one frame, then the release of the modifier keys.
pub fn key_events(key: Key, modifiers: Modifiers) -> VecDeque<Vec<Event>> {
    let event = |pressed| Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    };
    VecDeque::from([
        vec![
            Event::ModifiersChanged(modifiers),
            event(true),
            event(false),
        ],
        vec![Event::ModifiersChanged(Modifiers::NONE)],
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn widget(label: &str, x: f32) -> Widget {
        Widget {
            label: label.into(),
            role: "Button".into(),
            rect: Rect::from_min_size(Pos2::new(x, 10.0), egui::vec2(20.0, 10.0)),
            enabled: true,
            text: false,
        }
    }

    fn place(label: &str, index: Option<usize>) -> UiPlace {
        UiPlace {
            label: Some(label.into()),
            index,
            x: None,
            y: None,
        }
    }

    #[test]
    fn a_label_finds_the_exact_widget_first_then_the_index() {
        let widgets = [widget("Audio effects", 0.0), widget("Audio", 100.0)];
        assert_eq!(point(&widgets, &place("audio", None)).unwrap().0.x, 110.0);
        assert_eq!(point(&widgets, &place("AUDIO", Some(0))).unwrap().0.x, 10.0);
        let error = point(&widgets, &place("mixer", None)).unwrap_err();
        assert!(error.contains("ui_find"), "{error}");
        let xy = UiPlace {
            label: None,
            index: None,
            x: Some(5.0),
            y: Some(6.0),
        };
        assert_eq!(point(&widgets, &xy).unwrap().0, Pos2::new(5.0, 6.0));
    }

    #[test]
    fn keys_read_their_modifiers() {
        assert_eq!(
            parse_key("Ctrl+Shift+P").unwrap(),
            (Key::P, Modifiers::COMMAND | Modifiers::SHIFT)
        );
        assert_eq!(parse_key("space").unwrap(), (Key::Space, Modifiers::NONE));
        assert_eq!(parse_key("F1").unwrap(), (Key::F1, Modifiers::NONE));
        assert!(parse_key("Hyper+X").is_err());
        assert!(parse_key("NoKey").is_err());
    }

    #[test]
    fn a_double_click_has_two_presses_and_frees_the_modifiers_last() {
        let frames = click_events(
            Pos2::new(1.0, 2.0),
            PointerButton::Primary,
            Modifiers::COMMAND,
            2,
        );
        let presses = frames
            .iter()
            .flatten()
            .filter(|e| matches!(e, Event::PointerButton { pressed: true, .. }))
            .count();
        assert_eq!(presses, 2);
        assert_eq!(
            frames.back(),
            Some(&vec![Event::ModifiersChanged(Modifiers::NONE)])
        );
    }

    /// A double-click opens the panel with its first click: the second click does nothing there.
    #[test]
    fn a_control_of_the_person_that_comes_under_the_pointer_stays() {
        #[derive(Default)]
        struct State {
            open: bool,
            on: bool,
        }
        let mut harness = egui_kittest::Harness::new_ui_state(
            |ui, state: &mut State| {
                if state.open {
                    person_only(ui, |ui| ui.checkbox(&mut state.on, "Open the limits"));
                } else {
                    state.open = ui.button("Open the limits").clicked();
                }
            },
            State::default(),
        );
        let click = |harness: &mut egui_kittest::Harness<'_, State>, double: bool| {
            let (reply, mut answer) = tokio::sync::oneshot::channel();
            let args = json!({ "target": { "label": "Open the limits" }, "double": double });
            let Value::Object(args) = args else {
                unreachable!()
            };
            let call = Call {
                tool: "ui_click".into(),
                args,
                client: None,
                reply,
                progress: Default::default(),
            };
            start(&harness.ctx, call);
            for _ in 0..30 {
                harness.step();
            }
            answer.try_recv().expect("an answer")
        };
        let answer = click(&mut harness, true);
        assert!(matches!(answer, Answer::Json(_)), "{answer:?}");
        assert!(harness.state().open);
        assert!(!harness.state().on);
        let answer = click(&mut harness, false);
        assert_eq!(answer, Answer::Error(PERSON_ONLY.into()));
        assert!(!harness.state().on);
    }
}
