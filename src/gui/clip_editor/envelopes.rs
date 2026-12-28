//! The clip envelopes under the notes.

use eframe::egui::{self, Button, Color32, Pos2, Rect, RichText, Ui, Vec2};
use sounder_engine::ChannelTarget;
use sounder_model::automation::lane;
use sounder_model::{AutomationLane, AutomationOwner, AutomationTarget, Envelope};

use super::ClipEditorUi;
use super::note_paint::play_line;
use super::snap::snap_tick;
use crate::controller::{ClipRef, Controller, TargetInfo};
use crate::gui::actions::{Action, AutomationAction, ShowAction};
use crate::gui::envelope::{self, LaneEdit, LaneState};
use crate::gui::info::Hint;

/// The height of the clip envelope editor in points.
pub(super) const ENVELOPE_HEIGHT: f32 = 110.0;

/// The state of the clip envelope editor.
pub(super) struct EnvelopeView {
    /// Tells if the envelopes of a MIDI clip or of a timeline clip show.
    pub(super) shows: bool,
    /// The parameter of the editor.
    pub(super) target: AutomationTarget,
    /// The points and their drags.
    pub(super) lanes: LaneState,
    /// The description of the parameter for a channel, and the project revision
    /// that it is from.
    info: Option<(u64, ChannelTarget, TargetInfo)>,
    /// The clip of the last frame, to select an envelope with points for a new clip.
    clip: Option<ClipRef>,
}

impl Default for EnvelopeView {
    fn default() -> Self {
        Self {
            shows: false,
            target: AutomationTarget::Volume,
            lanes: LaneState::default(),
            info: None,
            clip: None,
        }
    }
}

impl EnvelopeView {
    /// Show the first envelope with points of `lanes` for a new clip.
    fn follow_clip(&mut self, clip: Option<ClipRef>, lanes: &[AutomationLane]) {
        if self.clip != clip {
            self.clip = clip;
            if let Some(first) = lanes.iter().find(|l| !l.envelope.is_empty()) {
                self.target = first.target;
            }
        }
    }

    /// Give the description of the parameter. A parameter that `channel` does not have
    /// becomes the volume.
    ///
    /// The description of a plugin parameter reads the full parameter list: it is
    /// made again only after a change of the project or of the parameter.
    fn target_info(
        &mut self,
        controller: &Controller,
        channel: ChannelTarget,
    ) -> Option<TargetInfo> {
        let revision = controller.project().revision();
        let known = (self.info.as_ref())
            .filter(|(of, at, info)| (*of, *at, info.target) == (revision, channel, self.target));
        if known.is_none() {
            let info = controller
                .target_info(channel, self.target)
                .or_else(|| controller.target_info(channel, AutomationTarget::Volume))?;
            self.target = info.target;
            self.info = Some((revision, channel, info));
        }
        self.info.as_ref().map(|(_, _, info)| info.clone())
    }
}

/// Show the clip envelopes of a slot or of a timeline clip: a button for the
/// parameter and the lane editor.
pub(super) fn clip_envelopes(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ClipEditorUi,
    (owner, length): (AutomationOwner, f64),
    rect: Rect,
    actions: &mut Vec<Action>,
) {
    let track = owner.channel();
    let lanes = controller.project().lanes(owner).unwrap_or_default();
    state.envelope.follow_clip(state.clip, lanes);
    let Some(info) = state.envelope.target_info(controller, track) else {
        return;
    };
    let shown = ShownEnvelope {
        owner,
        envelope: lane(lanes, info.target).map(|l| &l.envelope),
        base: controller.value_on(track, info.target, info.scale),
        info,
        length,
    };
    let header = Rect::from_min_size(
        rect.min + Vec2::new(0.0, 2.0),
        Vec2::new(rect.width(), 22.0),
    );
    envelope_bar(ui, header, &shown, state.play, actions);
    let lane_rect = Rect::from_min_max(
        Pos2::new(rect.left() + state.view.margins[0], header.bottom() + 4.0),
        rect.max - Vec2::new(state.view.margins[1], 2.0),
    );
    envelope_lane(ui, controller, state, &shown, lane_rect, actions);
}

/// The envelope of the chosen parameter.
struct ShownEnvelope<'a> {
    owner: AutomationOwner,
    info: TargetInfo,
    /// The points, or `None` for a parameter without an envelope.
    envelope: Option<&'a Envelope>,
    /// The value of the track without the envelope.
    base: Option<f32>,
    /// The length of the clip content in ticks.
    length: f64,
}

/// The row over the curve: the parameter, "Clear" and the value now.
fn envelope_bar(
    ui: &mut Ui,
    rect: Rect,
    shown: &ShownEnvelope<'_>,
    play: Option<f64>,
    actions: &mut Vec<Action>,
) {
    let (owner, info, envelope) = (shown.owner, &shown.info, shown.envelope);
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Clip envelope").strong())
                .hint("While the clip plays, its envelopes replace the arrangement automation of the track. They repeat with the clip.");
            let size = Vec2::new(220.0, ui.spacing().interact_size.y);
            let choose = ui
                .add_sized(size, Button::new(info.name()).truncate().right_text("⏷"))
                .hint_with(|| {
                    format!("{}: click to find another parameter of the track", info.name())
                });
            if choose.clicked() {
                actions.push(ShowAction::ChooseClipEnvelope(owner, choose.rect).into());
            }
            let has_points = envelope.is_some_and(|envelope| !envelope.is_empty());
            if ui
                .add_enabled(has_points, Button::new("Clear"))
                .why("Clear: the envelope has no points")
                .hint("Remove the points of this envelope")
                .clicked()
            {
                actions.push(AutomationAction::Clear(owner, Some(info.target)).into());
            }
            // D14: the value now, at the play position or without automation.
            let played = play
                .and_then(|tick| envelope?.value_at(tick, info.scale.holds()));
            let (value, hint) = match played {
                Some(value) => (value, "The value of the envelope at the play position"),
                None => (
                    shown.base.unwrap_or_default(),
                    "The value of the track without this envelope",
                ),
            };
            ui.label(RichText::new(info.scale.format(value)).strong())
                .hint(hint);
        });
    });
}

/// The curve of the envelope with the play position and the end of the clip.
fn envelope_lane(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ClipEditorUi,
    shown: &ShownEnvelope<'_>,
    rect: Rect,
    actions: &mut Vec<Action>,
) {
    let (owner, info, length) = (shown.owner, &shown.info, shown.length);
    let axis = state.view.axis(rect.left());
    let points = shown.envelope.map_or(&[][..], |envelope| envelope.points());
    let signature = controller.settings().time_signature;
    let edit = LaneEdit {
        owner,
        target: info.target,
        points,
        scale: info.scale,
        overridden: false,
        color: Color32::from_rgb(255, 170, 60),
        base: shown.base,
        signature,
        cycle: state.snap_step(signature),
        shape_values: &|range| controller.shape_values(owner, info.target, range),
    };
    let step = state.snap_step(signature);
    let snap = move |tick: f64| snap_tick(tick, step).clamp(0.0, length.max(1.0));
    envelope::show_lane(
        ui,
        rect,
        rect,
        &axis,
        &edit,
        &snap,
        &mut state.envelope.lanes,
        actions,
    );
    play_line(ui, rect, &axis, state.play);
    // The end of the clip content.
    let end = axis.x_of(length);
    if rect.x_range().contains(end) {
        ui.painter_at(rect).rect_filled(
            Rect::from_min_max(Pos2::new(end, rect.top()), rect.max),
            0.0,
            Color32::from_black_alpha(90),
        );
    }
}
