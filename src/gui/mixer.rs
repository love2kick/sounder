//! The mixer: one channel strip for each track, each return track and the master track.
//!
//! The tracks scroll at the left. The return tracks and the master stay at the
//! right ([`areas`]). With "Narrow" the strips show only the name, M, S, the
//! fader and the meter, and "⋯" opens one strip with all its controls.
//!
//! A strip has two parts: the head (the name to the sends) and the foot (the
//! pan to the volume value). The heads of all strips get one height, and the
//! faders take the rest ([`StripLayout`]). [`MixerUi`] keeps the height of
//! each head, also of the strips out of the view: a scroll moves nothing.
//!
//! A click on a track strip selects the track. A right-click on it opens the
//! track menu. A right-click on the empty area adds a track.

use std::collections::{HashMap, HashSet};

use eframe::egui::{
    Button, Color32, DragValue, Frame, Id, Label, Margin, Rect, Response, RichText, ScrollArea,
    Sense, Slider, Ui, UiBuilder, Vec2, vec2,
};
use sounder_core::time::TimeSignature;
use sounder_engine::{ChannelParam, ChannelTarget, ClipSource, ReturnId, TrackId};
use sounder_model::{
    AutomationOwner, AutomationTarget, ChannelModel, ReturnModel, TimelineContent, TrackModel,
};
use sounder_ui::cell;
use sounder_ui::format::{db_text, reduction_text};
use sounder_ui::widgets::{
    MeterSide, level_slider, pan_slider, reduction_meter, stereo_meter, volume_fader,
};

use super::actions::{Action, RoutingAction};
use super::menus;
use super::routing::{self, PortNames};
use super::track_controls::{self, learn_menu};
use crate::controller::{Controller, CpuLoad, LearnTarget, Place, percent};
use crate::gui::info::Hint;

/// The width of the content of a channel strip in points.
const STRIP_WIDTH: f32 = 150.0;

/// The smallest and the largest width of a narrow strip with its frame, in
/// points: the strips get narrower until all channels fit.
const NARROW_WIDTH: [f32; 2] = [72.0, 84.0];

/// The space between two strips, and between two narrow strips, in points.
const GAPS: [f32; 2] = [8.0, 2.0];

/// The smallest height of the volume fader in points: a short mixer area
/// folds the strips before the fader gets smaller than this.
const MIN_FADER_HEIGHT: f32 = 120.0;

/// The height of the details of a strip before the first measure, in points.
const DETAILS_GUESS: f32 = 180.0;

/// The room for a scroll bar in points: under the strips and at the right of an area.
const SCROLL_BAR_ROOM: f32 = 14.0;

/// The room of the line between the tracks and the return tracks in points.
const DIVIDER: f32 = 9.0;

/// The largest part of the mixer for the return tracks and the master: more
/// return tracks scroll.
const MAX_FIXED_PART: f32 = 0.6;

/// The space between the controls of a send row and of a narrow strip, in points.
const TIGHT_GAP: f32 = 4.0;

/// The width of the name of a return track in a send row, in points.
const SEND_LABEL: f32 = 18.0;

/// The meter display state of each channel.
pub type MeterDisplay = HashMap<ChannelTarget, [MeterSide; 2]>;

/// What changes the height of the head of a strip: the devices, the return
/// tracks, the MIDI routes, the audio input or the cue volume.
type HeadKey = (usize, usize, bool, bool);

/// The measured height of the head of a strip.
#[derive(Debug, Clone, Copy)]
struct HeadSize {
    key: HeadKey,
    /// The height of the part that always shows, in points.
    base: f32,
    /// The height of the routing, the devices and the sends, or `None` until they show.
    details: Option<f32>,
}

/// The state of the mixer.
#[derive(Debug, Default)]
pub struct MixerUi {
    /// Tells if the strips are narrow.
    pub narrow: bool,
    /// The channels that show all controls while the strips are narrow.
    open: HashSet<ChannelTarget>,
    /// The heads of the wide strips.
    heads: HashMap<ChannelTarget, HeadSize>,
    /// The height of a foot without the fader, of a wide and a narrow strip.
    feet: [Option<f32>; 2],
}

impl MixerUi {
    /// Tell if the strip of `target` shows only its main controls.
    fn is_narrow(&self, target: ChannelTarget) -> bool {
        self.narrow && !self.open.contains(&target)
    }

    /// Give the measured head of `target`, or `None` if it changed since the measure.
    fn head(&self, target: ChannelTarget, key: HeadKey) -> Option<HeadSize> {
        self.heads.get(&target).copied().filter(|h| h.key == key)
    }

    /// Open the strip that a click on the name of a pan or a send asks for: a
    /// narrow strip does not show these controls.
    fn open_wanted(&mut self, ui: &Ui) -> Option<ChannelTarget> {
        let (channel, target) = super::knob_link::wanted(ui.ctx())?;
        if matches!(target, AutomationTarget::Pan | AutomationTarget::Send(_)) {
            self.open.insert(channel);
        }
        Some(channel)
    }
}

/// Give the key of the head of a track strip.
fn track_key(track: &TrackModel, returns: &[ReturnModel]) -> HeadKey {
    (
        track.devices.len(),
        returns.len(),
        track.is_midi() || track.instrument.is_some(),
        track.routing.audio_input.is_some(),
    )
}

/// Give the key of the head of a return strip or of the master strip.
fn bus_key(cue: bool) -> HeadKey {
    (0, 0, false, cue)
}

