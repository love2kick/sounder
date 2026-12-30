//! The view tab bar at the top of the central area, like the tabs of a web
//! browser: the three main views (Session, Arrangement, Mixer), and the clip
//! editors, device chains and the agent panel that the user opens as tabs.
//!
//! The bar paints each tab: a frame with round top corners, an icon, the name
//! and, for a tab that closes, a close mark. The active tab has the color of
//! the panel under it and joins it. The other tabs are dim. A drag changes the
//! order, a right-click gives the tab menu, a middle-click closes a tab. When
//! the tabs do not fit, they get narrower down to [`MIN_TAB_WIDTH`], then the
//! "»" menu lists the rest. A drag of an item (a browser item, a device, a
//! clip, a slot) that rests on a tab for [`DRAG_REST`] seconds makes the tab
//! active, so the item can go to another view.

use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, FontId, Rect, Role, Sense, Stroke, StrokeKind,
    TextWrapMode, Ui, Vec2, WidgetInfo, pos2, vec2,
};

use super::info::Hint;
use super::line_light;
use super::shortcuts::{KeyCommand, Shortcut, menu_button};
use crate::controller::ClipRef;
pub use crate::settings::ViewTab;

/// The smallest width of a tab in points. Below it the "»" menu takes the rest.
const MIN_TAB_WIDTH: f32 = 72.0;

/// The largest width of a tab in points.
const MAX_TAB_WIDTH: f32 = 200.0;

/// The height of a tab in points.
pub const TAB_HEIGHT: f32 = 26.0;

/// The room for the "»" button in points.
const OVERFLOW_WIDTH: f32 = 28.0;

/// The space between the tabs in points.
const TAB_GAP: f32 = 2.0;

/// The space at the left and the right of the content of a tab in points.
const TAB_PAD: f32 = 9.0;

/// The size of the icon of a tab in points.
const ICON: f32 = 12.0;

/// The room for the ▶ of the view that plays, at the right end of the Session
/// and the Arrangement tab. It is always there, so the tabs do not move.
const PLAY_MARK: f32 = 12.0;

/// The size of the close mark of a tab in points.
const CLOSE: f32 = 16.0;

/// The radius of the top corners of a tab in points.
const CORNER: u8 = 6;

/// The time in seconds that a drag of an item rests on a tab before the tab
/// becomes active.
const DRAG_REST: f64 = 0.4;

/// An open tab.
#[derive(Debug, Clone, Copy, PartialEq)]
struct OpenTab {
    tab: ViewTab,
    /// Tells if an agent opened the tab and the person did not look at it yet.
    agent: bool,
}

/// The open tabs, their order and the active tab that is not a main view.
#[derive(Debug)]
pub struct Tabs {
    open: Vec<OpenTab>,
    /// The active clip, device or agent tab, or `None`: the main view of the
    /// window is active.
    extra: Option<ViewTab>,
    /// Tells if the open tabs or their order changed since the last save.
    changed: bool,
}

/// A change that the user asks for in the tab bar.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Op {
    Activate(usize),
    Close(usize),
    CloseOthers(usize),
    Move(usize, usize),
}

impl Tabs {
    /// Make the tabs of the saved window layout. The main views that are
    /// not in `saved` come at the end. With `extras` false, only the main
    /// views open.
    pub fn new(saved: &[ViewTab], extras: bool) -> Self {
        let mut tabs = Self {
            open: Vec::new(),
            extra: None,
            changed: false,
        };
        let main = ViewTab::MAIN.iter();
        for &tab in saved.iter().chain(main) {
            if (extras || tab.is_main()) && !tabs.contains(tab) {
                tabs.open.push(OpenTab { tab, agent: false });
            }
        }
        tabs
    }

