//! The menu items that render a track or a range to audio, and back.

use eframe::egui::{Button, Id, Ui};
use sounder_engine::TrackId;

use crate::controller::{Controller, RangeBounce, RenderMode};
use crate::gui::actions::{Action, RoutingAction, TrackAction};
use crate::gui::info::Hint;

/// Show the freeze items of a track: "Freeze to audio" (or "Back to MIDI"
/// for a frozen track), "Bounce to new track" and "Freeze all MIDI tracks".
pub fn freeze_items(ui: &mut Ui, controller: &Controller, id: TrackId, actions: &mut Vec<Action>) {
    let busy = controller.is_rendering();
    let Some(track) = controller.project().track(id) else {
        return;
    };
    if controller.is_frozen(id) {
        unfreeze_item(ui, id, actions);
    } else if track.is_midi()
        && ui
            .add_enabled(!busy, Button::new("Freeze to audio"))
            .why("A render runs. Wait for it to end")
            .hint(
                "Render the instrument and its effects into audio. Each MIDI clip becomes an \
                 audio clip in the same place, with the tail of its sound. Cut, warp and add \
                 effects to it like other audio. \"Back to MIDI\" gives the instrument back",
            )
            .clicked()
    {
        actions.push(Action::Routing(RoutingAction::Render(
            id,
            RenderMode::Freeze,
        )));
        ui.close();
    }
    if ui
        .add_enabled(!busy, Button::new("Bounce to new track"))
        .why("A render runs. Wait for it to end")
        .hint("Render the track after its effects to a new audio track and mute the track")
        .clicked()
    {
        actions.push(Action::Routing(RoutingAction::Render(
            id,
            RenderMode::Bounce,
        )));
        ui.close();
    }
    if ui
        .add_enabled(!busy, Button::new("Freeze all MIDI tracks"))
        .why("A render runs. Wait for it to end")
        .hint("Freeze each MIDI track to audio, as one undo step")
        .clicked()
    {
        actions.push(TrackAction::FreezeAllMidi.into());
        ui.close();
    }
}

/// Show "Bounce to audio" for the time from `start` to `end` ticks of
/// `tracks`: a submenu with the tail switch and the two places for the audio.
pub fn bounce_menu(
    ui: &mut Ui,
    controller: &Controller,
    (tracks, start, end): (&[TrackId], f64, f64),
    actions: &mut Vec<Action>,
) {
    ui.menu_button("Bounce to audio", |ui| {
        let busy = controller.is_rendering();
        let tail_id = Id::unique("bounce-tail");
        let mut tail = ui.data(|d| d.get_temp::<bool>(tail_id)).unwrap_or(true);
        ui.checkbox(&mut tail, "Keep the tail").hint(
            "Keep the note ends, the reverb and the delay after the range, at most 10 seconds. \
             Without it, the audio ends with the range",
        );
        ui.data_mut(|d| d.insert_temp(tail_id, tail));
        for (in_place, name, texts, hint) in [
            (
                false,
                "To a new track",
                [
                    "The source does not change.",
                    "The new track is muted: the song sounds the same.",
                ],
                "Render the range of each track after its effects to an audio track below it",
            ),
            (
                true,
                "In place",
                [
                    "The clips in the range go away, their audio is on a track below",
                    "with the same fader, pan and sends. Undo brings the clips back.",
                ],
                "The effects are in the audio, so the track below has no effects. The source \
                 track keeps its effects for its other clips",
            ),
        ] {
            ui.separator();
            if ui
                .add_enabled(!busy, Button::new(name))
                .why("A render runs. Wait for it to end")
                .hint(hint)
                .clicked()
            {
                let bounce = RangeBounce {
                    start,
                    end,
                    in_place,
                    tail,
                };
                actions.push(Action::Routing(RoutingAction::BounceRange(
                    tracks.to_vec(),
                    bounce,
                )));
                ui.close();
            }
            for text in texts {
                ui.label(text);
            }
        }
    });
}

/// Show "Freeze track to audio" for a MIDI clip of track `id`: it freezes
/// the whole track, and each MIDI clip becomes an audio clip in its place.
pub fn freeze_clip_item(
    ui: &mut Ui,
    controller: &Controller,
    id: TrackId,
    actions: &mut Vec<Action>,
) {
    if ui
        .add_enabled(
            !controller.is_rendering(),
            Button::new("Freeze track to audio"),
        )
        .why("A render runs. Wait for it to end")
        .hint(
            "Render the instrument and the effects of the track into audio. Each MIDI clip \
             of the track becomes an audio clip in the same place",
        )
        .clicked()
    {
        actions.push(Action::Routing(RoutingAction::Render(
            id,
            RenderMode::Freeze,
        )));
        ui.close();
    }
}

/// Show "Back to MIDI…" of a frozen track: a submenu asks first, because the
/// edits of the audio clips go away.
pub fn unfreeze_item(ui: &mut Ui, id: TrackId, actions: &mut Vec<Action>) {
    ui.menu_button("Back to MIDI…", |ui| {
        ui.label("The instrument, the effects and the MIDI clips come back.");
        ui.label("The edits of the audio clips after the freeze go away.");
        if ui
            .button("Back to MIDI")
            .hint("Unfreeze: put the instrument track back in place of the audio track")
            .clicked()
        {
            actions.push(Action::Routing(RoutingAction::Unfreeze(id)));
            ui.close();
        }
    });
}