/// Give the frame of a strip.
fn strip_frame(ui: &Ui, narrow: bool) -> Frame {
    let margin = if narrow {
        Margin::symmetric(3, 6)
    } else {
        Margin::same(6)
    };
    Frame::group(ui.style()).inner_margin(margin)
}

/// The places of the parts of the mixer.
struct Areas {
    tracks: Rect,
    returns: Rect,
    master: Rect,
}

/// Divide `area`: the master at the right edge, the return tracks (`returns`
/// points wide) before it, and the tracks in the rest.
fn areas(area: Rect, returns: f32, master: f32) -> Areas {
    let returns = returns.min((area.width() * MAX_FIXED_PART - master).max(0.0));
    let split = |x: f32| (area.right() - x).max(area.left());
    let part = |left: f32, right: f32| Rect::from_x_y_ranges(left..=right, area.y_range());
    Areas {
        master: part(split(master), area.right()),
        returns: part(split(master + returns), split(master)),
        tracks: part(area.left(), split(master + returns + DIVIDER)),
    }
}

/// Show the mixer. Add the actions of the user to `actions`.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    mixer: &mut MixerUi,
    meters: &MeterDisplay,
    limiter_gain: f32,
    selected: Option<TrackId>,
    actions: &mut Vec<Action>,
) {
    let project = controller.project();
    let returns = project.returns();
    let tracks: Vec<(usize, &TrackModel)> = project
        .tracks()
        .iter()
        .enumerate()
        .filter(|(_, track)| !project.is_hidden(track.id))
        .collect();
    let wanted = mixer.open_wanted(ui);
    let area = ui.available_rect_before_wrap();
    ui.advance_cursor_after_rect(area);
    // Solid scroll bars show that more of the strips is below or to the right.
    ui.spacing_mut().scroll = eframe::egui::style::ScrollStyle::solid();
    let gap = GAPS[usize::from(mixer.narrow)];
    ui.spacing_mut().item_spacing.x = gap;

    let channels = tracks.len() + returns.len() + 1;
    let layout = StripLayout::new(ui, controller, mixer, &tracks, area, channels);
    let buses = returns.iter().map(|r| ChannelTarget::Return(r.id));
    let returns_width: f32 = buses.map(|target| layout.outer(mixer, target) + gap).sum();
    let bar = if layout.scrolls { SCROLL_BAR_ROOM } else { 0.0 };
    let master_width = layout.outer(mixer, ChannelTarget::Master) + bar;
    let areas = areas(area, returns_width + bar, master_width);
    let line = areas.returns.left() - DIVIDER / 2.0;
    let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
    ui.painter().vline(line, area.y_range(), stroke);

    let context = StripContext {
        controller,
        project,
        returns,
        signature: controller.settings().time_signature,
        meters,
        load: controller.cpu_load(),
        // The port names only for a strip that shows its routing.
        ports: &std::cell::OnceCell::new(),
        layout,
    };
    // Both directions: a strip with an open fold can be higher than the area.
    let scroll = ScrollArea::both().auto_shrink([false, false]);
    ui.scope_builder(UiBuilder::new().max_rect(areas.tracks), |ui| {
        scroll.id_salt("mixer tracks").show(ui, |ui| {
            // The background takes the right-clicks on the empty area. The strips are on top of it.
            let background = menus::clickable(ui, "mixer background", |ui| {
                ui.set_min_size(ui.available_size());
                ui.horizontal_top(|ui| {
                    for &(index, track) in &tracks {
                        let view = TrackView {
                            track,
                            color: menus::track_color(track, index),
                            selected: selected == Some(track.id),
                            activity: controller.midi_activity(track.id),
                        };
                        let seen = wanted == Some(ChannelTarget::Track(track.id));
                        track_place(ui, mixer, &view, &context, (index, seen), actions);
                    }
                    if project.tracks().is_empty() {
                        empty_hint(ui);
                    }
                });
            });
            super::browser::accept_drop(ui, &background, controller, Place::NewTrack, actions);
            background.context_menu(|ui| menus::add_menu(ui, controller, actions));
        });
    });
    let scroll = ScrollArea::both().auto_shrink([false, false]);
    ui.scope_builder(UiBuilder::new().max_rect(areas.returns), |ui| {
        scroll.id_salt("mixer returns").show(ui, |ui| {
            ui.horizontal_top(|ui| {
                for ret in returns {
                    let response = ui
                        .push_id(("return", ret.id.0), |ui| {
                            return_strip(ui, mixer, &context, ret, actions);
                        })
                        .response;
                    bus_response(ui, controller, &response, Some(ret), actions);
                }
            });
        });
    });
    let scroll = ScrollArea::vertical().auto_shrink([false, false]);
    ui.scope_builder(UiBuilder::new().max_rect(areas.master), |ui| {
        scroll.id_salt("mixer master").show(ui, |ui| {
            let response = ui
                .scope(|ui| master_strip(ui, mixer, &context, limiter_gain, actions))
                .response;
            bus_response(ui, controller, &response, None, actions);
        });
    });
}