    /// The open tabs in their order.
    pub fn list(&self) -> impl Iterator<Item = ViewTab> + '_ {
        self.open.iter().map(|open| open.tab)
    }

    /// Tell if a tab is open.
    pub fn contains(&self, tab: ViewTab) -> bool {
        self.index(tab).is_some()
    }

    /// The active tab: the active clip, device or agent tab, else `main`.
    pub fn active(&self, main: ViewTab) -> ViewTab {
        self.extra.unwrap_or(main)
    }

    /// The active clip, device or agent tab, or `None`.
    pub fn extra(&self) -> Option<ViewTab> {
        self.extra
    }

    /// Make `tab` the active tab. A person looks at it: its agent mark goes.
    /// A tab that is not open opens at the end.
    pub fn set_active(&mut self, tab: ViewTab, by_agent: bool) {
        self.open(tab, by_agent);
        self.extra = (!tab.is_main()).then_some(tab);
        if !by_agent && let Some(index) = self.index(tab) {
            self.open[index].agent = false;
        }
    }

    /// Open a tab at the end, if it is not open. `by_agent` gives it the agent mark.
    pub fn open(&mut self, tab: ViewTab, by_agent: bool) {
        if !self.contains(tab) {
            self.open.push(OpenTab {
                tab,
                agent: by_agent,
            });
            self.changed = true;
        }
    }

    /// Close a tab. The main views stay. If the closed tab was active, give
    /// the clip, device or agent tab at its left that becomes active. `None`
    /// gives the last main view back.
    pub fn close(&mut self, tab: ViewTab) -> Option<ViewTab> {
        if tab.is_main() {
            return None;
        }
        let index = self.index(tab)?;
        self.open.remove(index);
        self.changed = true;
        if self.extra != Some(tab) {
            return None;
        }
        self.extra = None;
        let left = self.open[index.saturating_sub(1)].tab;
        (!left.is_main()).then_some(left)
    }

    /// Close all tabs that close, except `keep`.
    fn close_others(&mut self, keep: ViewTab) {
        let before = self.open.len();
        self.open
            .retain(|open| open.tab == keep || open.tab.is_main());
        self.changed |= self.open.len() != before;
        if self.extra.is_some_and(|extra| extra != keep) {
            self.extra = None;
        }
    }

    /// Move the tab at `from` to the place `to`.
    fn move_tab(&mut self, from: usize, to: usize) {
        if from != to && from < self.open.len() && to < self.open.len() {
            let tab = self.open.remove(from);
            self.open.insert(to, tab);
            self.changed = true;
        }
    }

    /// Give the tab `step` places from `active`, around the ends.
    pub fn next(&self, active: ViewTab, step: isize) -> ViewTab {
        let count = self.open.len() as isize;
        let index = self.index(active).unwrap_or(0) as isize;
        self.open[(index + step).rem_euclid(count) as usize].tab
    }

    /// Give the tab with the number `number` (from 1), as Ctrl+1 to Ctrl+9 in
    /// a web browser: 9 is the last tab.
    pub fn nth(&self, number: usize) -> Option<ViewTab> {
        if number >= 9 {
            return self.open.last().map(|open| open.tab);
        }
        self.open.get(number.checked_sub(1)?).map(|open| open.tab)
    }

    /// Give the active tab a new target, as a link in a browser tab: a clip
    /// tab whose editor shows another clip, a device tab with another
    /// channel. If a tab with the new target is open, it becomes active.
    pub fn retarget(&mut self, old: ViewTab, new: ViewTab) {
        if self.contains(new) {
            self.extra = Some(new);
        } else if let Some(index) = self.index(old) {
            self.open[index].tab = new;
            self.extra = Some(new);
            self.changed = true;
        }
    }

    /// Close the tabs that `keep` does not keep, for example a clip tab of a
    /// deleted clip. A closed active tab gives the main view back.
    pub fn retain(&mut self, keep: impl Fn(ViewTab) -> bool) {
        let before = self.open.len();
        self.open
            .retain(|open| open.tab.is_main() || keep(open.tab));
        if self.open.len() != before {
            self.changed = true;
            if self.extra.is_some_and(|extra| !self.contains(extra)) {
                self.extra = None;
            }
        }
    }

    /// Tell if a tab has the agent mark.
    #[cfg(test)]
    pub fn agent_mark(&self, tab: ViewTab) -> bool {
        self.index(tab).is_some_and(|index| self.open[index].agent)
    }

    /// Give the open tabs for the window layout if they changed since the last call.
    pub fn take_changed(&mut self) -> Option<Vec<ViewTab>> {
        std::mem::take(&mut self.changed).then(|| self.list().collect())
    }

    fn index(&self, tab: ViewTab) -> Option<usize> {
        self.open.iter().position(|open| open.tab == tab)
    }

    /// Show the tabs in the room of `ui`, from the left. `labels` has the
    /// name of each open tab in the order of [`Tabs::list`], and `keys` the
    /// key of the main views for the hover text. The tab `plays` gets a ▶. Give
    /// the tab that the user makes active, also after a close of the active tab.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        active: ViewTab,
        plays: Option<ViewTab>,
        labels: &[String],
        keys: impl Fn(ViewTab) -> &'static str,
    ) -> Option<ViewTab> {
        ui.spacing_mut().item_spacing.x = TAB_GAP;
        let font = egui::TextStyle::Button.resolve(ui.style());
        let natural: Vec<f32> = labels
            .iter()
            .zip(&self.open)
            .map(|(label, open)| natural_width(ui, label, &font, open.tab))
            .collect();
        let active_index = self.index(active).unwrap_or(0);
        let (shown, width) = fit(&natural, ui.available_width(), active_index);
        let mut op = None;
        let mut rects = Vec::with_capacity(shown.len());
        for &index in &shown {
            let width = natural[index].min(width);
            let selected = index == active_index;
            let mark = (selected, plays == Some(self.open[index].tab));
            let (rect, tab_op) = self.tab(ui, index, &labels[index], width, mark, &keys);
            rects.push((index, rect));
            op = op.or(tab_op);
        }
        // A drag past the middle of another tab moves the dragged tab to its
        // place. The middle keeps a narrow tab from going back and forth over
        // a wide one.
        if let Some(Op::Activate(dragged)) = op
            && ui.ctx().dragged_id() == Some(tab_id(self.open[dragged].tab))
            && let Some(x) = ui.ctx().pointer_interact_pos().map(|p| p.x)
        {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            let past = |&&(index, rect): &&(usize, Rect)| {
                rect.x_range().contains(x)
                    && (index > dragged && x > rect.center().x
                        || index < dragged && x < rect.center().x)
            };
            if let Some(&(to, _)) = rects.iter().find(past) {
                op = Some(Op::Move(dragged, to));
            }
        }
        if shown.len() < self.open.len() {
            op = op.or(self.overflow_menu(ui, &shown, labels));
        }
        self.apply(op?, active)
    }

    /// Paint one tab and give its rectangle and the change that the user asks for.
    fn tab(
        &self,
        ui: &mut Ui,
        index: usize,
        label: &str,
        width: f32,
        (selected, plays): (bool, bool),
        keys: &impl Fn(ViewTab) -> &'static str,
    ) -> (Rect, Option<Op>) {
        let open = self.open[index];
        let closable = !open.tab.is_main();
        let (rect, _) = ui.allocate_exact_size(vec2(width, TAB_HEIGHT), Sense::hover());
        let response = ui.interact(rect, tab_id(open.tab), Sense::click_and_drag());
        response.widget_info(|| WidgetInfo::selected(Role::Tab, true, selected, label));
        let close_rect = Rect::from_center_size(
            pos2(rect.right() - TAB_PAD - CLOSE / 2.0 + 3.0, rect.center().y),
            Vec2::splat(CLOSE),
        );
        let close = closable.then(|| {
            let close = ui.interact(close_rect, tab_id(open.tab).with("close"), Sense::click());
            close.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Close {label}")));
            close.hint("Close the tab (Ctrl+W, middle-click)")
        });
        let number = index + 1;
        let response = response.hint_with(|| {
            let key = keys(open.tab);
            let number = if number <= 8 {
                format!("Ctrl+{number}")
            } else {
                "Ctrl+9 for the last tab".to_owned()
            };
            let mark = if plays {
                " It plays now."
            } else if open.agent {
                " An agent opened it."
            } else {
                ""
            };
            format!(
                "{label} ({number}{key}). Ctrl+Tab goes to the next tab. Drag to change the \
                 order. Right-click for the tab menu.{mark}"
            )
        });
        paint_tab(ui, rect, open.tab, label, selected, response.hovered());
        if plays {
            paint_play_mark(ui, rect);
        }
        if let Some(close) = &close {
            paint_close(ui, close_rect, close.hovered(), selected);
        }
        if open.agent {
            super::agents::paint_mark(ui.painter(), rect.shrink2(vec2(2.0, 1.0)));
        }
        let mut op = None;
        response.context_menu(|ui| op = tab_menu(ui, index, self.open.len(), closable));
        let rested = !selected && drag_rests_on(ui, rect, tab_id(open.tab));
        if close.is_some_and(|close| close.clicked()) || (closable && response.middle_clicked()) {
            op = Some(Op::Close(index));
        } else if response.clicked() || response.dragged() || rested {
            op = op.or(Some(Op::Activate(index)));
        }
        (rect, op)
    }

    /// Show the "»" button with the tabs that do not fit.
    fn overflow_menu(&self, ui: &mut Ui, shown: &[usize], labels: &[String]) -> Option<Op> {
        let mut op = None;
        ui.menu_button("»", |ui| {
            for (index, label) in labels.iter().enumerate() {
                if !shown.contains(&index) && ui.button(label).clicked() {
                    op = Some(Op::Activate(index));
                    ui.close();
                }
            }
        })
        .response
        .hint("The tabs that do not fit");
        op
    }

    /// Do a change of the tab bar. Give the tab that becomes active.
    fn apply(&mut self, op: Op, active: ViewTab) -> Option<ViewTab> {
        match op {
            Op::Activate(index) => Some(self.open[index].tab),
            Op::Close(index) => {
                let tab = self.open[index].tab;
                self.close(tab)
            }
            Op::CloseOthers(index) => {
                let keep = self.open[index].tab;
                self.close_others(keep);
                (!self.contains(active)).then_some(keep)
            }
            Op::Move(from, to) => {
                self.move_tab(from, to);
                None
            }
        }
    }
}

