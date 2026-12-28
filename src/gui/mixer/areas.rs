//! The areas of the mixer: the tracks, the return tracks, their titles and the bands of the groups.

use eframe::egui::{
    Align, Align2, Button, Color32, DragAndDrop, Id, Pos2, Rect, Response, RichText, ScrollArea,
    Sense, Ui, UiBuilder, Vec2, Vec2b, pos2, vec2,
};
use sounder_engine::ChannelTarget;

use super::drag::TrackDrag;
use super::layout::{GAP, GROUP_GAP, HEADER, Places, TrackPlace};
use super::{Context, MixerUi, bars, strip};
use crate::controller::{NewTrack, Place};
use crate::gui::actions::{Action, MixerAction, SelectAction, ShowAction, TrackAction};
use crate::gui::groups::{self, BAND, Order, Run, Runs};
use crate::gui::info::Hint;
use crate::gui::theme::{GROUP_TINT, Palette};
use crate::gui::{View, edge_scroll, label_font, menus};

/// Show the strips of the three areas. They scroll up and down together in a low mixer.
/// `offset` sets the scroll of the tracks.
pub(super) fn strips(
    ui: &mut Ui,
    mixer: &mut MixerUi,
    context: &Context<'_>,
    (places, offset): (&Places<'_>, Option<f32>),
    actions: &mut Vec<Action>,
) {
    let Places {
        row, columns, tall, ..
    } = places;
    let [tracks, buses, master] = columns.areas;
    let scroll = ScrollArea::vertical()
        .id_salt("mixer rows")
        .auto_shrink([false, false]);
    ui.scope_builder(UiBuilder::new().max_rect(places.body), |ui| {
        scroll.show(ui, |ui| {
            let height = context.layout.height() + columns.bar();
            let size = vec2(ui.available_width(), height);
            let (content, _) = ui.allocate_exact_size(size, Sense::hover());
            let part = |rect: Rect| Rect::from_x_y_ranges(rect.x_range(), content.y_range());
            // Without a scroll up and down, the wheel scrolls to the side.
            ui.style_mut().always_scroll_the_only_direction = !tall;
            mixer.offset = side_scroll(ui, "mixer tracks", part(tracks), offset, |ui, view| {
                tracks_area(ui, mixer, context, row, view, actions);
            });
            side_scroll(ui, "mixer returns", part(buses), None, |ui, view| {
                returns_area(ui, mixer, context, (columns.contents[1], view), actions);
            });
            let rect = strip_rect(context, content.top(), master.left());
            let channel = strip::Channel::master(context);
            strip_place(ui, mixer, context, &channel, (rect, content), actions);
        });
    });
}

/// Show the strips of the return tracks in the area `view`. `width` is the width of all.
fn returns_area(
    ui: &mut Ui,
    mixer: &mut MixerUi,
    context: &Context<'_>,
    (width, view): (f32, Rect),
    actions: &mut Vec<Action>,
) {
    let size = vec2(width.max(1.0), context.layout.height());
    let (place, _) = ui.allocate_exact_size(size, Sense::hover());
    if context.returns.is_empty() {
        let room = Rect::from_min_size(place.min, vec2(view.width(), 60.0));
        let text = "One effect for many tracks, for example a reverb. Add it with +";
        let look = (label_font(ui.style()), context.palette.text);
        bars::wrapped_text(ui, room, text, look, Align2::LEFT_TOP, 4);
    }
    for (index, ret) in context.returns.iter().enumerate() {
        let left = place.left() + index as f32 * (context.layout.width + GAP);
        let channel = strip::Channel::of_return(context, index, ret);
        let rect = strip_rect(context, place.top(), left);
        strip_place(ui, mixer, context, &channel, (rect, view), actions);
    }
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
/// part of the window that shows. `offset` sets the scroll. Give the scroll.
fn side_scroll(
    ui: &mut Ui,
    id: &str,
    rect: Rect,
    offset: Option<f32>,
    contents: impl FnOnce(&mut Ui, Rect),
) -> f32 {
    let mut child = ui.new_child(UiBuilder::new().id_salt(id).max_rect(rect));
    child.shrink_clip_rect(rect);
    child.spacing_mut().item_spacing = Vec2::ZERO;
    let mut scroll = ScrollArea::horizontal()
        .id_salt(id)
        .auto_shrink([false, false]);
    if let Some(offset) = offset {
        scroll = scroll.horizontal_scroll_offset(offset);
    }
    let side = Vec2b::new(true, false);
    let output = edge_scroll::show_area(&mut child, Id::unique(id), scroll, side, |ui| {
        let view = ui.clip_rect();
        contents(ui, view);
    });
    output.state.clamped_offset().x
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
    let paths: Vec<_> = row.iter().map(|t| (t.track.id, t.groups.clone())).collect();
    let runs = Runs::new(&paths);
    group_bands(ui, mixer, context, (row, &runs), place.min, actions);
    let mut target = None;
    for (index, track) in row.iter().enumerate() {
        let rect = strip_rect(context, place.top(), place.left() + track.left);
        let channel = strip::Channel::of_track(track.index, track.track);
        if let Some(response) = strip_place(ui, mixer, context, &channel, (rect, view), actions) {
            let drop = groups::accept_drop(
                ui,
                &response,
                controller,
                (track.index, Order::Right),
                actions,
            );
            target = drop.map(|drop| (index, drop)).or(target);
        }
    }
    // The frame of the group that takes a dragged track.
    if let Some((index, drop)) = target
        && let Some(run) = runs.around(index).find(|r| Some(r.group) == drop.group)
    {
        groups::light(ui.painter(), run_rect(context, row, run, place.min));
    }
    let left = place.left() + end;
    if row.is_empty() {
        empty_area(ui, view, layout.width, actions);
    } else if view.right() - left >= layout.width + GROUP_GAP {
        let top = place.top() + layout.bands as f32 * BAND;
        let rect = Rect::from_min_size(pos2(left + GROUP_GAP, top), vec2(layout.width, 24.0));
        add_button(ui, rect, context.palette.text, actions);
    }
    crate::gui::browser::accept_drop(ui, &background, controller, Place::NewTrack, actions);
    let free = view.with_min_x(left);
    groups::accept_drop_at_end(ui, &background, controller, free, actions);
    background.context_menu(|ui| menus::add_menu(ui, actions));
}

/// Show the button after the last track in `rect`.
fn add_button(ui: &mut Ui, rect: Rect, color: Color32, actions: &mut Vec<Action>) {
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
    let text = RichText::new("+ Track").color(color);
    child
        .menu_button(text, |ui| menus::add_menu(ui, actions))
        .response
        .hint("Add a track with an instrument, an audio track or a return track at the end");
}

/// Show the strip of `channel` in `rect` with its clicks, drops and menu, and
/// give its response. A strip out of `view` draws nothing and gives `None`, but
/// a strip that scrolls into the view or that the user drags draws.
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
    let wanted =
        crate::gui::knob_link::wanted(ui.ctx()).is_some_and(|(channel, _)| channel == target);
    let dragged = DragAndDrop::payload::<TrackDrag>(ui.ctx())
        .is_some_and(|drag| target == ChannelTarget::Track(drag.0));
    if !(reveal || wanted || dragged || view.intersects(rect)) {
        return None;
    }
    if reveal {
        // Only to the side: a low mixer area keeps its scroll up and down.
        let rect = Rect::from_x_y_ranges(rect.x_range(), ui.clip_rect().y_range());
        ui.scroll_to_rect(rect, None);
    }
    let id = Id::unique(("mixer strip", target));
    let response = ui.interact(rect, id, Sense::click());
    strip::show(ui, mixer, context, channel, (rect, &response), actions);
    if response.clicked() {
        actions.push(SelectAction::Channel(target).into());
    }
    // A double-click on the name of a track renames it.
    if response.double_clicked() && !crate::gui::track_name::is_open(ui.ctx()) {
        actions.push(ShowAction::Detail(crate::settings::DetailTab::Devices).into());
    }
    if let ChannelTarget::Return(id) = target
        && response.contains_pointer()
    {
        mixer.hovered = Some(id);
    }
    crate::gui::devices::accept_device_drop(ui, &response, context.controller, target, actions);
    response.context_menu(|ui| channel.menu(ui, context.controller, actions));
    Some(response)
}

/// Show the titles of the areas of the tracks, the return tracks and the master.
pub(super) fn area_titles(ui: &mut Ui, areas: [Rect; 3], actions: &mut Vec<Action>) {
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
             (Ctrl+Shift+B)",
        )
        .clicked()
    {
        actions.push(MixerAction::AddReturn.into());
    }
    let stroke = crate::gui::line_light::stroke(ui);
    for area in &areas[1..] {
        let x = area.left() - GROUP_GAP / 2.0;
        ui.painter().vline(x, area.y_range(), stroke);
    }
}

