//! The link from a modulator or an automation lane to the knob that it moves.
//!
//! A row of a target in a modulator box points at its knob ([`point`]): the knob
//! shows a halo in the color of the modulator while the pointer is on the row. A
//! click on the name goes to the knob ([`open`]), as a click on the header of a
//! lane in the Arrangement does. The panels then show the page,
//! the section, the pad or the rack chain with the knob ([`wanted`],
//! [`wanted_instrument`]). The knob scrolls into view and keeps the halo for
//! [`FLASH`] seconds ([`mark`]).
//!
//! There is one link at a time, in the egui memory.

use std::time::Duration;

use eframe::egui::{
    Color32, Context, FontId, Id, LayerId, Order, Rect, Stroke, StrokeKind, Ui, pos2, vec2,
};
use sounder_engine::TrackId;
use sounder_model::rack::find_device;
use sounder_model::{AutomationTarget, ChannelTarget, CollapsedBox, LearnTarget};

use super::actions::{Action, DeviceAction, ShowAction};
use crate::controller::Controller;

/// The time in seconds that a knob keeps its halo after a click on its name.
const FLASH: f64 = 2.0;

/// The frames that a link waits for its knob: a box must unfold and a page must
/// open first. A knob that no panel shows then gets no halo.
const SEEK_PASSES: u64 = 10;

/// The space around a knob that scrolls into view, in points.
const MARGIN: f32 = 12.0;

/// The knob that a modulator row points at.
#[derive(Debug, Clone, Copy)]
struct Link {
    channel: ChannelTarget,
    target: AutomationTarget,
    color: Color32,
    /// The pass of the last call of [`point`] or [`go`].
    pass: u64,
    /// Tells if a click asked for the knob and no panel has shown it yet.
    seeks: bool,
    /// The time until which the knob keeps its halo.
    until: f64,
}

impl Link {
    /// Tell if the link is to the control with the MIDI learn target `learn`.
    fn is(&self, learn: LearnTarget) -> bool {
        match (self.target, learn) {
            (AutomationTarget::Volume, LearnTarget::Volume(channel))
            | (AutomationTarget::Pan, LearnTarget::Pan(channel))
            | (AutomationTarget::Mute, LearnTarget::Mute(channel)) => channel == self.channel,
            (AutomationTarget::Crossfader, LearnTarget::Crossfader) => true,
            (AutomationTarget::Send(target), LearnTarget::Send(track, ret)) => {
                self.channel == ChannelTarget::Track(track) && target == ret
            }
            (AutomationTarget::Instrument(index), LearnTarget::Instrument(track, other)) => {
                self.channel == ChannelTarget::Track(track) && index == other
            }
            (AutomationTarget::Device(id, index), LearnTarget::Device(other, param)) => {
                id == other && index == param
            }
            _ => false,
        }
    }
}

/// Give the ID of the [`Link`] in the egui memory.
fn link_id() -> Id {
    Id::unique("modulator knob link")
}

/// Give the link, or `None` when it is over.
fn link(ctx: &Context) -> Option<Link> {
    let link = ctx.data(|d| d.get_temp::<Link>(link_id()))?;
    let pass = ctx.cumulative_pass_nr();
    let live = if link.seeks {
        pass <= link.pass + SEEK_PASSES
    } else {
        pass <= link.pass + 1 || ctx.input(|i| i.time) < link.until
    };
    live.then_some(link)
}

/// Light the knob of `target` of `channel` in this frame and the next one: the
/// pointer is on its row.
pub fn point(ctx: &Context, channel: ChannelTarget, target: AutomationTarget, color: Color32) {
    let old = link(ctx).filter(|old| (old.channel, old.target) == (channel, target));
    let link = Link {
        channel,
        target,
        color,
        pass: ctx.cumulative_pass_nr(),
        // The click on the name must reach the knob while the pointer stays.
        seeks: old.is_some_and(|old| old.seeks),
        until: old.map_or(0.0, |old| old.until),
    };
    if old.is_none() {
        // The knob can be before the row: it shows the halo in the next frame.
        ctx.request_repaint();
    }
    if !link.seeks {
        ctx.data_mut(|d| d.insert_temp(link_id(), link));
    }
}

/// Open the place of the control of `target` of `channel` and go to it (see
/// [`go`]): the boxes of its device, or the mixer for the volume, the pan, the
/// mute, a send and the crossfader. `color` is the color of its halo.
pub fn open(
    ctx: &Context,
    controller: &Controller,
    (channel, target): (ChannelTarget, AutomationTarget),
    color: Color32,
    actions: &mut Vec<Action>,
) {
    let devices = controller.project().devices(channel).unwrap_or_default();
    let mut boxes = Vec::new();
    match target {
        AutomationTarget::Device(device, _) => {
            // The device, the racks around it, or the instrument with its rack.
            let outer = devices
                .iter()
                .find(|d| find_device(std::slice::from_ref(d), device).is_some());
            match (outer, channel) {
                (Some(outer), _) => boxes.push(CollapsedBox::Device(outer.id)),
                (None, ChannelTarget::Track(track)) => {
                    boxes.push(CollapsedBox::Instrument(track));
                }
                _ => {}
            }
            boxes.push(CollapsedBox::Device(device));
        }
        AutomationTarget::Instrument(_) => {
            if let ChannelTarget::Track(track) = channel {
                boxes.push(CollapsedBox::Instrument(track));
            }
        }
        _ => actions.push(ShowAction::Tab(crate::settings::ViewTab::Mixer).into()),
    }
    for key in boxes {
        if controller.is_collapsed(key) {
            actions.push(DeviceAction::SetCollapsed(key, false).into());
        }
    }
    go(ctx, channel, target, color);
}

