//! The mixer: one channel strip for each track, each return track and the master track.
//!
//! All strips have the same parts at the same heights ([`strip`]): the color, the
//! name, the instrument, the routing (one switch for all strips), the effects, the
//! sends, the pan, M, S and ●, the fader with the meter, and the values. The
//! [`Layout`] comes from the size of the area and from the project, so nothing is
//! measured and a scroll moves nothing.
//!
//! The tracks scroll at the left. The return tracks and the master stay at the
//! right. A band with the name of a group is over its tracks.
//!
//! A click on a free place of a strip selects its channel, a double-click also
//! shows its devices. A click on a control does not select. A right-click on a
//! strip opens the menu of the channel, on the empty area it adds a track.

mod bars;
mod routing_rows;
mod strip;

use std::cell::OnceCell;
use std::collections::HashMap;

use eframe::egui::containers::menu::{MenuButton, MenuConfig};
use eframe::egui::{
    Align, Align2, Button, Color32, CornerRadius, Id, Key, PopupCloseBehavior, Pos2, Rect,
    Response, RichText, ScrollArea, Sense, Ui, UiBuilder, Vec2, pos2, vec2,
};
use sounder_engine::{ChannelParam, ChannelTarget, ReturnId, TrackId};
use sounder_model::{Project, ReturnModel, TrackModel};
use sounder_ui::level::{fader_to_gain, gain_to_fader};
use sounder_ui::widgets::MeterSide;

use super::actions::{Action, RoutingAction};
use super::routing::PortNames;
use super::theme::Palette;
use super::{label_font, menus};
use crate::controller::{Controller, CpuLoad, NewTrack, Place};
use crate::gui::info::Hint;

/// The smallest and the largest width of a strip in points: the strips get
/// narrower until all channels fit, then the tracks scroll.
const STRIP_WIDTH: [f32; 2] = [70.0, 112.0];

/// The space between two strips in points.
const GAP: f32 = 2.0;

/// The space before and after a group and between the three areas in points.
const GROUP_GAP: f32 = 8.0;

/// The height of the row with the titles of the three areas in points.
const HEADER: f32 = 22.0;

/// The height of the band of a group in points.
const BAND: f32 = 18.0;

/// The width of the fold button in the band of a group in points.
const FOLD_WIDTH: f32 = 16.0;

/// The smallest width of the area of the return tracks: its title fits.
const RETURNS_WIDTH: f32 = 2.0 * STRIP_WIDTH[0] + GAP;

/// The largest part of the mixer for the return tracks: more return tracks scroll.
const MAX_RETURNS_PART: f32 = 0.45;

/// The smallest height of the volume fader in points: a lower mixer area scrolls.
const MIN_FADER: f32 = 120.0;

/// The height of the fader in points that each line of an effect needs: with a
/// lower fader the effects are one line.
const FULL_FADER: f32 = 200.0;

/// The lines of the effects of a strip in a high mixer area.
const EFFECT_LINES: usize = 4;

/// The room for a scroll bar in points: under the strips and at the right.
const SCROLL_BAR_ROOM: f32 = 14.0;

/// The step of the volume keys in dB, and the fine step with Shift.
const KEY_STEPS: [f32; 2] = [1.0, 0.1];

/// The meter display state of each channel.
pub type MeterDisplay = HashMap<ChannelTarget, [MeterSide; 2]>;

/// The state of the mixer.
#[derive(Debug, Default)]
pub struct MixerUi {
    /// Tells if the strips show their routing rows. The window keeps it in the settings.
    pub routing: bool,
    /// The return track under the pointer in the last frame: its sends are marked.
    hovered: Option<ReturnId>,
    /// The channel that a key selected: its strip scrolls into the view.
    reveal: Option<ChannelTarget>,
}

