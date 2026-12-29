//! The source rail of the Mod kit (D106): one column at the left of the
//! page area of a synth panel with the modulation sources of the synth.
//!
//! - The sources are in groups by kind, each with the color of
//!   [`mod_colors::kit`], a painted icon, the name, a mini-meter of the live
//!   value and the number of routes.
//! - Drag a source onto a knob: a new route modulates the knob with 50 %.
//! - Click a source to arm it: the knobs that take a route get a halo, a
//!   click on a knob makes the route. `Esc` or a second click disarms.
//! - A new route opens the depth mode of the knob ([`super::mod_card`]).
//! - Right-click a source: its routes, `Remove all routes` and `Edit...`.
//! - A kit without a route shows a hint under the sources.
//! - The fold button makes the rail a strip of color dots. A narrow panel
//!   shows the button `Sources ⏷` in the tab row in place of the rail.
//!
//! All colors of the rail come from [`RailColors`] and [`mod_colors::kit`].

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Id, Key, LayerId, Order, Rect, Response, RichText,
    Sense, Shape, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use sounder_modkit::lfo::LfoMode;
use sounder_modkit::source::SOURCE_COUNT;
use sounder_modkit::{Source, Target};

use super::actions::Action;
use super::info::Hint;
use super::mod_colors;
use super::mod_kit::{Editor, KitSource, KitView, editor_id, env_level, route_controls};
use crate::controller::mods::ModOwner;

/// The width of the open rail in points.
const RAIL_WIDTH: f32 = 88.0;

/// The width of the folded rail in points.
const RAIL_FOLDED: f32 = 20.0;

/// A page area narrower than this shows the button `Sources ⏷` in place of the rail.
const RAIL_MIN_PANEL: f32 = 560.0;

/// The lowest height of the rail in points, if the panel has the room.
const RAIL_MIN_HEIGHT: f32 = 200.0;

/// The height of the cell of a source in points.
const CELL_HEIGHT: f32 = 15.0;

/// The highest rail in the popup of [`sources_button`] in points.
const POPUP_HEIGHT: f32 = 420.0;

/// The hover text of the button that shows all sources.
const MORE_HINT: &str = "Show all sources of the synth";

/// The hover text of the button that shows the most used sources.
const LESS_HINT: &str = "Show the sources in use and the next one of each kind";

/// The text under the sources until the kit has a route.
const FIRST_USE_HINT: &str = "Drag a source onto a knob.";

/// The size of a source icon in points.
const ICON: f32 = 10.0;

/// The look of the rail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rail {
    /// Open: the icons, names, meters and route counts.
    Full,
    /// Folded: a strip of color dots.
    Icons,
}

/// The kinds of sources: the groups of the rail in their order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Lfo,
    Env,
    Macro,
    Lane,
    /// The keys and the controllers: velocity, key, wheels, pressure.
    Controller,
    /// The note and random sources.
    Note,
    Follower,
}

/// Give the kind of `source`.
fn kind(source: Source) -> Kind {
    match source {
        Source::Lfo(_) => Kind::Lfo,
        Source::Env(_) => Kind::Env,
        Source::Macro(_) => Kind::Macro,
        Source::Lane(_) => Kind::Lane,
        Source::Random | Source::Voice | Source::NoteOn | Source::NoteOff => Kind::Note,
        Source::Follower => Kind::Follower,
        _ => Kind::Controller,
    }
}

/// The colors of the rail apart from the source colors. The skins change them here.
struct RailColors {
    fill: Color32,
    rule: Color32,
    text: Color32,
    weak: Color32,
    hover: Color32,
}

impl RailColors {
    fn of(ui: &Ui) -> Self {
        let visuals = ui.visuals();
        Self {
            fill: visuals.faint_bg_color,
            rule: visuals.widgets.noninteractive.bg_stroke.color,
            text: visuals.text_color(),
            weak: visuals.weak_text_color(),
            hover: visuals.widgets.hovered.weak_bg_fill,
        }
    }
}

/// Give the ID of the armed source (one for all panels).
fn armed_id() -> Id {
    Id::unique("kit armed source")
}