/// Give the tab of the clip editor of a clip.
pub fn clip_tab(clip: ClipRef) -> ViewTab {
    match clip {
        ClipRef::Timeline(id) => ViewTab::TimelineClip(id),
        ClipRef::Slot(track, scene) => ViewTab::SlotClip(track, scene),
    }
}

/// Give the clip of a clip editor tab, or `None` for another tab.
pub fn tab_clip(tab: ViewTab) -> Option<ClipRef> {
    match tab {
        ViewTab::TimelineClip(id) => Some(ClipRef::Timeline(id)),
        ViewTab::SlotClip(track, scene) => Some(ClipRef::Slot(track, scene)),
        _ => None,
    }
}

/// Tell if a drag of an item rested on `rect` for [`DRAG_REST`] seconds.
/// `id` keeps the start time of the rest in the egui memory.
fn drag_rests_on(ui: &Ui, rect: Rect, id: egui::Id) -> bool {
    let ctx = ui.ctx();
    let key = id.with("drag rest");
    let over = egui::DragAndDrop::has_any_payload(ctx)
        && ctx.pointer_hover_pos().is_some_and(|p| rect.contains(p));
    if !over {
        ctx.data_mut(|d| d.remove::<f64>(key));
        return false;
    }
    let now = ui.input(|i| i.time);
    let since = ctx.data_mut(|d| *d.get_temp_mut_or(key, now));
    if now - since >= DRAG_REST {
        ctx.data_mut(|d| d.remove::<f64>(key));
        return true;
    }
    // No input comes while the pointer rests: ask for the frame of the end.
    ctx.request_repaint_after(std::time::Duration::from_secs_f64(
        DRAG_REST - (now - since),
    ));
    false
}