/// The sizes of the strips for the mixer area: the same for each strip.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Layout {
    /// The width of a strip in points.
    width: f32,
    /// The rows of bands over the tracks: the nesting depth of the groups.
    bands: usize,
    /// Tells if the routing rows show.
    routing: bool,
    /// The lines of the effects: [`EFFECT_LINES`], or 1 in a low area.
    effect_lines: usize,
    /// The height of a line of the effects in points.
    effect_height: f32,
    /// The rows of the sends. The master has its loudness there.
    send_rows: usize,
    /// The height of the fader in points.
    fader: f32,
}

impl Layout {
    /// Give the height of a strip in points.
    fn strip_height(&self) -> f32 {
        self.fixed() + self.effects() + self.fader
    }

    /// Give the height of the effects in points.
    fn effects(&self) -> f32 {
        self.effect_lines as f32 * self.effect_height
    }

    /// Give the height of the parts of a strip that do not change with the area.
    fn fixed(&self) -> f32 {
        let routing = if self.routing {
            routing_rows::HEIGHT
        } else {
            0.0
        };
        strip::FIXED_HEIGHT + routing + self.send_rows as f32 * strip::SEND
    }

    /// Give the height of all strips with the bands of the groups in points.
    fn height(&self) -> f32 {
        self.bands as f32 * BAND + self.strip_height()
    }

    /// Set the lines of the effects and the fader for `room` points of height.
    fn fit(mut self, room: f32) -> Self {
        let fader =
            |layout: &Self| room - layout.bands as f32 * BAND - layout.fixed() - layout.effects();
        self.effect_lines = EFFECT_LINES;
        if fader(&self) < FULL_FADER {
            self.effect_lines = 1;
        }
        self.fader = fader(&self).max(MIN_FADER).floor();
        self
    }
}

/// A track strip and its place in the row of the tracks.
struct TrackPlace<'a> {
    track: &'a TrackModel,
    /// The place of the track in the project.
    index: usize,
    /// The groups that hold the track, from the outer one. A group track is in its own group.
    groups: Vec<TrackId>,
    /// The left edge in points from the start of the row.
    left: f32,
}

/// Give the groups that hold `track`, from the outer one, and the track itself
/// if it is a group track.
fn group_path(project: &Project, track: &TrackModel) -> Vec<TrackId> {
    let mut path = Vec::new();
    let mut current = Some(track);
    while let Some(track) = current {
        if track.routing.group {
            path.push(track.id);
        }
        // The routing has no cycles, but a broken file can: stop after all tracks.
        if path.len() > project.tracks().len() {
            break;
        }
        current = track.routing.output.and_then(|id| project.track(id));
    }
    path.reverse();
    path
}

/// Give the visible tracks with their groups. The left edges are the sums of the
/// gaps: [`place_tracks`] adds the widths.
fn track_row(project: &Project) -> Vec<TrackPlace<'_>> {
    let mut row: Vec<TrackPlace<'_>> = Vec::new();
    for (index, track) in project.tracks().iter().enumerate() {
        if project.is_hidden(track.id) {
            continue;
        }
        let groups = group_path(project, track);
        let left = row.last().map_or(0.0, |last| {
            let same = last.groups.first() == groups.first();
            last.left + if same { GAP } else { GROUP_GAP }
        });
        row.push(TrackPlace {
            track,
            index,
            groups,
            left,
        });
    }
    row
}