/// Give the source that the user armed in the rail of the kit of `owner`, or `None`.
pub fn armed(ctx: &egui::Context, owner: ModOwner) -> Option<Source> {
    ctx.data(|d| d.get_temp::<Option<(ModOwner, Source)>>(armed_id()))
        .flatten()
        .filter(|(armed, _)| *armed == owner)
        .map(|(_, source)| source)
}

/// Arm `source` of the kit of `owner`: a click on a knob then makes a route.
pub fn arm(ctx: &egui::Context, owner: ModOwner, source: Source) {
    ctx.data_mut(|d| d.insert_temp(armed_id(), Some((owner, source))));
}

/// Disarm the armed source.
pub fn disarm(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(armed_id(), None::<(ModOwner, Source)>));
}

/// Give the name and the color of the source that the user drags or that waits for a
/// click on a knob, or `None`.
pub(super) fn held_source(ui: &Ui, view: &KitView<'_>) -> Option<(&'static str, egui::Color32)> {
    let dragged = egui::DragAndDrop::payload::<KitSource>(ui.ctx()).map(|source| source.0);
    let source = dragged.or_else(|| armed(ui.ctx(), view.owner))?;
    Some((view.name(source), mod_colors::kit(ui.visuals(), source)))
}

/// Give the ID of the fold state of the rail of `owner`.
fn folded_id(owner: ModOwner) -> Id {
    Id::unique(("kit rail folded", owner))
}

/// Fold (`true`) or open the rail of the kit of `owner`.
pub fn set_folded(ctx: &egui::Context, owner: ModOwner, folded: bool) {
    ctx.data_mut(|d| d.insert_temp(folded_id(owner), folded));
}

/// Give the ID of the request to show the settings of a source of `owner` (`Edit...`).
fn edit_id(owner: ModOwner) -> Id {
    Id::unique(("kit rail edit", owner))
}

/// Take the source of the kit of `owner` whose settings the user asked for
/// (see [`open_editor`]) since the last call.
pub fn take_edit(ui: &Ui, owner: ModOwner) -> Option<Source> {
    ui.data_mut(|d| d.remove_temp::<Source>(edit_id(owner)))
}

/// Give the editor of `source` on the Mod page, or `None` for a source that is
/// not a modulator of the kit.
fn kit_editor(view: &KitView<'_>, source: Source) -> Option<Editor> {
    let kit = view.place.kit;
    match source {
        Source::Lfo(n) => usize::from(n).checked_sub(kit.first_lfo).map(Editor::Lfo),
        Source::Env(n) => usize::from(n)
            .checked_sub(kit.first_envelope)
            .map(Editor::Env),
        Source::Lane(n) => Some(Editor::Lane(usize::from(n))),
        _ => None,
    }
}

/// Tell if the panel can show the settings of `source`: a kit modulator, or an
/// LFO or an envelope of the synth itself. A synth in a rack chain has no pages.
pub fn has_editor(view: &KitView<'_>, source: Source) -> bool {
    kit_editor(view, source).is_some()
        || matches!(view.owner, ModOwner::Track(_))
            && matches!(source, Source::Lfo(_) | Source::Env(_))
}

/// Ask for the page with the settings of `source`: the Mod page for a kit
/// modulator (a new one goes into the patch), else a page of the synth.
pub fn open_editor(
    ctx: &egui::Context,
    view: &KitView<'_>,
    source: Source,
    actions: &mut Vec<Action>,
) {
    if let Some(editor) = kit_editor(view, source) {
        let missing = match editor {
            Editor::Lfo(n) => n >= view.mods().lfos.len(),
            Editor::Env(n) => n >= view.mods().envelopes.len(),
            Editor::Lane(n) => n >= view.mods().lanes.len(),
        };
        if missing {
            view.edit(actions, |m| view.place.kit.add_modulators(m, source));
        }
        ctx.data_mut(|d| d.insert_temp(editor_id(view.owner), editor));
    }
    ctx.data_mut(|d| d.insert_temp(edit_id(view.owner), source));
}