/// The ID of a tab: the same in each frame, also after a move.
fn tab_id(tab: ViewTab) -> egui::Id {
    egui::Id::unique(("view tab", tab))
}

/// Give the width of a tab with all of its name, from [`MIN_TAB_WIDTH`] to [`MAX_TAB_WIDTH`].
fn natural_width(ui: &Ui, label: &str, font: &FontId, tab: ViewTab) -> f32 {
    let text = ui.fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(label.to_owned(), font.clone(), Color32::WHITE)
            .size()
            .x
    });
    let close = if tab.is_main() { 0.0 } else { CLOSE + 2.0 };
    (2.0 * TAB_PAD + icon_width(tab) + text + close + play_width(tab))
        .clamp(MIN_TAB_WIDTH, MAX_TAB_WIDTH)
}

/// Give the room of the ▶ of a tab: only the arrangement and the grid can play.
fn play_width(tab: ViewTab) -> f32 {
    match tab {
        ViewTab::Session | ViewTab::Arrangement => PLAY_MARK,
        _ => 0.0,
    }
}

/// Paint the ▶ of the view that plays, at the right end of its tab.
fn paint_play_mark(ui: &Ui, rect: Rect) {
    let center = pos2(
        rect.right() - TAB_PAD / 2.0 - PLAY_MARK / 2.0,
        rect.center().y,
    );
    let points = [(-3.5, -4.5), (4.5, 0.0), (-3.5, 4.5)].map(|(x, y)| center + vec2(x, y));
    let color = super::theme::Palette::of_ui(ui).playhead;
    let mark = egui::Shape::convex_polygon(points.to_vec(), color, Stroke::NONE);
    ui.painter().add(mark);
}