/// Go to the knob of `target` of `channel`: the panels show it in the next
/// frames.
pub fn go(ctx: &Context, channel: ChannelTarget, target: AutomationTarget, color: Color32) {
    let link = Link {
        channel,
        target,
        color,
        pass: ctx.cumulative_pass_nr(),
        seeks: true,
        until: 0.0,
    };
    ctx.data_mut(|d| d.insert_temp(link_id(), link));
    ctx.request_repaint();
}

/// Give the channel and the target that a click asked for and that no panel has
/// shown yet, or `None`.
pub fn wanted(ctx: &Context) -> Option<(ChannelTarget, AutomationTarget)> {
    link(ctx)
        .filter(|link| link.seeks)
        .map(|link| (link.channel, link.target))
}

/// Give the wanted parameter of the instrument of `track` (see [`wanted`]).
pub fn wanted_instrument(ctx: &Context, track: TrackId) -> Option<usize> {
    match wanted(ctx)? {
        (channel, AutomationTarget::Instrument(index)) => {
            (channel == ChannelTarget::Track(track)).then_some(index)
        }
        _ => None,
    }
}

/// Give the first of `count` controls that is the wanted one (see [`wanted`]).
/// `learn` gives the MIDI learn target of a control.
pub fn wanted_index(
    ctx: &Context,
    count: usize,
    learn: impl Fn(usize) -> Option<LearnTarget>,
) -> Option<usize> {
    let link = link(ctx).filter(|link| link.seeks)?;
    (0..count).find(|index| learn(*index).is_some_and(|learn| link.is(learn)))
}

/// Show the link on the control in `rect` with the MIDI learn target `learn`:
/// its halo, and scroll to it after a click.
pub fn mark(ui: &Ui, rect: Rect, learn: LearnTarget) {
    if let Some(link) = link(ui.ctx()).filter(|link| link.is(learn)) {
        show(ui, rect, link);
    }
}

/// Scroll to the control in `rect` if `link` waits for it, and paint its halo.
fn show(ui: &Ui, rect: Rect, mut link: Link) {
    let now = ui.input(|i| i.time);
    if link.seeks {
        ui.scroll_to_rect(rect.expand(MARGIN), None);
        link.seeks = false;
        link.until = now + FLASH;
        ui.data_mut(|d| d.insert_temp(link_id(), link));
    }
    if link.until > now {
        let left = Duration::from_secs_f64(link.until - now);
        ui.ctx().request_repaint_after(left);
    }
    halo(ui, rect, link.color, true);
}

/// Paint the halo of a control in `rect` that a source with `color` moves or can
/// move, the `strong` one for the control under the pointer or of a link.
pub fn halo(ui: &Ui, rect: Rect, color: Color32, strong: bool) {
    let (fill, width) = if strong { (0.3, 2.5) } else { (0.12, 1.5) };
    let painter = ui.painter();
    painter.rect_filled(rect.expand(1.0), 4.0, color.gamma_multiply(fill));
    painter.rect_stroke(
        rect.expand(1.0),
        4.0,
        Stroke::new(width, color),
        StrokeKind::Outside,
    );
}

/// Paint `text` on a tag in `color` above `rect`, over all other parts of the
/// window: what a click or a drop on the knob in `rect` makes.
pub fn target_tag(ctx: &Context, rect: Rect, text: String, color: Color32) {
    let layer = LayerId::new(Order::Tooltip, Id::unique("modulation target tag"));
    let painter = ctx.layer_painter(layer);
    let galley = painter.layout_no_wrap(text, FontId::proportional(12.0), Color32::BLACK);
    let size = galley.size() + vec2(10.0, 4.0);
    let center = rect.center_top() - vec2(0.0, size.y / 2.0 + 3.0);
    let screen = ctx.content_rect();
    let x = center.x.clamp(
        screen.left() + size.x / 2.0,
        (screen.right() - size.x / 2.0).max(screen.left() + size.x / 2.0),
    );
    let tag = Rect::from_center_size(pos2(x, center.y), size);
    painter.rect_filled(tag, 4.0, color);
    painter.galley(tag.min + vec2(5.0, 2.0), galley, Color32::BLACK);
}

/// Tell if the control with the MIDI learn target `learn` shows a halo.
#[cfg(test)]
pub fn lit(ctx: &Context, learn: LearnTarget) -> bool {
    link(ctx).is_some_and(|link| !link.seeks && link.is(learn))
}