/// Show the page area of a synth panel: the rail at the left and `page` at
/// the right. Without a kit `page` takes all the area. A page area narrower
/// than [`RAIL_MIN_PANEL`] has no rail: `page` then gets `true` and shows
/// [`sources_button`] in its tab row.
pub fn with_rail(
    ui: &mut Ui,
    view: Option<&KitView<'_>>,
    actions: &mut Vec<Action>,
    page: impl FnOnce(&mut Ui, &mut Vec<Action>, bool),
) {
    let Some(view) = view else {
        page(ui, actions, false);
        return;
    };
    if armed(ui.ctx(), view.owner).is_some() && ui.input(|i| i.key_pressed(Key::Escape)) {
        disarm(ui.ctx());
    }
    if ui.available_width() < RAIL_MIN_PANEL {
        page(ui, actions, true);
        return;
    }
    // The rail scrolls in the height of the page of the last frame, but a short page must not
    // hide its sources.
    let height_id = Id::unique(("kit rail height", view.owner));
    let height = ui.data(|d| d.get_temp::<f32>(height_id)).unwrap_or(0.0);
    let height = height.max(RAIL_MIN_HEIGHT);
    ui.horizontal_top(|ui| {
        // Not lower than the panel shows: the end of the rail stays in view.
        let shown = ui.clip_rect().bottom() - ui.cursor().top();
        source_rail(ui, view, height.min(shown.max(0.0)), actions);
        let shown = ui.vertical(|ui| page(ui, actions, false)).response.rect;
        ui.data_mut(|d| d.insert_temp(height_id, shown.height()));
    });
}

/// Show the button `Sources ⏷` that opens the rail in a popup, for a narrow panel.
pub fn sources_button(ui: &mut Ui, view: &KitView<'_>, actions: &mut Vec<Action>) {
    let button = ui
        .button("Sources ⏷")
        .hint("The modulation sources: drag one onto a knob, or click it and then a knob");
    egui::Popup::menu(&button)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| rail_body(ui, view, Rail::Full, false, POPUP_HEIGHT, actions));
}

/// Show the source rail of the kit of `view`, open or folded as the user
/// left it. The sources scroll in `height` points.
pub fn source_rail(ui: &mut Ui, view: &KitView<'_>, height: f32, actions: &mut Vec<Action>) {
    let folded = ui
        .data(|d| d.get_temp::<bool>(folded_id(view.owner)))
        .unwrap_or(false);
    let rail = if folded { Rail::Icons } else { Rail::Full };
    rail_body(ui, view, rail, true, height, actions);
}

/// Show the rail in the look `rail` in `height` points. `foldable` shows the fold button.
fn rail_body(
    ui: &mut Ui,
    view: &KitView<'_>,
    rail: Rail,
    foldable: bool,
    height: f32,
    actions: &mut Vec<Action>,
) {
    let colors = RailColors::of(ui);
    let width = match rail {
        Rail::Full => RAIL_WIDTH,
        Rail::Icons => RAIL_FOLDED,
    };
    let more_id = Id::unique(("kit rail more", view.owner));
    let all = ui.data(|d| d.get_temp::<bool>(more_id)).unwrap_or(false);
    let layout = egui::Layout::top_down(egui::Align::Min);
    ui.allocate_ui_with_layout(vec2(width, height), layout, |ui| {
        egui::Frame::new()
            .fill(colors.fill)
            .corner_radius(3.0)
            .inner_margin(2.0)
            .show(ui, |ui| {
                let inner = width - 4.0;
                ui.set_width(inner);
                ui.spacing_mut().item_spacing.y = 1.0;
                header(ui, view.owner, rail, foldable, &colors);
                let hint = (rail == Rail::Full && view.mods().routes.is_empty())
                    .then(|| first_use_hint(ui, inner, &colors));
                let hint_height = hint.as_ref().map_or(0.0, |hint| hint.size().y + 10.0);
                // A bar over the cells: a solid one makes the rail wider and
                // moves the page when the cells stop to fit.
                ui.spacing_mut().scroll = egui::style::ScrollStyle::floating();
                let cells_height = (height - CELL_HEIGHT - 6.0).max(CELL_HEIGHT * 4.0);
                egui::ScrollArea::vertical()
                    .id_salt(("kit rail", view.owner))
                    .max_height((cells_height - hint_height).max(CELL_HEIGHT * 4.0))
                    .show(ui, |ui| {
                        ui.set_width(inner);
                        cells(ui, view, rail, all, &colors, actions);
                        more_button(ui, rail, all, more_id);
                    });
                if let Some(hint) = hint {
                    rule(ui, inner, &colors);
                    ui.label(hint);
                }
            });
    });
}