/// Show the strip of a track at `place` (its index, and if the strip must show
/// now) with its clicks, drops and menu. A strip out of the visible part takes its
/// place without its widgets, but only if its height is known.
fn track_place(
    ui: &mut Ui,
    mixer: &mut MixerUi,
    view: &TrackView<'_>,
    context: &StripContext<'_>,
    (index, seen): (usize, bool),
    actions: &mut Vec<Action>,
) {
    let StripContext {
        controller, layout, ..
    } = *context;
    let track = view.track;
    let target = ChannelTarget::Track(track.id);
    let known = mixer.is_narrow(target)
        || (mixer.head(target, track_key(track, context.returns)))
            .is_some_and(|head| layout.fold || head.details.is_some());
    let size = vec2(layout.outer(mixer, target), layout.height);
    if known && !seen && !ui.is_rect_visible(Rect::from_min_size(ui.cursor().min, size)) {
        ui.allocate_exact_size(size, Sense::hover());
        return;
    }
    let strip = menus::clickable(ui, ("track strip", track.id.0), |ui| {
        track_strip(ui, mixer, view, context, actions);
    });
    if strip.clicked() {
        actions.push(Action::SelectTrack(track.id));
    }
    super::devices::accept_device_drop(ui, &strip, controller, target, actions);
    accept_track_drop(ui, &strip, index, actions);
    strip.context_menu(|ui| menus::track_menu(ui, controller, track, actions));
}

/// Add the menu and the device drops to the strip `response` of a return track,
/// or of the master (`None`).
fn bus_response(
    ui: &Ui,
    controller: &Controller,
    response: &Response,
    ret: Option<&ReturnModel>,
    actions: &mut Vec<Action>,
) {
    let response = response.interact(Sense::click());
    response.context_menu(|ui| menus::bus_menu(ui, controller, ret, actions));
    let target = ret.map_or(ChannelTarget::Master, |r| ChannelTarget::Return(r.id));
    super::devices::accept_device_drop(ui, &response, controller, target, actions);
}

/// The data that all track strips use.
struct StripContext<'a> {
    controller: &'a Controller,
    project: &'a sounder_model::Project,
    returns: &'a [ReturnModel],
    signature: TimeSignature,
    meters: &'a MeterDisplay,
    load: &'a CpuLoad,
    /// The MIDI port and track names, read at the first use in a frame.
    ports: &'a std::cell::OnceCell<PortNames>,
    layout: StripLayout,
}

/// A track strip with its display state.
struct TrackView<'a> {
    track: &'a TrackModel,
    /// The track color.
    color: Color32,
    /// Tells if the track is selected.
    selected: bool,
    /// Tells if a note started on the track a short time ago.
    activity: bool,
}

/// The layout of the strips for the size of the mixer area.
#[derive(Debug, Clone, Copy)]
struct StripLayout {
    /// Tells if the sends, the routing and the device list are in a closed fold.
    fold: bool,
    /// The height of the heads of the wide strips in points.
    head: f32,
    /// The height of the head of a narrow strip in points.
    narrow_head: f32,
    /// The height of the fader and the meters, of a wide and a narrow strip.
    faders: [f32; 2],
    /// The width of a wide and a narrow strip with its frame, in points.
    widths: [f32; 2],
    /// The height of a strip with its frame in points.
    height: f32,
    /// Tells if the strips are higher than the area.
    scrolls: bool,
}

impl StripLayout {
    /// Give the layout for the mixer in `area` with `channels` strips.
    fn new(
        ui: &Ui,
        controller: &Controller,
        mixer: &MixerUi,
        tracks: &[(usize, &TrackModel)],
        area: Rect,
        channels: usize,
    ) -> Self {
        let returns = controller.project().returns();
        let row = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
        let keys = tracks
            .iter()
            .map(|(_, t)| (ChannelTarget::Track(t.id), track_key(t, returns)))
            .chain(
                returns
                    .iter()
                    .map(|r| (ChannelTarget::Return(r.id), bus_key(false))),
            )
            .chain([(
                ChannelTarget::Master,
                bus_key(controller.cue_db().is_some()),
            )]);
        let (mut full, mut folded) = (0.0_f32, 0.0_f32);
        for (target, key) in keys.filter(|(target, _)| !mixer.is_narrow(*target)) {
            let track = matches!(target, ChannelTarget::Track(_));
            let head = mixer.head(target, key);
            let base = head.map_or(3.0 * row, |h| h.base);
            let details = match head.and_then(|h| h.details) {
                Some(details) => details,
                None if track => DETAILS_GUESS,
                None => 0.0,
            };
            full = full.max(base + details);
            folded = folded.max(base + if track { row } else { 0.0 });
        }
        let chrome = strip_frame(ui, false).total_margin().sum().y;
        // The feet: the pan (wide strips), M and S, the value.
        let feet = [
            mixer.feet[0].unwrap_or(3.0 * row),
            mixer.feet[1].unwrap_or(2.0 * row),
        ];
        let narrow_head = 2.0 * row + COLOR_BAR + ui.spacing().item_spacing.y;
        let room = area.height() - SCROLL_BAR_ROOM - chrome;
        let fold = room < full + feet[0] + MIN_FADER_HEIGHT;
        let head = if fold { folded } else { full };
        let faders = [room - head - feet[0], room - narrow_head - feet[1]];
        let gaps = GAPS[1] * channels as f32 + DIVIDER;
        let narrow = ((area.width() - gaps) / channels as f32).floor();
        let wide = STRIP_WIDTH + strip_frame(ui, false).total_margin().sum().x;
        let short = faders[0].min(faders[1]) < MIN_FADER_HEIGHT;
        let faders = faders.map(|fader| fader.max(MIN_FADER_HEIGHT));
        let heights = [
            head + feet[0] + faders[0],
            narrow_head + feet[1] + faders[1],
        ];
        Self {
            fold,
            head,
            narrow_head,
            faders,
            widths: [wide, narrow.clamp(NARROW_WIDTH[0], NARROW_WIDTH[1])],
            height: chrome + heights[0].max(heights[1]),
            scrolls: short,
        }
    }