/// Give the room of the icon of a tab and the space after it. A clip tab has
/// the "✎" in its name instead.
fn icon_width(tab: ViewTab) -> f32 {
    if tab_clip(tab).is_some() {
        0.0
    } else {
        ICON + 5.0
    }
}

/// Give the indices of the tabs that fit into `room` and their largest
/// width. All tabs get narrower down to [`MIN_TAB_WIDTH`]. Below it, the
/// first tabs show with room for the "»" button, and the active tab replaces
/// the last shown tab if it is not among them.
fn fit(natural: &[f32], room: f32, active: usize) -> (Vec<usize>, f32) {
    let count = natural.len();
    let gaps = TAB_GAP * count.saturating_sub(1) as f32;
    if natural.iter().sum::<f32>() + gaps <= room {
        return ((0..count).collect(), MAX_TAB_WIDTH);
    }
    let even = (room - gaps) / count as f32;
    if even >= MIN_TAB_WIDTH {
        return ((0..count).collect(), even);
    }
    let fits = ((room - OVERFLOW_WIDTH + TAB_GAP) / (MIN_TAB_WIDTH + TAB_GAP)).floor();
    let fits = (fits.max(1.0) as usize).min(count);
    let mut shown: Vec<usize> = (0..fits).collect();
    if active >= fits {
        shown[fits - 1] = active;
    }
    (shown, MIN_TAB_WIDTH)
}

/// Show the tab menu and give the change that the user chose.
fn tab_menu(ui: &mut Ui, index: usize, count: usize, closable: bool) -> Option<Op> {
    let mut op = None;
    let mut item =
        |ui: &mut Ui, enabled: bool, text: &str, keys: Option<KeyCommand>, chosen: Op| {
            if ui.add_enabled(enabled, menu_button(text, keys)).clicked() {
                op = Some(chosen);
                ui.close();
            }
        };
    item(
        ui,
        closable,
        "Close",
        Shortcut::CloseTab.into(),
        Op::Close(index),
    );
    item(ui, true, "Close other tabs", None, Op::CloseOthers(index));
    ui.separator();
    item(
        ui,
        index > 0,
        "Move to the left",
        None,
        Op::Move(index, index.saturating_sub(1)),
    );
    item(
        ui,
        index + 1 < count,
        "Move to the right",
        None,
        Op::Move(index, index + 1),
    );
    op
}

/// The fill of the tab bar: a little darker than the panel, so the active
/// tab with the panel color stands out and joins the panel under it.
pub fn bar_fill(visuals: &egui::Visuals) -> Color32 {
    let part = if visuals.dark_mode { 0.4 } else { 0.1 };
    visuals.panel_fill.lerp_to_gamma(Color32::BLACK, part)
}

/// Paint the frame, the icon and the name of a tab.
fn paint_tab(ui: &Ui, rect: Rect, tab: ViewTab, label: &str, selected: bool, hovered: bool) {
    let visuals = ui.visuals();
    let painter = ui.painter();
    let corners = CornerRadius {
        nw: CORNER,
        ne: CORNER,
        sw: 0,
        se: 0,
    };
    let stroke = line_light::stroke(ui);
    let bar = bar_fill(visuals);
    let fill = if selected {
        visuals.panel_fill
    } else if hovered {
        bar.lerp_to_gamma(visuals.panel_fill, 0.6)
    } else {
        bar.lerp_to_gamma(visuals.panel_fill, 0.3)
    };
    // The active tab goes one point down over the line under the bar: no
    // line between the tab and the panel.
    let frame = if selected {
        rect.with_max_y(rect.max.y + 1.0)
    } else {
        rect
    };
    painter.rect(frame, corners, fill, stroke, StrokeKind::Inside);
    if selected {
        let bottom = Rect::from_min_max(
            pos2(frame.left() + 1.0, frame.bottom() - 2.0),
            pos2(frame.right() - 1.0, frame.bottom()),
        );
        painter.rect_filled(bottom, 0.0, fill);
    }
    let text_color = if selected {
        visuals.strong_text_color()
    } else if hovered {
        visuals.text_color()
    } else {
        visuals.weak_text_color()
    };
    let icon = Rect::from_center_size(
        pos2(rect.left() + TAB_PAD + ICON / 2.0, rect.center().y),
        Vec2::splat(ICON),
    );
    paint_icon(painter, icon, tab, text_color);
    let closable = !tab.is_main();
    let text_left = rect.left() + TAB_PAD + icon_width(tab);
    let end = if closable {
        CLOSE + 2.0
    } else {
        play_width(tab)
    };
    let text_right = rect.right() - TAB_PAD - end;
    let galley = egui::WidgetText::from(label).into_galley(
        ui,
        Some(TextWrapMode::Truncate),
        (text_right - text_left).max(0.0),
        egui::TextStyle::Button,
    );
    let at = pos2(text_left, rect.center().y - galley.size().y / 2.0);
    painter.galley(at, galley, text_color);
}