/// Lay out the hint for a kit without a route in `width` points. The rail
/// makes room for it under the cells: the rail and the page keep their size.
fn first_use_hint(ui: &Ui, width: f32, colors: &RailColors) -> std::sync::Arc<egui::Galley> {
    ui.painter().layout(
        FIRST_USE_HINT.to_owned(),
        super::small_font(ui.style()),
        colors.text,
        width,
    )
}

/// Show the cells of the sources, a thin rule between two groups.
fn cells(
    ui: &mut Ui,
    view: &KitView<'_>,
    rail: Rail,
    all: bool,
    colors: &RailColors,
    actions: &mut Vec<Action>,
) {
    let counts = route_counts(view);
    let armed = armed(ui.ctx(), view.owner);
    let mut last = None;
    for source in shown_sources(view, all) {
        let group = kind(source);
        if last.is_some_and(|k| k != group) {
            rule(ui, ui.available_width(), colors);
        }
        last = Some(group);
        let cell = Cell {
            source,
            routes: counts[source.index()],
            meter: live_value(view, source),
            armed: armed == Some(source),
        };
        cell.show(ui, view, rail, colors, actions);
    }
}

/// Show the button that shows all sources or only the most used ones.
fn more_button(ui: &mut Ui, rail: Rail, all: bool, id: Id) {
    let (text, hint) = match (all, rail) {
        (false, Rail::Full) => ("+ more…", MORE_HINT),
        (true, Rail::Full) => ("− less", LESS_HINT),
        (false, Rail::Icons) => ("+", MORE_HINT),
        (true, Rail::Icons) => ("−", LESS_HINT),
    };
    if ui
        .add(egui::Button::new(RichText::new(text).small()).frame(false))
        .hint(hint)
        .clicked()
    {
        ui.data_mut(|d| d.insert_temp(id, !all));
    }
}

/// Show the title of the rail and its fold button.
fn header(ui: &mut Ui, owner: ModOwner, rail: Rail, foldable: bool, colors: &RailColors) {
    ui.horizontal(|ui| {
        if rail == Rail::Full {
            ui.label(RichText::new("SOURCES").small().color(colors.weak));
        }
        if !foldable {
            return;
        }
        let (text, hint, fold) = match rail {
            Rail::Full => ("◂", "Fold the rail to a strip of color dots", true),
            Rail::Icons => (
                "▸",
                "Open the rail: the names, meters and route counts",
                false,
            ),
        };
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add(egui::Button::new(RichText::new(text).small()).frame(false))
                .hint(hint)
                .clicked()
            {
                set_folded(ui.ctx(), owner, fold);
            }
        });
    });
}

/// Paint the thin rule between two groups.
fn rule(ui: &mut Ui, width: f32, colors: &RailColors) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 3.0), Sense::hover());
    let y = rect.center().y;
    ui.painter().line_segment(
        [pos2(rect.left() + 2.0, y), pos2(rect.right() - 2.0, y)],
        Stroke::new(1.0, colors.rule),
    );
}

/// Give the number of routes of each source (by [`Source::index`]).
fn route_counts(view: &KitView<'_>) -> [u8; SOURCE_COUNT] {
    let mut counts = [0u8; SOURCE_COUNT];
    for route in &view.mods().routes {
        let count = &mut counts[route.source.index()];
        *count = count.saturating_add(1);
    }
    counts
}

/// Give the sources of the rail in group order. `all` gives all sources of
/// the synth, else the kit modulators that exist and the next one of each
/// kind, two macros and the most used controllers, and each source with a route.
fn shown_sources(view: &KitView<'_>, all: bool) -> Vec<Source> {
    let kit = view.place.kit;
    let mods = view.mods();
    let lfos = kit.first_lfo + mods.lfos.len();
    let envelopes = kit.first_envelope + mods.envelopes.len();
    let lanes = mods.lanes.len();
    let used = |source: Source| mods.routes.iter().any(|r| r.source == source);
    let shown = |source: Source| {
        all || used(source)
            || match source {
                Source::Lfo(n) => usize::from(n) <= lfos,
                Source::Env(n) => usize::from(n) <= envelopes,
                Source::Lane(n) => usize::from(n) <= lanes,
                Source::Macro(n) => n < 2,
                other => matches!(
                    other,
                    Source::Velocity | Source::Key | Source::ModWheel | Source::Aftertouch
                ),
            }
    };
    let mut sources: Vec<Source> = kit.sources().filter(|s| shown(*s)).collect();
    // A stable sort: the sources of a group keep their index order.
    sources.sort_by_key(|s| kind(*s));
    sources
}