    /// Give the width of the strip of `target` with its frame.
    fn outer(&self, mixer: &MixerUi, target: ChannelTarget) -> f32 {
        self.widths[usize::from(mixer.is_narrow(target))]
    }
}

fn empty_hint(ui: &mut Ui) {
    Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(STRIP_WIDTH * 1.5);
        ui.set_min_height(MIN_FADER_HEIGHT);
        ui.vertical_centered(|ui| {
            ui.add_space(MIN_FADER_HEIGHT / 4.0);
            ui.label("No tracks.");
            ui.label("Drop audio files on the window,");
            ui.label("or right-click to add a track.");
        });
    });
}

/// The height of the color bar of a track strip in points.
const COLOR_BAR: f32 = 4.0;

/// The parts of the head of a wide strip: the key of the head, the part that
/// always shows, and the part that the fold of a short mixer hides.
struct HeadParts<B, D> {
    key: HeadKey,
    base: B,
    /// `None` for a channel without details.
    details: Option<D>,
}

/// Show the strip of `target` with all controls, `channel` in its foot.
fn wide_strip<B, D>(
    ui: &mut Ui,
    mixer: &mut MixerUi,
    context: &StripContext<'_>,
    (target, channel): (ChannelTarget, &ChannelModel),
    parts: HeadParts<B, D>,
    actions: &mut Vec<Action>,
) where
    B: FnOnce(&mut Ui, &mut MixerUi, &mut Vec<Action>),
    D: FnOnce(&mut Ui, &mut Vec<Action>),
{
    let layout = context.layout;
    strip_frame(ui, false).show(ui, |ui| {
        ui.set_width(STRIP_WIDTH);
        ui.spacing_mut().item_spacing.x = GAPS[0];
        ui.vertical(|ui| {
            let top = ui.cursor().top();
            (parts.base)(ui, mixer, actions);
            let base = ui.cursor().top() - top;
            let mut details = mixer.head(target, parts.key).and_then(|h| h.details);
            let has_details = parts.details.is_some();
            if let Some(show) = parts.details {
                if layout.fold {
                    details_fold(ui, target, |ui| show(ui, actions));
                } else {
                    show(ui, actions);
                    details = Some(ui.cursor().top() - top - base);
                }
            }
            let new = HeadSize {
                key: parts.key,
                base,
                details: if has_details { details } else { Some(0.0) },
            };
            let old = mixer.heads.insert(target, new);
            if old.is_none_or(|old| (old.base, old.details) != (new.base, new.details)) {
                // The other strips get the height of the highest head in the next frame.
                ui.ctx().request_repaint();
            }
            ui.add_space((layout.head - (ui.cursor().top() - top)).max(0.0));
            let foot = ui.cursor().top();
            channel_controls(ui, context, target, channel, actions);
            mixer.feet[0] = Some(ui.cursor().top() - foot - layout.faders[0]);
        });
    });
}

/// Show the fold with the details of the strip of `target` in a short mixer area.
fn details_fold(ui: &mut Ui, target: ChannelTarget, show: impl FnOnce(&mut Ui)) {
    // A click on a send in a modulator box opens the fold.
    let wanted = super::knob_link::wanted(ui.ctx()).is_some_and(|(channel, wanted)| {
        channel == target && matches!(wanted, AutomationTarget::Send(_))
    });
    eframe::egui::CollapsingHeader::new("Routing and sends")
        .id_salt(("strip fold", target))
        .default_open(false)
        .open(wanted.then_some(true))
        .show(ui, show)
        .header_response
        .hint("The output, the inputs, the devices and the sends of the track");
}

/// Show the narrow strip of `target`: the name, the row of `tools`, M and S,
/// the fader with the meter and the value.
fn narrow_strip(
    ui: &mut Ui,
    mixer: &mut MixerUi,
    context: &StripContext<'_>,
    (target, channel): (ChannelTarget, &ChannelModel),
    (name, hover, color): (RichText, &str, Color32),
    tools: impl FnOnce(&mut Ui, &mut Vec<Action>),
    actions: &mut Vec<Action>,
) {
    let layout = context.layout;
    let frame = strip_frame(ui, true);
    let width = layout.widths[1] - frame.total_margin().sum().x;
    frame.show(ui, |ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.x = TIGHT_GAP;
        ui.vertical(|ui| {
            let top = ui.cursor().top();
            color_bar(ui, width, color);
            title(ui, name, hover);
            ui.horizontal(|ui| {
                open_button(ui, mixer, target);
                tools(ui, actions);
            });
            ui.add_space((layout.narrow_head - (ui.cursor().top() - top)).max(0.0));
            let foot = ui.cursor().top();
            let buttons = if target == ChannelTarget::Master {
                1.0
            } else {
                2.0
            };
            let size = vec2((width - TIGHT_GAP * (buttons - 1.0)) / buttons, 0.0);
            let StripContext { controller, .. } = *context;
            ui.horizontal(|ui| {
                ui.spacing_mut().button_padding.x = 0.0;
                track_controls::mute(ui, controller, target, channel, size, actions);
                if target != ChannelTarget::Master {
                    track_controls::solo_short(ui, controller, target, channel, size, actions);
                }
            });
            ui.horizontal(|ui| {
                let fader = ui.spacing().interact_size.y;
                let meter = sounder_ui::widgets::stereo_meter_width();
                ui.add_space(((width - fader - TIGHT_GAP - meter) / 2.0).max(0.0));
                volume_row(ui, context, target, channel, layout.faders[1], actions);
            });
            let volume = shown_volume(controller, target, channel);
            // `-inf dB` to `-59.9 dB`: 8 characters.
            cell::value_text(ui, &db_text(volume), 8);
            mixer.feet[1] = Some(ui.cursor().top() - foot - layout.faders[1]);
        });
    });
}