/// Paint a band over the tracks of each group with its name, and its color
/// behind them. A click on the name selects the group. `origin` is the top left
/// corner of the row.
fn group_bands(
    ui: &mut Ui,
    mixer: &mut MixerUi,
    context: &Context<'_>,
    (row, runs): (&[TrackPlace<'_>], &Runs),
    origin: Pos2,
    actions: &mut Vec<Action>,
) {
    for run in &runs.all {
        let Some((track, color)) = groups::group_track(context.project, run.group) else {
            continue;
        };
        let back = run_rect(context, row, run, origin);
        let tint = context.palette.group_fill(color, GROUP_TINT);
        ui.painter().rect_filled(back, 4.0, tint);
        let band = back.with_max_y(back.top() + BAND - 1.0);
        let salt = ("mixer", row[run.places.start].index);
        if groups::band(
            ui,
            context.controller,
            (track, color),
            band,
            salt,
            View::Mixer,
            actions,
        ) {
            // The band stays in the view, but the strip of the group can be out of it.
            mixer.reveal = Some(ChannelTarget::Track(track.id));
        }
    }
}

/// Give the area of the band and the strips of `run`.
fn run_rect(context: &Context<'_>, row: &[TrackPlace<'_>], run: &Run, origin: Pos2) -> Rect {
    let layout = &context.layout;
    let left = |place: usize| origin.x + row[place].left;
    Rect::from_min_max(
        pos2(left(run.places.start), origin.y + run.depth as f32 * BAND),
        pos2(
            left(run.places.end - 1) + layout.width,
            origin.y + layout.height(),
        ),
    )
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
        actions.push(TrackAction::AddDefaultMidi(None).into());
    }
    if child
        .button("+ Audio track")
        .hint("Add a track for samples and recordings (Ctrl+T)")
        .clicked()
    {
        actions.push(TrackAction::Add(NewTrack::Audio, None).into());
    }
    child.label("or drop an audio file here");
}