/// Give the short name of `source` for the open rail (the tooltip has the full name).
fn short_name(view: &KitView<'_>, source: Source) -> &'static str {
    match source {
        Source::ReleaseVelocity => "Rel vel",
        Source::NotePressure => "Pressure",
        Source::NoteSlide => "Slide",
        Source::NoteBend => "Note bend",
        Source::PitchBend => "Bend",
        Source::ModWheel => "Wheel",
        Source::Aftertouch => "Aftertch",
        Source::Velocity => "Velocity",
        other => view.name(other),
    }
}

/// Give the live value of `source` for the newest note: 0 to 1, or -1 to 1
/// for a bipolar source. `None` for a source that the window cannot know:
/// the envelopes of the synth itself, the controllers and the others. The
/// LFOs, the kit envelopes and the key come from the note times that the
/// engine reports (see [`super::synth_voices::Voices`]).
pub(super) fn live_value(view: &KitView<'_>, source: Source) -> Option<f32> {
    let voices = view.voices.as_ref()?;
    let kit = view.place.kit;
    let mods = view.mods();
    let note = voices.newest();
    match source {
        Source::Key => note.map(|n| ((f32::from(n.pitch) - 64.0) / 63.0).clamp(-1.0, 1.0)),
        Source::Env(n) => {
            let env = mods
                .envelopes
                .get(usize::from(n).checked_sub(kit.first_envelope)?)?;
            let note = note?;
            let level = match note.off {
                None => env_level(env, note.on, f32::MAX),
                Some(off) => env_level(env, note.on, (note.on - off).max(0.0)),
            };
            Some(level)
        }
        Source::Lfo(n) if usize::from(n) < kit.first_lfo => {
            view.own_lfos.get(usize::from(n)).copied().flatten()
        }
        Source::Lfo(n) => {
            let lfo = mods.lfos.get(usize::from(n) - kit.first_lfo)?;
            let note = note?;
            let settings = lfo.settings;
            let (time, tempo) = voices.clock();
            let hz = if settings.sync > 0.0 {
                tempo as f32 / 60.0 / settings.sync
            } else {
                settings.rate
            };
            // A free LFO runs on the window clock, the others start at the note.
            let seconds = match settings.mode {
                LfoMode::Free => time as f32,
                _ => (note.on - settings.delay).max(0.0),
            };
            let phase = (settings.phase + seconds * hz).rem_euclid(1.0);
            Some(sounder_modkit::lfo::Shape::new(&lfo.points).value_at(phase.min(0.999_9)))
        }
        _ => None,
    }
}

/// The cell of one source in the rail.
struct Cell {
    source: Source,
    routes: u8,
    meter: Option<f32>,
    armed: bool,
}

impl Cell {
    /// Show the cell: paint it, take the click, the drag and the right-click.
    fn show(
        &self,
        ui: &mut Ui,
        view: &KitView<'_>,
        rail: Rail,
        colors: &RailColors,
        actions: &mut Vec<Action>,
    ) {
        let source = self.source;
        let name = view.name(source);
        let size = vec2(ui.available_width(), CELL_HEIGHT);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, name));
        response.dnd_set_drag_payload(KitSource(source));
        if ui.is_rect_visible(rect) {
            self.paint(ui, view, rect, &response, rail, colors);
        }
        if response.dragged() {
            drag_label(ui, &response, source, name);
        }
        if response.clicked() {
            if self.armed {
                disarm(ui.ctx());
            } else {
                arm(ui.ctx(), view.owner, source);
            }
        }
        let response = response.hint_with(|| self.hint(view, name));
        response.context_menu(|ui| menu(ui, view, source, actions));
    }

    /// Paint the cell in `rect`.
    fn paint(
        &self,
        ui: &Ui,
        view: &KitView<'_>,
        rect: Rect,
        response: &Response,
        rail: Rail,
        colors: &RailColors,
    ) {
        let color = mod_colors::kit(ui.visuals(), self.source);
        let painter = ui.painter();
        if self.armed {
            painter.rect_filled(rect, 3.0, color.gamma_multiply(0.3));
            painter.rect_stroke(rect, 3.0, Stroke::new(1.0, color), StrokeKind::Inside);
        } else if response.hovered() {
            painter.rect_filled(rect, 3.0, colors.hover);
        }
        if rail == Rail::Icons {
            let center = rect.center();
            if self.routes > 0 {
                painter.circle_filled(center, 4.0, color);
            } else {
                painter.circle_stroke(center, 3.5, Stroke::new(1.0, color));
            }
            return;
        }
        let icon = Rect::from_center_size(
            pos2(rect.left() + 2.0 + ICON / 2.0, rect.center().y),
            Vec2::splat(ICON),
        );
        paint_icon(ui, icon, kind(self.source), color);
        let text = if self.routes > 0 {
            colors.text
        } else {
            colors.weak
        };
        painter.text(
            pos2(icon.right() + 4.0, rect.center().y),
            Align2::LEFT_CENTER,
            short_name(view, self.source),
            FontId::proportional(11.0),
            text,
        );
        if self.routes > 0 {
            painter.text(
                pos2(rect.right() - 2.0, rect.center().y),
                Align2::RIGHT_CENTER,
                self.routes.to_string(),
                super::small_font(ui.style()),
                color,
            );
        }
        if let Some(value) = self.meter {
            let bar = Rect::from_min_max(
                pos2(rect.right() - 13.0, rect.top() + 2.0),
                pos2(rect.right() - 10.0, rect.bottom() - 2.0),
            );
            painter.rect_filled(bar, 0.0, colors.rule);
            let (from, to): (f32, f32) = if self.source.is_bipolar() {
                (0.5, 0.5 + value.clamp(-1.0, 1.0) * 0.5)
            } else {
                (0.0, value.clamp(0.0, 1.0))
            };
            let y = |part: f32| bar.bottom() - bar.height() * part;
            let fill = Rect::from_x_y_ranges(bar.x_range(), y(from.max(to))..=y(from.min(to)));
            painter.rect_filled(fill, 0.0, color);
        }
    }

    /// Give the hover text: the name, the routes and what the mouse does.
    fn hint(&self, view: &KitView<'_>, name: &str) -> String {
        let targets: Vec<String> = view
            .mods()
            .routes
            .iter()
            .filter(|r| r.source == self.source)
            .map(|r| format!("{} {:+.0} %", target_name(view, r.target), r.amount * 100.0))
            .collect();
        let routes = if targets.is_empty() {
            "No routes.".to_owned()
        } else {
            format!("Routes: {}.", targets.join(", "))
        };
        let action = if self.armed {
            "Click a knob: a new route. Click here or press Esc to disarm."
        } else {
            "Click, then click a knob: a new route with 50 %. Or drag onto a knob."
        };
        format!("{name}. {routes} {action} Right-click: the routes.")
    }
}