/// Show the "⋯" button that opens the narrow strip of `target`, or makes it narrow again.
fn open_button(ui: &mut Ui, mixer: &mut MixerUi, target: ChannelTarget) {
    if !mixer.narrow {
        return;
    }
    let open = mixer.open.contains(&target);
    let hint = if open {
        "Make the strip narrow again"
    } else {
        "Show all controls of the strip: the pan, the routing, the devices and the sends"
    };
    if ui
        .add(Button::new("⋯").small().selected(open))
        .hint(hint)
        .clicked()
        && !mixer.open.remove(&target)
    {
        mixer.open.insert(target);
    }
}

/// Show the color bar at the top of a strip and give its rectangle.
fn color_bar(ui: &mut Ui, width: f32, color: Color32) -> Rect {
    let (bar, _) = ui.allocate_exact_size(vec2(width, COLOR_BAR), Sense::hover());
    ui.painter().rect_filled(bar, 0.0, color);
    bar
}

/// Show the name of a channel. The strip has no remove button: a click there
/// removed a track by mistake. The right-click menu has "Delete the track".
fn title(ui: &mut Ui, name: RichText, hover: &str) {
    ui.horizontal(|ui| {
        // A selectable label takes the clicks: the strip background must get them.
        ui.add(Label::new(name).truncate().selectable(false))
            .hint(hover);
    });
}

fn track_strip(
    ui: &mut Ui,
    mixer: &mut MixerUi,
    view: &TrackView<'_>,
    context: &StripContext<'_>,
    actions: &mut Vec<Action>,
) {
    let StripContext {
        controller,
        project,
        returns,
        signature,
        load,
        ports,
        ..
    } = *context;
    let track = view.track;
    let target = ChannelTarget::Track(track.id);
    let hover = track
        .file()
        .map_or_else(|| track.name.clone(), |f| f.display().to_string());
    let mut name = RichText::new(format!("{} {}", track.id, track.name)).strong();
    if view.selected {
        name = name.background_color(ui.visuals().selection.bg_fill);
    }
    let instrument = track.is_midi() || track.instrument.is_some();
    let mark = controller.agent_changed_track(track.id);
    if mixer.is_narrow(target) {
        let corner = ui.cursor().min + vec2(5.0, 7.0);
        let tools = |ui: &mut Ui, actions: &mut Vec<Action>| {
            drag_handle(ui, controller, track, actions);
            group_fold(ui, track, actions);
            if instrument {
                activity_dot(ui, view.activity);
            }
        };
        let channel = (target, &track.channel);
        let look = (name, hover.as_str(), view.color);
        narrow_strip(ui, mixer, context, channel, look, tools, actions);
        if mark {
            let corner = Rect::from_min_size(corner, vec2(10.0, 10.0));
            super::agents::paint_mark(ui.painter(), corner);
        }
        return;
    }
    let base = |ui: &mut Ui, mixer: &mut MixerUi, actions: &mut Vec<Action>| {
        let bar = color_bar(ui, STRIP_WIDTH, view.color);
        if mark {
            super::agents::paint_mark(ui.painter(), bar.with_max_y(bar.top() + 10.0));
        }
        ui.horizontal(|ui| {
            open_button(ui, mixer, target);
            drag_handle(ui, controller, track, actions);
            let depth = project.group_depth(track.id);
            if depth > 0 {
                ui.add_space(6.0 * depth as f32);
            }
            group_fold(ui, track, actions);
            title(ui, name, &hover);
        });
        if instrument {
            instrument_line(ui, controller, view, track);
        } else {
            audio_controls(ui, track, actions);
        }
        cpu_line(
            ui,
            load.track(track.id),
            load.is_heavy(track.id, std::time::Instant::now()),
            controller.is_frozen(track.id),
        );
    };
    // A short mixer area puts the routing, the devices and the sends into
    // a fold: the fader keeps its room.
    let details = |ui: &mut Ui, actions: &mut Vec<Action>| {
        routing_row(ui, project, track, actions);
        if instrument {
            let ports = ports.get_or_init(|| PortNames::of(controller));
            routing::show(ui, track, ports, STRIP_WIDTH, actions);
        }
        device_list(ui, track, actions);
        ui.weak(clips_text(track, signature));
        ui.separator();
        sends(ui, track, returns, actions);
    };
    let parts = HeadParts {
        key: track_key(track, returns),
        base,
        details: Some(details),
    };
    let channel = (target, &track.channel);
    wide_strip(ui, mixer, context, channel, parts, actions);
}