/// Move the tracks of `row` to their places with strips of `width` points.
fn place_tracks(row: &mut [TrackPlace<'_>], width: f32) {
    for (index, place) in row.iter_mut().enumerate() {
        place.left += index as f32 * width;
    }
}

/// Give the width of a strip, so that all channels fit into `area` points:
/// `gaps` are the gaps of the `tracks`, `returns` is the count of the return tracks.
fn strip_width(area: f32, tracks: usize, gaps: f32, returns: usize) -> f32 {
    let fixed = gaps + 2.0 * GROUP_GAP;
    let (room, count) = if returns < 2 {
        (area - fixed - RETURNS_WIDTH, tracks + 1)
    } else {
        let gaps = (returns - 1) as f32 * GAP;
        (area - fixed - gaps, tracks + returns + 1)
    };
    (room / count as f32)
        .floor()
        .clamp(STRIP_WIDTH[0], STRIP_WIDTH[1])
}

/// Give the channels in the order of the mixer: the visible tracks, the return
/// tracks and the master.
fn channel_order(project: &Project) -> Vec<ChannelTarget> {
    let tracks = (project.tracks().iter())
        .filter(|t| !project.is_hidden(t.id))
        .map(|t| ChannelTarget::Track(t.id));
    let returns = project
        .returns()
        .iter()
        .map(|r| ChannelTarget::Return(r.id));
    tracks
        .chain(returns)
        .chain([ChannelTarget::Master])
        .collect()
}

/// The data that all strips use in a frame.
struct Context<'a> {
    controller: &'a Controller,
    project: &'a Project,
    returns: &'a [ReturnModel],
    meters: &'a MeterDisplay,
    limiter_gain: f32,
    load: &'a CpuLoad,
    /// The MIDI ports and tracks, read at the first use in a frame.
    ports: &'a OnceCell<PortNames>,
    layout: Layout,
    selected: Option<ChannelTarget>,
    /// The return track whose sends are marked: the selected one, or the one
    /// under the pointer.
    marked: Option<ReturnId>,
    palette: Palette,
}

/// Show the mixer. `keys` tells if the mixer has the edit keys. Add the
/// actions of the user to `actions`.
#[expect(clippy::too_many_arguments, reason = "the state of the window")]
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    mixer: &mut MixerUi,
    meters: &MeterDisplay,
    limiter_gain: f32,
    selected: Option<ChannelTarget>,
    keys: bool,
    actions: &mut Vec<Action>,
) {
    // A label takes the clicks and marks its text else: the strip must get them.
    ui.style_mut().interaction.selectable_labels = false;
    // Solid scroll bars show that more of the strips is below or to the right.
    ui.spacing_mut().scroll = eframe::egui::style::ScrollStyle::solid();
    if keys {
        channel_keys(ui, controller, mixer, selected, actions);
    }
    let project = controller.project();
    let returns = project.returns();
    let area = ui.available_rect_before_wrap();
    ui.advance_cursor_after_rect(area);
    let body = area.with_min_y(area.top() + HEADER);

    let mut row = track_row(project);
    let gaps = row.last().map_or(0.0, |last| last.left);
    let layout = Layout {
        width: strip_width(area.width(), row.len(), gaps, returns.len()),
        bands: row.iter().map(|t| t.groups.len()).max().unwrap_or(0),
        routing: mixer.routing,
        effect_lines: 1,
        effect_height: label_font(ui.style()).size + 4.0,
        // The master shows its loudness in two rows and the cue volume in the third one.
        send_rows: returns
            .len()
            .max(2 + usize::from(controller.cue_db().is_some())),
        fader: MIN_FADER,
    };
    let width = layout.width;
    place_tracks(&mut row, width);
    let tracks_width = row.last().map_or(0.0, |last| last.left + width);
    let returns_width = returns.len() as f32 * (width + GAP) - GAP;
    let returns_room = returns_width.clamp(
        RETURNS_WIDTH,
        (area.width() * MAX_RETURNS_PART).max(RETURNS_WIDTH),
    );
    let mut layout = layout.fit(body.height());
    // The areas from the right. A low area has a scroll bar at the right edge.
    let areas = |right: f32| {
        let part = |left: f32, right: f32| {
            Rect::from_x_y_ranges(left.max(area.left())..=right, area.y_range())
        };
        let master = part(right - width, right);
        let returns = part(
            master.left() - GROUP_GAP - returns_room,
            master.left() - GROUP_GAP,
        );
        let tracks = Rect::from_min_max(
            area.min,
            pos2((returns.left() - GROUP_GAP).max(area.left()), area.bottom()),
        );
        [tracks, returns, master]
    };
    let mut parts = areas(area.right());
    let wide =
        |parts: &[Rect; 3]| tracks_width > parts[0].width() || returns_width > parts[1].width();
    let mut bar = 0.0;
    if wide(&parts) {
        bar = SCROLL_BAR_ROOM;
        layout = layout.fit(body.height() - bar);
    }
    if layout.height() + bar > body.height() {
        parts = areas(area.right() - SCROLL_BAR_ROOM);
        if wide(&parts) {
            bar = SCROLL_BAR_ROOM;
        }
    }
    let [tracks, buses, master] = parts;
    let context = Context {
        controller,
        project,
        returns,
        meters,
        limiter_gain,
        load: controller.cpu_load(),
        ports: &OnceCell::new(),
        layout,
        selected,
        marked: mixer.hovered.or(match selected {
            Some(ChannelTarget::Return(id)) => Some(id),
            _ => None,
        }),
        palette: Palette::of_ui(ui),
    };
    area_titles(ui, [tracks, buses, master], actions);

    mixer.hovered = None;
    let scroll = ScrollArea::vertical()
        .id_salt("mixer rows")
        .auto_shrink([false, false]);
    ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
        scroll.show(ui, |ui| {
            let size = vec2(ui.available_width(), layout.height() + bar);
            let (content, _) = ui.allocate_exact_size(size, Sense::hover());
            let part = |rect: Rect| Rect::from_x_y_ranges(rect.x_range(), content.y_range());
            side_scroll(ui, "mixer tracks", part(tracks), |ui, view| {
                tracks_area(ui, mixer, &context, &row, view, actions);
            });
            side_scroll(ui, "mixer returns", part(buses), |ui, view| {
                let (place, _) = ui.allocate_exact_size(
                    vec2(returns_width.max(1.0), layout.height()),
                    Sense::hover(),
                );
                if returns.is_empty() {
                    let room = Rect::from_min_size(place.min, vec2(view.width(), 60.0));
                    let text = "One effect for many tracks, for example a reverb. Add it with +";
                    let look = (label_font(ui.style()), context.palette.text);
                    bars::wrapped_text(ui, room, text, look, Align2::LEFT_TOP, 4);
                }
                for (index, ret) in returns.iter().enumerate() {
                    let left = place.left() + index as f32 * (width + GAP);
                    let channel = strip::Channel::of_return(&context, index, ret);
                    let rect = strip_rect(&context, place.top(), left);
                    strip_place(ui, mixer, &context, &channel, (rect, view), actions);
                }
            });
            let rect = strip_rect(&context, content.top(), master.left());
            let channel = strip::Channel::master(&context);
            strip_place(ui, mixer, &context, &channel, (rect, content), actions);
        });
    });
    mixer.reveal = None;
}