/// Paint the source name next to the pointer while the user drags a source.
fn drag_label(ui: &Ui, response: &Response, source: Source, name: &str) {
    let Some(pointer) = ui.ctx().pointer_interact_pos() else {
        return;
    };
    let painter = ui
        .ctx()
        .layer_painter(LayerId::new(Order::Tooltip, response.id));
    let galley =
        painter.layout_no_wrap(name.to_owned(), FontId::proportional(11.0), Color32::BLACK);
    let rect = Rect::from_min_size(pointer + vec2(10.0, 4.0), galley.size()).expand(2.0);
    painter.rect_filled(
        rect,
        CornerRadius::same(3),
        mod_colors::kit(ui.visuals(), source),
    );
    painter.galley(rect.min + vec2(2.0, 2.0), galley, Color32::BLACK);
}

/// Give the name of the target of a route: the parameter or the amount of another route.
fn target_name(view: &KitView<'_>, target: Target) -> String {
    match target {
        Target::Param(param) => view
            .place
            .infos
            .get(usize::from(param))
            .map_or_else(|| "?".to_owned(), |i| i.name.to_owned()),
        Target::Route(other) => format!("Route {} amount", other + 1),
    }
}

/// Show the right-click menu of `source`: its routes, `Remove all routes` and `Edit...`.
fn menu(ui: &mut Ui, view: &KitView<'_>, source: Source, actions: &mut Vec<Action>) {
    ui.label(RichText::new(view.name(source)).strong());
    let routes: Vec<(usize, sounder_modkit::Route)> = view
        .mods()
        .routes
        .iter()
        .enumerate()
        .filter(|(_, r)| r.source == source)
        .map(|(i, r)| (i, *r))
        .collect();
    if routes.is_empty() {
        ui.weak("No routes. Click the source, then a knob.");
    }
    for (index, route) in &routes {
        ui.horizontal(|ui| {
            ui.label(RichText::new(target_name(view, route.target)).small());
            route_controls(ui, view, *index, *route, actions);
        });
    }
    if !routes.is_empty()
        && ui
            .button("Remove all routes")
            .hint("Remove each route of this source")
            .clicked()
    {
        view.edit(actions, |m| {
            while let Some(index) = m.routes.iter().position(|r| r.source == source) {
                m.remove_route(index);
            }
        });
        ui.close();
    }
    if has_editor(view, source)
        && ui
            .button("Edit...")
            .hint("Show the page with the settings of this source")
            .clicked()
    {
        open_editor(ui.ctx(), view, source, actions);
        ui.close();
    }
}