/// Show the button that folds or unfolds the tracks of a group. Other tracks show nothing.
fn group_fold(ui: &mut Ui, track: &TrackModel, actions: &mut Vec<Action>) {
    if !track.routing.group {
        return;
    }
    let fold = if track.routing.folded { "▸" } else { "▾" };
    if ui
        .small_button(fold)
        .hint("Fold or unfold the tracks of the group")
        .clicked()
    {
        actions.push(Action::Routing(RoutingAction::Fold(
            track.id,
            !track.routing.folded,
        )));
    }
}

/// Show the MIDI activity dot.
fn activity_dot(ui: &mut Ui, on: bool) {
    sounder_ui::widgets::activity_dot(ui, on).hint("MIDI activity: lights up when a note starts");
}

/// A part of a strip that a channel does not have.
type NoPart = fn(&mut Ui, &mut Vec<Action>);

/// Show the send sliders of a track to the return tracks. The row is as wide as the strip.
fn sends(ui: &mut Ui, track: &TrackModel, returns: &[ReturnModel], actions: &mut Vec<Action>) {
    for ret in returns {
        let send = track.sends.iter().find(|s| s.target == ret.id);
        let mut level = send.map_or(0.0, |s| s.level);
        let mut pre_fader = send.is_some_and(|s| s.pre_fader);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = TIGHT_GAP;
            ui.spacing_mut().button_padding.x = TIGHT_GAP;
            let height = ui.spacing().interact_size.y;
            ui.add_sized([SEND_LABEL, height], Label::new(ret.id.to_string()))
                .hint_with(|| format!("Send to {}", ret.name));
            let pre_width = 32.0;
            let value = cell::box_width(ui, sounder_ui::widgets::LEVEL_CHARS);
            let slider = STRIP_WIDTH - SEND_LABEL - value - pre_width - 3.0 * TIGHT_GAP;
            let slider = level_slider(ui, &mut level, slider);
            let target = AutomationTarget::Send(ret.id);
            super::knob_link::mark_send(ui, slider.rect, track.id, target);
            let pre = ui
                .add_sized([pre_width, height], Button::new("pre").selected(pre_fader))
                .hint("Pre-fader send: the volume, the pan and the mute of the track do not change it");
            pre_fader ^= pre.clicked();
            if slider.changed() || pre.clicked() {
                actions.push(Action::Send {
                    track: track.id,
                    target: ret.id,
                    level,
                    pre_fader,
                });
            }
        });
    }
}

/// Show the arm switch of an audio track.
fn audio_controls(ui: &mut Ui, track: &TrackModel, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Audio").italics());
        track_controls::arm(ui, track, Vec2::ZERO, actions);
    });
}

/// Give a short text about the timeline clips of a track: their number and storage.
fn clips_text(track: &TrackModel, _signature: TimeSignature) -> String {
    let mut misses = 0;
    let mut streams = 0;
    for clip in &track.clips {
        if let TimelineContent::Audio(audio) = &clip.content
            && let ClipSource::Stream(cache) = &audio.clip.source
        {
            streams += 1;
            misses += cache.misses();
        }
    }
    let count = match track.clips.len() {
        0 if !track.is_midi() => return "Loading...".to_owned(),
        1 => "1 clip".to_owned(),
        n => format!("{n} clips"),
    };
    match (streams, misses) {
        (0, _) => count,
        (_, 0) => format!("{count}, disk"),
        (_, misses) => format!("{count}, disk, {misses} missed"),
    }
}

/// Show the activity dot and the instrument name of a MIDI track.
fn instrument_line(ui: &mut Ui, controller: &Controller, view: &TrackView<'_>, track: &TrackModel) {
    ui.horizontal(|ui| {
        activity_dot(ui, view.activity);
        super::synth_skin::show_badge(ui, track)
            .hint_with(|| menus::instrument_hover(controller, track));
        ui.label(RichText::new(menus::instrument_label(track)).italics())
            .hint_with(|| menus::instrument_hover(controller, track));
    });
}

fn return_strip(
    ui: &mut Ui,
    mixer: &mut MixerUi,
    context: &StripContext<'_>,
    ret: &ReturnModel,
    actions: &mut Vec<Action>,
) {
    let target = ChannelTarget::Return(ret.id);
    let channel = (target, &ret.channel);
    let name = RichText::new(format!("{} {}", ret.id, ret.name)).strong();
    let hover = format!("Return track {}. Right-click for its menu.", ret.name);
    if mixer.is_narrow(target) {
        let look = (name, hover.as_str(), Color32::TRANSPARENT);
        narrow_strip(ui, mixer, context, channel, look, |_, _| {}, actions);
        return;
    }
    let base = |ui: &mut Ui, mixer: &mut MixerUi, _: &mut Vec<Action>| {
        ui.horizontal(|ui| {
            open_button(ui, mixer, target);
            title(ui, name, &hover);
        });
    };
    let parts = HeadParts {
        key: bus_key(false),
        base,
        details: None::<NoPart>,
    };
    wide_strip(ui, mixer, context, channel, parts, actions);
}