/// Give the rectangle of the strip with the left edge `left`. `top` is the top
/// of the bands.
fn strip_rect(context: &Context<'_>, top: f32, left: f32) -> Rect {
    let layout = &context.layout;
    Rect::from_min_size(
        pos2(left, top + layout.bands as f32 * BAND),
        vec2(layout.width, layout.strip_height()),
    )
}

/// Show `contents` in `rect` with a scroll to the side. `contents` gets the
/// part of the window that shows.
fn side_scroll(ui: &mut Ui, id: &str, rect: Rect, contents: impl FnOnce(&mut Ui, Rect)) {
    let mut child = ui.new_child(UiBuilder::new().id_salt(id).max_rect(rect));
    child.shrink_clip_rect(rect);
    child.spacing_mut().item_spacing = Vec2::ZERO;
    ScrollArea::horizontal()
        .id_salt(id)
        .auto_shrink([false, false])
        .show(&mut child, |ui| {
            let view = ui.clip_rect();
            contents(ui, view);
        });
}

/// Show the strips and the bands of the tracks of `row` in the area `view`.
fn tracks_area(
    ui: &mut Ui,
    mixer: &mut MixerUi,
    context: &Context<'_>,
    row: &[TrackPlace<'_>],
    view: Rect,
    actions: &mut Vec<Action>,
) {
    let Context {
        controller, layout, ..
    } = *context;
    let end = row.last().map_or(0.0, |last| last.left + layout.width);
    let size = vec2(end.max(1.0), layout.height());
    let (place, _) = ui.allocate_exact_size(size, Sense::hover());
    // The background takes the right-clicks and the drops on the empty area.
    let id = Id::unique("mixer background");
    let background = ui.interact(view, id, Sense::click());
    group_bands(ui, context, row, place.min, actions);
    for track in row {
        let rect = strip_rect(context, place.top(), place.left() + track.left);
        let channel = strip::Channel::of_track(track.index, track.track);
        if let Some(response) = strip_place(ui, mixer, context, &channel, (rect, view), actions) {
            accept_track_drop(ui, &response, track.index, actions);
        }
    }
    let left = place.left() + end;
    if row.is_empty() {
        empty_area(ui, view, layout.width, actions);
    } else if view.right() - left >= layout.width + GROUP_GAP {
        let top = place.top() + layout.bands as f32 * BAND;
        let rect = Rect::from_min_size(pos2(left + GROUP_GAP, top), vec2(layout.width, 24.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
        let text = RichText::new("+ Track").color(context.palette.text);
        child
            .menu_button(text, |ui| menus::add_menu(ui, controller, actions))
            .response
            .hint("Add a MIDI track, an audio track or a return track");
    }
    super::browser::accept_drop(ui, &background, controller, Place::NewTrack, actions);
    background.context_menu(|ui| menus::add_menu(ui, controller, actions));
}

/// Show the strip of `channel` in `rect` with its clicks, drops and menu, and
/// give its response. A strip out of `view` draws nothing and gives `None`, but
/// a strip that a key or a modulator asks for draws and scrolls into the view.
fn strip_place(
    ui: &mut Ui,
    mixer: &mut MixerUi,
    context: &Context<'_>,
    channel: &strip::Channel<'_>,
    (rect, view): (Rect, Rect),
    actions: &mut Vec<Action>,
) -> Option<Response> {
    let target = channel.target;
    let reveal = mixer.reveal == Some(target);
    let wanted = super::knob_link::wanted(ui.ctx()).is_some_and(|(channel, _)| channel == target);
    if !(reveal || wanted || view.intersects(rect)) {
        return None;
    }
    if reveal {
        ui.scroll_to_rect(rect, None);
    }
    let id = Id::unique(("mixer strip", target));
    let response = ui.interact(rect, id, Sense::click());
    strip::show(ui, mixer, context, channel, (rect, &response), actions);
    if response.clicked() {
        actions.push(Action::SelectChannel(target));
    }
    if response.double_clicked() {
        actions.push(Action::ShowDetail(crate::settings::DetailTab::Devices));
    }
    if let ChannelTarget::Return(id) = target
        && response.contains_pointer()
    {
        mixer.hovered = Some(id);
    }
    super::devices::accept_device_drop(ui, &response, context.controller, target, actions);
    response.context_menu(|ui| channel.menu(ui, context.controller, actions));
    Some(response)
}

/// Give a menu button whose menu stays open for a click in it.
fn open_menu(button: Button<'_>) -> MenuButton<'_> {
    let stay = PopupCloseBehavior::CloseOnClickOutside;
    MenuButton::from_button(button).config(MenuConfig::new().close_behavior(stay))
}

/// Show the titles of the areas of the tracks, the return tracks and the master.
fn area_titles(ui: &mut Ui, areas: [Rect; 3], actions: &mut Vec<Action>) {
    let palette = Palette::of_ui(ui);
    let font = label_font(ui.style());
    let texts = ["Tracks", "Shared effects (returns)", "Master"];
    let add = 20.0;
    for (index, (area, text)) in areas.into_iter().zip(texts).enumerate() {
        let mut rect = area.with_max_y(area.top() + HEADER - 4.0);
        if index == 1 {
            rect.max.x -= add;
        }
        bars::cut_text(
            ui,
            rect,
            text,
            (font.clone(), palette.strong),
            Align2::LEFT_CENTER,
        );
    }
    let bus = areas[1];
    let rect = Rect::from_min_size(pos2(bus.right() - add, bus.top()), vec2(add, HEADER - 4.0));
    let button = Button::new("+").small().min_size(rect.size());
    if ui
        .put(rect, button)
        .hint(
            "Add a shared effect: a return track. Each track sends a part of its sound to it \
             (Ctrl+Alt+T)",
        )
        .clicked()
    {
        actions.push(Action::AddReturn);
    }
    let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
    for area in &areas[1..] {
        let x = area.left() - GROUP_GAP / 2.0;
        ui.painter().vline(x, area.y_range(), stroke);
    }
}

/// Paint a band over the tracks of each group with its name, and its color
/// behind them. The arrow folds the group, a click on the name selects it.
/// `origin` is the top left corner of the row.
fn group_bands(
    ui: &mut Ui,
    context: &Context<'_>,
    row: &[TrackPlace<'_>],
    origin: Pos2,
    actions: &mut Vec<Action>,
) {
    let layout = &context.layout;
    let palette = &context.palette;
    let font = label_font(ui.style());
    for depth in 0..layout.bands {
        let mut start = 0;
        while start < row.len() {
            let group = row[start].groups.get(depth).copied();
            let same = |t: &&TrackPlace<'_>| t.groups.get(depth).copied() == group;
            let count = row[start..].iter().take_while(same).count();
            let run = &row[start..start + count];
            start += count;
            let Some(project_index) = group.and_then(|id| context.project.track_index(id)) else {
                continue;
            };
            let track = &context.project.tracks()[project_index];
            let left = origin.x + run[0].left;
            let right = origin.x + run[count - 1].left + layout.width;
            let top = origin.y + depth as f32 * BAND;
            let bottom = origin.y + layout.height();
            let color = menus::color_index(track, project_index);
            let back = Rect::from_min_max(pos2(left, top), pos2(right, bottom));
            ui.painter()
                .rect_filled(back, 4.0, group_tint(palette, color));
            let band = back.with_max_y(top + BAND - 1.0);
            let round = CornerRadius {
                nw: 4,
                ne: 4,
                ..CornerRadius::ZERO
            };
            ui.painter()
                .rect_filled(band, round, palette.clip_fill(color));
            // The name stays in the view while the tracks of the group scroll.
            let shown = band.intersect(ui.clip_rect());
            let (fold, name) = shown.split_left_right_at_x(shown.left() + FOLD_WIDTH);
            let id = Id::unique(("group band", track.id, run[0].index));
            let response = ui.interact(name, id, Sense::click()).hint_with(|| {
                format!(
                    "Group {}: its tracks play through it. Click to select it, \
                         right-click for its menu",
                    track.name
                )
            });
            if response.clicked() {
                actions.push(Action::SelectTrack(track.id));
            }
            response.context_menu(|ui| menus::track_menu(ui, context.controller, track, actions));
            let text = (font.clone(), palette.cell_text);
            bars::cut_text(ui, name, &track.name, text.clone(), Align2::LEFT_CENTER);
            let folded = track.routing.folded;
            let response = ui
                .interact(fold, id.with("fold"), Sense::click())
                .hint("Fold or unfold the tracks of the group");
            let arrow = if folded { "▸" } else { "▾" };
            response.widget_info(|| {
                eframe::egui::WidgetInfo::labeled(eframe::egui::Role::Button, true, arrow)
            });
            ui.painter()
                .text(fold.center(), Align2::CENTER_CENTER, arrow, text.0, text.1);
            if response.clicked() {
                actions.push(Action::Routing(RoutingAction::Fold(track.id, !folded)));
            }
        }
    }
}

/// Give the color behind the strips of a group with the palette color `index`.
fn group_tint(palette: &Palette, index: u8) -> Color32 {
    palette
        .panel
        .lerp_to_gamma(super::theme::palette_color(index), 0.22)
}

/// Show the buttons of a project without tracks.
fn empty_area(ui: &mut Ui, view: Rect, width: f32, actions: &mut Vec<Action>) {
    let size = vec2((3.0 * width).min(view.width()), 110.0);
    let place = Align2::CENTER_CENTER.align_size_within_rect(size, view);
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(place)
            .layout(eframe::egui::Layout::top_down(Align::Center)),
    );
    child.spacing_mut().item_spacing.y = 8.0;
    child.label("No tracks yet");
    if child
        .button("+ MIDI track")
        .hint("Add a track with an instrument (Ctrl+Shift+T)")
        .clicked()
    {
        actions.push(Action::AddDefaultMidiTrack(None));
    }
    if child
        .button("+ Audio track")
        .hint("Add a track for samples and recordings (Ctrl+T)")
        .clicked()
    {
        actions.push(Action::AddTrack(NewTrack::Audio, None));
    }
    child.label("or drop an audio file here");
}

/// Do the keys of the mixer: Left and Right select a channel, Up and Down
/// change the volume of the selected channel. A focused control gets its keys first.
fn channel_keys(
    ui: &Ui,
    controller: &Controller,
    mixer: &mut MixerUi,
    selected: Option<ChannelTarget>,
    actions: &mut Vec<Action>,
) {
    if ui.ctx().egui_wants_keyboard_input() || eframe::egui::Popup::is_any_open(ui.ctx()) {
        return;
    }
    let (steps, db) = ui.input(|input| {
        let modifiers = input.modifiers;
        if modifiers.command || modifiers.alt {
            return (0, 0.0);
        }
        let count = |key: Key| input.num_presses(key) as f32;
        let step = KEY_STEPS[usize::from(modifiers.shift)];
        (
            (count(Key::ArrowRight) - count(Key::ArrowLeft)) as isize,
            (count(Key::ArrowUp) - count(Key::ArrowDown)) * step,
        )
    });
    let project = controller.project();
    if steps != 0 {
        let order = channel_order(project);
        let now = selected.and_then(|target| order.iter().position(|t| *t == target));
        let next = now.map_or(0, |now| {
            now.saturating_add_signed(steps).min(order.len() - 1)
        });
        if now != Some(next) {
            mixer.reveal = Some(order[next]);
            actions.push(Action::SelectChannel(order[next]));
        }
    }
    if db != 0.0
        && let Some(target) = selected
        && let Some(channel) = project.channel(target)
    {
        let volume = strip::shown_volume(controller, target, channel);
        // The rounding keeps the steps on whole tenths.
        let level = ((gain_to_fader(volume) + db) * 10.0).round() / 10.0;
        let volume = ChannelParam::Volume(fader_to_gain(level));
        actions.push(Action::Channel(target, volume));
    }
}

/// Show the item that turns "solo safe" of a return track on or off.
pub fn solo_safe_item(ui: &mut Ui, id: ReturnId, safe: bool, actions: &mut Vec<Action>) {
    let mut checked = safe;
    if ui
        .checkbox(&mut checked, "Solo safe")
        .hint("The return track plays while other return tracks are soloed")
        .clicked()
    {
        actions.push(Action::SoloSafe(id, checked));
        ui.close();
    }
}

/// The drag payload of a track: the user drags a track to a new position.
#[derive(Debug, Clone, Copy)]
pub struct TrackDrag(pub TrackId);

/// Show a handle that drags a track to a new position.
///
/// A click on the handle selects the track and a right-click gives the track
/// menu, like the rest of the header.
pub fn drag_handle(
    ui: &mut Ui,
    controller: &Controller,
    track: &TrackModel,
    actions: &mut Vec<Action>,
) {
    let handle = ui.dnd_drag_source(
        Id::unique(("track drag", track.id.0)),
        TrackDrag(track.id),
        |ui| {
            ui.weak("⠿");
        },
    );
    // The drag source of egui takes drags only.
    let response = handle
        .response
        .interact(Sense::click())
        .hint("Drag the track to a new position. Right-click for the track menu.");
    if response.clicked() {
        actions.push(Action::SelectTrack(track.id));
    }
    response.context_menu(|ui| menus::track_menu(ui, controller, track, actions));
}

/// Accept a dropped track on the strip or header of the track at `index`:
/// the track goes before it (left or top half) or after it.
pub fn accept_track_drop(ui: &Ui, response: &Response, index: usize, actions: &mut Vec<Action>) {
    let Some(payload) = response.dnd_hover_payload::<TrackDrag>() else {
        return;
    };
    let pointer = ui.ctx().pointer_hover_pos().unwrap_or_default();
    let rect = response.rect;
    let after = if rect.width() > rect.height() {
        pointer.y > rect.center().y
    } else {
        pointer.x > rect.center().x
    };
    let x = if after { rect.right() } else { rect.left() };
    if rect.width() > rect.height() {
        let y = if after { rect.bottom() } else { rect.top() };
        ui.painter()
            .hline(rect.x_range(), y, ui.visuals().selection.stroke);
    } else {
        ui.painter()
            .vline(x, rect.y_range(), ui.visuals().selection.stroke);
    }
    if super::dnd::take::<TrackDrag>(response).is_some() {
        let index = if after { index + 1 } else { index };
        actions.push(Action::Routing(RoutingAction::MoveTrack(payload.0, index)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_get_narrower_until_all_channels_fit() {
        // Few channels: the largest width.
        assert_eq!(strip_width(1100.0, 2, 2.0, 0), STRIP_WIDTH[1]);
        // 19 tracks in a group and alone, 2 return tracks and the master.
        let gaps = 18.0 * GAP + 6.0;
        let width = strip_width(1624.0, 19, gaps, 2);
        assert!((70.0..73.0).contains(&width), "{width}");
        assert!(22.0 * width + gaps + 2.0 * GROUP_GAP + GAP <= 1624.0);
        // Too many channels: the smallest width, and the tracks scroll.
        assert_eq!(strip_width(900.0, 19, gaps, 2), STRIP_WIDTH[0]);
    }

    #[test]
    fn a_low_area_has_one_line_for_the_effects() {
        let layout = Layout {
            width: 80.0,
            bands: 1,
            routing: false,
            effect_lines: 1,
            effect_height: 14.0,
            send_rows: 2,
            fader: 0.0,
        };
        let high = layout.fit(760.0);
        assert_eq!(high.effect_lines, EFFECT_LINES);
        assert!((high.height() - 760.0).abs() <= 1.0);
        let low = layout.fit(390.0);
        assert_eq!(low.effect_lines, 1);
        assert!(low.fader > MIN_FADER && low.height() <= 390.0);
        // Too low: the fader keeps its height, and the strips scroll.
        let small = layout.fit(200.0);
        assert_eq!(small.fader, MIN_FADER);
        assert!(small.height() > 200.0);
    }

    #[test]
    fn a_track_row_has_gaps_at_the_groups() {
        let mut project = Project::new();
        let ids: Vec<TrackId> = (0..4).map(|n| project.add_track(n.to_string())).collect();
        project.track_mut(ids[0]).unwrap().routing.group = true;
        for id in &ids[1..3] {
            project.track_mut(*id).unwrap().routing.output = Some(ids[0]);
        }
        let mut row = track_row(&project);
        place_tracks(&mut row, 100.0);
        let lefts: Vec<f32> = row.iter().map(|t| t.left).collect();
        assert_eq!(lefts, [0.0, 102.0, 204.0, 312.0]);
        assert_eq!(row[2].groups, [ids[0]]);
        assert!(row[3].groups.is_empty());
        assert_eq!(channel_order(&project).len(), 5);
        project.track_mut(ids[0]).unwrap().routing.folded = true;
        assert_eq!(track_row(&project).len(), 2);
    }
}