/// Paint the close mark of a tab: an "×", on a round field under the pointer.
fn paint_close(ui: &Ui, rect: Rect, hovered: bool, selected: bool) {
    let visuals = ui.visuals();
    let painter = ui.painter();
    if hovered {
        painter.rect_filled(rect, 3.0, visuals.widgets.hovered.weak_bg_fill);
    }
    let color = if hovered || selected {
        visuals.text_color()
    } else {
        visuals.weak_text_color()
    };
    let half = 3.5;
    let center = rect.center();
    let stroke = Stroke::new(1.4, color);
    painter.line_segment(
        [center + vec2(-half, -half), center + vec2(half, half)],
        stroke,
    );
    painter.line_segment(
        [center + vec2(-half, half), center + vec2(half, -half)],
        stroke,
    );
}

/// Paint the icon of a tab in `rect`: slots for the Session view, clips on
/// lanes for the Arrangement view, faders for the mixer, linked boxes for a
/// device chain, the agent dot for the agent panel. A clip tab has none.
fn paint_icon(painter: &egui::Painter, rect: Rect, tab: ViewTab, color: Color32) {
    let at = |x: f32, y: f32| rect.min + vec2(x, y) * (rect.width() / 12.0);
    let block = |x0: f32, y0: f32, x1: f32, y1: f32| {
        painter.rect_filled(Rect::from_min_max(at(x0, y0), at(x1, y1)), 1.0, color);
    };
    let stroke = Stroke::new(1.3, color);
    match tab {
        ViewTab::Session => {
            for (x, y) in [(0.0, 0.0), (6.5, 0.0), (0.0, 4.5), (6.5, 4.5), (0.0, 9.0)] {
                block(x, y, x + 5.5, y + 3.0);
            }
        }
        ViewTab::Arrangement => {
            block(0.0, 0.5, 7.0, 3.0);
            block(3.0, 4.75, 12.0, 7.25);
            block(1.0, 9.0, 9.0, 11.5);
        }
        ViewTab::Mixer => {
            for (x, knob) in [(2.0, 7.5), (6.0, 2.5), (10.0, 5.5)] {
                painter.line_segment([at(x, 0.0), at(x, 12.0)], stroke);
                block(x - 1.75, knob - 1.25, x + 1.75, knob + 1.25);
            }
        }
        ViewTab::TimelineClip(_) | ViewTab::SlotClip(..) => {}
        ViewTab::Devices(_) => {
            block(0.0, 3.0, 4.5, 9.0);
            block(7.5, 3.0, 12.0, 9.0);
            painter.line_segment([at(4.5, 6.0), at(7.5, 6.0)], stroke);
        }
        ViewTab::Agent => {
            painter.circle_filled(rect.center(), rect.width() * 0.4, super::agents::MARK_COLOR);
        }
        ViewTab::Patch(_) => {
            // Two modules and a cable between them.
            block(0.0, 1.0, 4.5, 5.0);
            block(7.5, 7.0, 12.0, 11.0);
            painter.line_segment([at(4.5, 3.0), at(7.5, 9.0)], stroke);
        }
    }
}

/// Paint the line under the tab bar, from the left to the right end of `rect`.
pub fn paint_bar_line(ui: &Ui, rect: Rect) {
    let stroke = line_light::stroke(ui);
    ui.painter()
        .hline(rect.x_range(), rect.bottom() - stroke.width / 2.0, stroke);
}