fn master_strip(
    ui: &mut Ui,
    mixer: &mut MixerUi,
    context: &StripContext<'_>,
    limiter_gain: f32,
    actions: &mut Vec<Action>,
) {
    let StripContext { controller, .. } = *context;
    let target = ChannelTarget::Master;
    let channel = (target, controller.project().master());
    let name = RichText::new("Master").strong();
    let hover = "Master track";
    if mixer.is_narrow(target) {
        let look = (name, hover, Color32::TRANSPARENT);
        narrow_strip(ui, mixer, context, channel, look, |_, _| {}, actions);
        return;
    }
    let base = |ui: &mut Ui, mixer: &mut MixerUi, actions: &mut Vec<Action>| {
        ui.horizontal(|ui| {
            open_button(ui, mixer, target);
            title(ui, name, hover);
        });
        crossfader(ui, controller, actions);
        ui.horizontal(|ui| {
            reduction_meter(ui, limiter_gain, ui.spacing().interact_size.y);
            ui.label("Limiter");
            // `-120.0 dB` at the most.
            cell::value_text(ui, &reduction_text(limiter_gain), 9);
        });
        master_loudness(ui, controller, actions);
        cue_volume(ui, controller, actions);
    };
    let parts = HeadParts {
        key: bus_key(controller.cue_db().is_some()),
        base,
        details: None::<NoPart>,
    };
    wide_strip(ui, mixer, context, channel, parts, actions);
}

/// Show the crossfader of the master strip.
fn crossfader(ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
    let automated =
        controller.automated_value(AutomationOwner::Master, AutomationTarget::Crossfader);
    let mut position = automated.unwrap_or_else(|| controller.crossfader());
    ui.horizontal(|ui| {
        ui.label("A");
        let slider = Slider::new(&mut position, -1.0..=1.0).show_value(false);
        let response =
            ui.add_sized([STRIP_WIDTH - 40.0, 18.0], slider)
                .hint(if automated.is_some() {
                    "The crossfader. Automation moves it now"
                } else {
                    "The crossfader. Double-click for the center. Right-click for MIDI learn"
                });
        if response.double_clicked() {
            actions.push(Action::Routing(RoutingAction::Crossfader(0.0)));
        } else if response.changed() {
            actions.push(Action::Routing(RoutingAction::Crossfader(position)));
        }
        learn_menu(&response, controller, LearnTarget::Crossfader, actions);
        ui.label("B");
    });
}

/// Show the volume of the cue output while it is on (see Settings → Audio → Cue output).
fn cue_volume(ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
    let Some(mut db) = controller.cue_db() else {
        return;
    };
    ui.horizontal(|ui| {
        ui.label(RichText::new("Cue").small());
        let drag = eframe::egui::DragValue::new(&mut db)
            .range(-60.0..=12.0)
            .speed(0.2)
            .fixed_decimals(1)
            .suffix(" dB");
        // `-60.0 dB`.
        let response = cell::drag_box(ui, drag, 8).hint(if controller.cue_active() {
            "The volume of the cue output: the browser preview on the outputs 3 and 4"
        } else {
            "The volume of the cue output. The output device has fewer than 4 channels: \
                 the preview plays in the master"
        });
        if response.changed() {
            actions.push(Action::CueVolume(db));
        }
    });
}

/// Show the integrated loudness and the true peak of the master output since
/// the last play start. A click starts the measure again.
fn master_loudness(ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
    let values = controller.meters().master_loudness.unwrap_or_default();
    let text = format!(
        "{} LUFS  {} dBTP",
        super::curves::lufs_text(values.integrated),
        super::curves::lufs_text(values.true_peak)
    );
    let mut text = RichText::new(text).small();
    if values.true_peak > -1.0 {
        text = text.color(ui.visuals().warn_fg_color);
    }
    if ui
        .add(eframe::egui::Button::new(text).frame(false))
        .hint(
            "The integrated loudness and the true peak of the master since the play \
             start. Streaming services play at about -14 LUFS with the true peak under \
             -1 dBTP. Click to start the measure again.",
        )
        .clicked()
    {
        actions.push(Action::ResetLoudness(None));
    }
}

/// Show pan, mute, solo, the volume fader and the meter of a wide strip.
///
/// The pan and the volume show the automation value while a lane plays.
fn channel_controls(
    ui: &mut Ui,
    context: &StripContext<'_>,
    target: ChannelTarget,
    channel: &ChannelModel,
    actions: &mut Vec<Action>,
) {
    let StripContext { controller, .. } = *context;
    let owner = AutomationOwner::of_channel(target);
    let auto_pan = controller.automated_value(owner, AutomationTarget::Pan);
    let mut pan = auto_pan.unwrap_or(channel.pan);
    let response = pan_slider(ui, &mut pan, STRIP_WIDTH - 50.0);
    if response.changed() {
        actions.push(Action::Channel(target, ChannelParam::Pan(pan)));
    }
    super::knob_link::mark(ui, response.rect, LearnTarget::Pan(target));
    learn_menu(&response, controller, LearnTarget::Pan(target), actions);
    ui.horizontal(|ui| {
        let size = Vec2::ZERO;
        track_controls::mute(ui, controller, target, channel, size, actions);
        if target != ChannelTarget::Master {
            track_controls::solo(ui, controller, target, channel, size, actions);
        }
    });
    let height = context.layout.faders[0];
    ui.horizontal(|ui| volume_row(ui, context, target, channel, height, actions));
    // `-inf dB` to `-59.9 dB`: 8 characters.
    let volume = shown_volume(controller, target, channel);
    cell::value_text(ui, &db_text(volume), 8);
}

/// Give the volume of a channel: the automation value while a lane plays.
fn shown_volume(controller: &Controller, target: ChannelTarget, channel: &ChannelModel) -> f32 {
    controller
        .automated_value(
            AutomationOwner::of_channel(target),
            AutomationTarget::Volume,
        )
        .unwrap_or(channel.volume)
}