/// Paint the icon of the sources of `kind` in `rect`: 4 to 6 line segments.
fn paint_icon(ui: &Ui, rect: Rect, kind: Kind, color: Color32) {
    let painter = ui.painter();
    let stroke = Stroke::new(1.3, color);
    let at = |x: f32, y: f32| {
        pos2(
            rect.left() + rect.width() * x,
            rect.top() + rect.height() * y,
        )
    };
    let line = |points: &[(f32, f32)]| {
        let points: Vec<_> = points.iter().map(|&(x, y)| at(x, y)).collect();
        painter.add(Shape::line(points, stroke));
    };
    match kind {
        // A sine.
        Kind::Lfo => line(&[
            (0.0, 0.5),
            (0.15, 0.1),
            (0.35, 0.1),
            (0.5, 0.5),
            (0.65, 0.9),
            (0.85, 0.9),
            (1.0, 0.5),
        ]),
        // Attack, decay, sustain and release.
        Kind::Env => line(&[
            (0.0, 1.0),
            (0.2, 0.05),
            (0.45, 0.45),
            (0.75, 0.45),
            (1.0, 1.0),
        ]),
        // A knob with its pointer.
        Kind::Macro => {
            painter.circle_stroke(rect.center(), rect.width() * 0.42, stroke);
            painter.line_segment([rect.center(), at(0.8, 0.2)], stroke);
        }
        // Steps.
        Kind::Lane => line(&[
            (0.0, 0.8),
            (0.33, 0.8),
            (0.33, 0.3),
            (0.66, 0.3),
            (0.66, 0.6),
            (1.0, 0.6),
        ]),
        // A key of a keyboard.
        Kind::Controller => {
            painter.rect_stroke(rect.shrink(1.0), 1.0, stroke, StrokeKind::Inside);
            painter.line_segment([at(0.5, 0.1), at(0.5, 0.9)], stroke);
            painter.line_segment([at(0.3, 0.1), at(0.3, 0.55)], stroke);
            painter.line_segment([at(0.7, 0.1), at(0.7, 0.55)], stroke);
        }
        // A die.
        Kind::Note => {
            painter.rect_stroke(rect.shrink(1.0), 2.0, stroke, StrokeKind::Inside);
            painter.circle_filled(at(0.33, 0.33), 1.0, color);
            painter.circle_filled(at(0.67, 0.67), 1.0, color);
        }
        // The level of the audio.
        Kind::Follower => line(&[
            (0.0, 0.9),
            (0.25, 0.4),
            (0.5, 0.6),
            (0.75, 0.15),
            (1.0, 0.5),
        ]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_groups_follow_the_kinds() {
        assert_eq!(kind(Source::Lfo(2)), Kind::Lfo);
        assert_eq!(kind(Source::ModWheel), Kind::Controller);
        assert_eq!(kind(Source::Velocity), Kind::Controller);
        assert_eq!(kind(Source::NoteOn), Kind::Note);
        assert!(Kind::Lfo < Kind::Env && Kind::Controller < Kind::Note);
    }
}
