//! The clip envelopes under the notes.

use eframe::egui::{self, Button, Color32, Pos2, Rect, RichText, Ui, Vec2};
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_engine::ChannelTarget;
use sounder_model::automation::lane;
use sounder_model::{AutomationOwner, AutomationTarget};

use super::ClipEditorUi;
use super::note_paint::play_line;
use crate::controller::{Controller, TargetInfo};
use crate::gui::actions::{Action, AutomationAction, ShowAction};
use crate::gui::envelope::{self, LaneEdit, TimeAxis};
use crate::gui::info::Hint;

/// Show the clip envelopes of a slot or of a timeline clip: a button for the
/// parameter and the lane editor.
pub(super) fn clip_envelopes(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ClipEditorUi,
    owner: AutomationOwner,
    length: f64,
    rect: Rect,
    actions: &mut Vec<Action>,
) {
    let track = owner.channel();
    let lanes = controller.project().lanes(owner).unwrap_or_default();
    if state.envelope_clip != state.clip {
        // A new clip: show its first envelope with points.
        state.envelope_clip = state.clip;
        if let Some(first) = lanes.iter().find(|l| !l.envelope.is_empty()) {
            state.envelope_target = first.target;
        }
    }
    let Some(info) = state.envelope_info(controller, track) else {
        return;
    };
    let envelope = lane(lanes, info.target).map(|l| &l.envelope);
    let base = controller.value_on(track, info.target, info.scale);
    let header = Rect::from_min_size(
        rect.min + Vec2::new(0.0, 2.0),
        Vec2::new(rect.width(), 22.0),
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(header), |ui| {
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
            let played = state
                .play
                .and_then(|tick| envelope?.value_at(tick, info.scale.holds()));
            let (value, hint) = match played {
                Some(value) => (value, "The value of the envelope at the play position"),
                None => (
                    base.unwrap_or_default(),
                    "The value of the track without this envelope",
                ),
            };
            ui.label(RichText::new(info.scale.format(value)).strong())
                .hint(hint);
        });
    });

    let lane_rect = Rect::from_min_max(
        Pos2::new(rect.left() + state.margins[0], header.bottom() + 4.0),
        rect.max - Vec2::new(state.margins[1], 2.0),
    );
    let axis = TimeAxis {
        left: lane_rect.left(),
        scroll: state.scroll,
        points_per_tick: f64::from(state.zoom) / f64::from(TICKS_PER_QUARTER),
    };
    let points = envelope.map_or(&[][..], |envelope| envelope.points());
    let signature = controller.settings().time_signature;
    let edit = LaneEdit {
        owner,
        target: info.target,
        points,
        scale: info.scale,
        overridden: false,
        color: Color32::from_rgb(255, 170, 60),
        base,
        signature,
        cycle: state.snap_step(signature),
        shape_values: &|range| controller.shape_values(owner, info.target, range),
    };
    let step = state.snap_step(signature);
    let snap = move |tick: f64| {
        match step {
            Some(step) => (tick / step).round() * step,
            None => tick.round(),
        }
        .clamp(0.0, length.max(1.0))
    };
    envelope::show_lane(
        ui,
        lane_rect,
        lane_rect,
        &axis,
        &edit,
        &snap,
        &mut state.lanes,
        actions,
    );
    play_line(ui, lane_rect, &axis, state.play);
    // The end of the clip content.
    let end = axis.x_of(length);
    if lane_rect.x_range().contains(end) {
        ui.painter_at(lane_rect).rect_filled(
            Rect::from_min_max(Pos2::new(end, lane_rect.top()), lane_rect.max),
            0.0,
            Color32::from_black_alpha(90),
        );
    }
}

impl ClipEditorUi {
    /// Give the description of the parameter of the clip envelope editor. A
    /// parameter that `channel` does not have becomes the volume.
    ///
    /// The description of a plugin parameter reads the full parameter list: it is
    /// made again only after a change of the project or of the parameter.
    fn envelope_info(
        &mut self,
        controller: &Controller,
        channel: ChannelTarget,
    ) -> Option<TargetInfo> {
        let revision = controller.project().revision();
        let known = self.envelope_info.as_ref().filter(|(of, at, info)| {
            (*of, *at, info.target) == (revision, channel, self.envelope_target)
        });
        if known.is_none() {
            let info = controller
                .target_info(channel, self.envelope_target)
                .or_else(|| controller.target_info(channel, AutomationTarget::Volume))?;
            self.envelope_target = info.target;
            self.envelope_info = Some((revision, channel, info));
        }
        self.envelope_info.as_ref().map(|(_, _, info)| info.clone())
    }
}