/// Show the volume fader and the meter of a channel, `height` points high.
fn volume_row(
    ui: &mut Ui,
    context: &StripContext<'_>,
    target: ChannelTarget,
    channel: &ChannelModel,
    height: f32,
    actions: &mut Vec<Action>,
) {
    let StripContext {
        controller, meters, ..
    } = *context;
    let owner = AutomationOwner::of_channel(target);
    let automated = controller.automated_value(owner, AutomationTarget::Volume);
    let mut volume = automated.unwrap_or(channel.volume);
    let response = volume_fader(ui, &mut volume, height);
    if automated.is_some() {
        ui.painter().rect_stroke(
            response.rect,
            2.0,
            eframe::egui::Stroke::new(1.0, super::theme::Palette::of_ui(ui).record),
            eframe::egui::StrokeKind::Outside,
        );
    }
    if response.changed() {
        actions.push(Action::Channel(target, ChannelParam::Volume(volume)));
    }
    super::knob_link::mark(ui, response.rect, LearnTarget::Volume(target));
    learn_menu(&response, controller, LearnTarget::Volume(target), actions);
    let sides = meters.get(&target).copied().unwrap_or_default();
    stereo_meter(ui, &sides, height);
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

/// Show the effects of a track as short lines with an on or off mark. A click
/// selects the device in the device panel.
fn device_list(ui: &mut Ui, track: &TrackModel, actions: &mut Vec<Action>) {
    if track.devices.is_empty() {
        ui.weak("No effects");
        return;
    }
    for device in &track.devices {
        let mark = if device.bypass { "○" } else { "●" };
        let mut text = RichText::new(format!("{mark} {}", device.name())).small();
        if device.bypass {
            text = text.weak();
        }
        if ui
            .add(
                eframe::egui::Label::new(text)
                    .truncate()
                    .sense(Sense::click()),
            )
            .hint("Click to show the device in the device panel")
            .clicked()
        {
            actions.push(Action::SelectDevice(
                ChannelTarget::Track(track.id),
                device.id,
            ));
        }
    }
}

/// The drag payload of a track: the user drags a track to a new position.
#[derive(Debug, Clone, Copy)]
pub struct TrackDrag(pub TrackId);

/// Show a handle that drags a track to a new position.
///
/// The handle also gives the track menu on a right-click, like the rest of
/// the header: without it the handle took the right-click and showed nothing.
pub fn drag_handle(
    ui: &mut Ui,
    controller: &Controller,
    track: &sounder_model::TrackModel,
    actions: &mut Vec<Action>,
) {
    ui.dnd_drag_source(
        Id::unique(("track drag", track.id.0)),
        TrackDrag(track.id),
        |ui| {
            ui.weak("⠿");
        },
    )
    .response
    .hint("Drag the track to a new position. Right-click for the track menu.")
    .context_menu(|ui| menus::track_menu(ui, controller, track, actions));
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

/// Show the output of a track, its track delay and its crossfader side.
fn routing_row(
    ui: &mut Ui,
    project: &sounder_model::Project,
    track: &TrackModel,
    actions: &mut Vec<Action>,
) {
    let output = track
        .routing
        .output
        .and_then(|id| project.track(id))
        .map_or_else(|| "Master".to_owned(), |t| t.name.clone());
    ui.weak(format!("→ {output}"))
        .hint("The output of the track. Right-click the strip → Routing → Output");
    if let Some(input) = track.routing.audio_input
        && let Some(source) = project.track(input.track)
    {
        ui.weak(format!("← {} ({})", source.name, input.tap.label()))
            .hint("The audio input from another track. It plays with monitor In or when armed");
    }
    ui.horizontal(|ui| {
        let mut delay = track.routing.delay_ms;
        let limit = sounder_model::MAX_TRACK_DELAY_MS;
        let drag = DragValue::new(&mut delay)
            .range(-limit..=limit)
            .speed(0.1)
            .fixed_decimals(1)
            .suffix(" ms");
        // `-500.0 ms`.
        let response = cell::drag_box(ui, drag, 9)
            .hint("Track delay: a positive value plays later, a negative value earlier");
        if response.drag_stopped() || (response.changed() && !response.dragged()) {
            actions.push(Action::Routing(RoutingAction::Delay(track.id, delay)));
        }
        for side in [sounder_model::Crossfade::A, sounder_model::Crossfade::B] {
            let on = track.routing.crossfade == side;
            if ui
                .add(Button::new(side.label()).selected(on))
                .hint("Put the track on this side of the crossfader")
                .clicked()
            {
                let new = if on {
                    sounder_model::Crossfade::None
                } else {
                    side
                };
                actions.push(Action::Routing(RoutingAction::Crossfade(track.id, new)));
            }
        }
    });
}

/// Show the CPU load of a track, in the warning color for a heavy track, or
/// "Frozen" for a frozen track.
fn cpu_line(ui: &mut Ui, load: f32, heavy: bool, frozen: bool) {
    if frozen {
        ui.weak("Frozen · CPU low")
            .hint("The track plays its audio. Unfreeze it in the track menu to edit it");
        return;
    }
    let text = format!("CPU {}", percent(load));
    let label = if heavy {
        ui.colored_label(super::theme::Palette::of_ui(ui).warning, text)
    } else {
        ui.label(text)
    };
    label.hint(
        "The processing time of the track as a part of the audio time. \
         A heavy track: Freeze it in the track menu (right-click)",
    );
}