/// The text of a tab for the "»" menu and the tests: the label, or a name of
/// the kind for an empty label.
pub fn fallback_label(tab: ViewTab) -> &'static str {
    match tab {
        ViewTab::Session => "Session",
        ViewTab::Arrangement => "Arrangement",
        ViewTab::Mixer => "Mixer",
        ViewTab::TimelineClip(_) | ViewTab::SlotClip(..) => "✎ Clip",
        ViewTab::Devices(_) => "Devices",
        ViewTab::Agent => "Agent",
        ViewTab::Patch(_) => "Patch",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sounder_model::{ChannelTarget, ClipId, TrackId};

    fn tabs(extra: &[ViewTab]) -> Tabs {
        let mut saved = ViewTab::MAIN.to_vec();
        saved.extend_from_slice(extra);
        Tabs::new(&saved, true)
    }

    #[test]
    fn the_main_views_are_always_open_and_extras_need_the_same_project() {
        let clip = ViewTab::TimelineClip(ClipId(4));
        let tabs = Tabs::new(&[clip, ViewTab::Mixer], true);
        let list: Vec<ViewTab> = tabs.list().collect();
        assert_eq!(
            list,
            [clip, ViewTab::Mixer, ViewTab::Session, ViewTab::Arrangement]
        );
        let tabs = Tabs::new(&[clip, ViewTab::Mixer], false);
        assert!(!tabs.contains(clip));
        assert_eq!(tabs.list().count(), 3);
    }

    #[test]
    fn close_gives_the_left_tab_and_main_views_do_not_close() {
        let clip = ViewTab::SlotClip(TrackId(1), 0);
        let devices = ViewTab::Devices(ChannelTarget::Master);
        let mut tabs = tabs(&[clip, devices]);
        tabs.set_active(devices, false);
        assert_eq!(tabs.close(ViewTab::Session), None);
        assert_eq!(tabs.close(devices), Some(clip));
        assert_eq!(tabs.extra(), None);
        assert_eq!(tabs.close(clip), None, "an inactive tab closes alone");
        assert_eq!(tabs.take_changed().map(|l| l.len()), Some(3));
        assert_eq!(tabs.take_changed(), None);
    }

    #[test]
    fn next_and_nth_go_around_like_a_browser() {
        let clip = ViewTab::TimelineClip(ClipId(1));
        let tabs = tabs(&[clip]);
        assert_eq!(tabs.next(ViewTab::Session, 1), ViewTab::Arrangement);
        assert_eq!(tabs.next(clip, 1), ViewTab::Session);
        assert_eq!(tabs.next(ViewTab::Session, -1), clip);
        assert_eq!(tabs.nth(2), Some(ViewTab::Arrangement));
        assert_eq!(tabs.nth(5), None);
        assert_eq!(tabs.nth(9), Some(clip));
        assert_eq!(tabs.nth(0), None);
    }

    #[test]
    fn retarget_changes_the_tab_or_activates_an_open_one() {
        let a = ViewTab::TimelineClip(ClipId(1));
        let b = ViewTab::TimelineClip(ClipId(2));
        let c = ViewTab::TimelineClip(ClipId(3));
        let mut tabs = tabs(&[a, b]);
        tabs.set_active(a, false);
        tabs.retarget(a, b);
        assert_eq!(tabs.extra(), Some(b));
        assert!(tabs.contains(a));
        tabs.retarget(b, c);
        assert_eq!(tabs.extra(), Some(c));
        assert!(!tabs.contains(b));
    }

    #[test]
    fn retain_closes_gone_tabs_and_gives_the_main_view_back() {
        let a = ViewTab::TimelineClip(ClipId(1));
        let mut tabs = tabs(&[a]);
        tabs.set_active(a, true);
        tabs.retain(|_| false);
        assert_eq!(tabs.extra(), None);
        assert_eq!(tabs.list().count(), 3);
    }

    #[test]
    fn narrow_room_shrinks_the_tabs_then_hides_the_rest() {
        let natural = [100.0; 6];
        let (shown, width) = fit(&natural, 1000.0, 0);
        assert_eq!((shown.len(), width), (6, MAX_TAB_WIDTH));
        let (shown, width) = fit(&natural, 500.0, 0);
        assert_eq!(shown.len(), 6);
        assert!((MIN_TAB_WIDTH..100.0).contains(&width), "{width}");
        let (shown, width) = fit(&natural, 250.0, 5);
        assert_eq!(width, MIN_TAB_WIDTH);
        assert_eq!(shown, [0, 1, 5], "the active tab stays in view");
    }
}
