//! The mixer channels: volume, pan, mute, solo, return tracks and sends.

use sounder_engine::{ChannelParam, ChannelTarget, Command, ReturnId, TrackId};
use sounder_model::AutomationTarget;

use super::Controller;

impl Controller {
    /// Change a value of a mixer channel.
    ///
    /// # Errors
    ///
    /// Gives a message if the channel does not exist, or for a solo of the master track.
    pub fn set_channel(
        &mut self,
        target: ChannelTarget,
        param: ChannelParam,
    ) -> Result<(), String> {
        if target == ChannelTarget::Master && matches!(param, ChannelParam::Solo(_)) {
            return Err("The master track has no solo.".into());
        }
        if !self.project.has_channel(target) {
            return Err(format!("Channel {target} is gone. Select another track."));
        }
        let (label, kind) = match param {
            ChannelParam::Volume(_) => ("Volume", "volume"),
            ChannelParam::Pan(_) => ("Pan", "pan"),
            ChannelParam::Mute(_) => ("Mute", "mute"),
            ChannelParam::Solo(_) => ("Solo", "solo"),
        };
        self.checkpoint(label, Some(&format!("{kind} {target}")));
        let channel = self
            .project
            .channel_mut(target)
            .ok_or_else(|| format!("Channel {target} is gone. Select another track."))?;
        match param {
            ChannelParam::Volume(volume) => channel.volume = volume,
            ChannelParam::Pan(pan) => channel.pan = pan,
            ChannelParam::Mute(mute) => channel.mute = mute,
            ChannelParam::Solo(solo) => channel.solo = solo,
        }
        self.send(Command::SetChannel(target, param));
        let automation = match param {
            ChannelParam::Volume(volume) => Some((AutomationTarget::Volume, volume)),
            ChannelParam::Pan(pan) => Some((AutomationTarget::Pan, pan)),
            ChannelParam::Mute(mute) => Some((AutomationTarget::Mute, f32::from(u8::from(mute)))),
            ChannelParam::Solo(_) => None,
        };
        if let Some((automation, value)) = automation {
            self.touch_parameter(target, automation, value);
        }
        Ok(())
    }

    /// Solo one channel only: the other tracks (for a track) or the other
    /// return tracks (for a return track) lose their solo, in one undo step.
    /// If the channel is the only soloed channel, its solo goes off.
    ///
    /// # Errors
    ///
    /// Gives a message if the channel does not exist, or for the master track.
    pub fn solo_exclusive(&mut self, target: ChannelTarget) -> Result<(), String> {
        let group: Vec<ChannelTarget> = match target {
            ChannelTarget::Track(_) => self
                .project
                .tracks()
                .iter()
                .map(|t| ChannelTarget::Track(t.id))
                .collect(),
            ChannelTarget::Return(_) => self
                .project
                .returns()
                .iter()
                .map(|r| ChannelTarget::Return(r.id))
                .collect(),
            ChannelTarget::Master => return Err("The master track has no solo.".into()),
        };
        if !group.contains(&target) {
            return Err(format!("Channel {target} is gone. Select another track."));
        }
        let soloed = |c: &Self, t: ChannelTarget| c.project.channel(t).is_some_and(|m| m.solo);
        let only = soloed(self, target)
            && group
                .iter()
                .all(|other| *other == target || !soloed(self, *other));
        let changes: Vec<(ChannelTarget, bool)> = group
            .iter()
            .map(|other| (*other, *other == target && !only))
            .filter(|(other, solo)| soloed(self, *other) != *solo)
            .collect();
        if changes.is_empty() {
            return Ok(());
        }
        self.checkpoint("Solo", None);
        for (channel, solo) in changes {
            if let Some(model) = self.project.channel_mut(channel) {
                model.solo = solo;
            }
            self.send(Command::SetChannel(channel, ChannelParam::Solo(solo)));
        }
        Ok(())
    }

    /// Turn "solo safe" of a return track on or off: a solo safe return
    /// track plays while other return tracks are soloed.
    ///
    /// # Errors
    ///
    /// Gives a message if the return track does not exist.
    pub fn set_solo_safe(&mut self, id: ReturnId, safe: bool) -> Result<(), String> {
        let target = ChannelTarget::Return(id);
        let channel = self
            .project
            .channel(target)
            .ok_or_else(|| format!("Return track {id} is gone. Select another return track."))?;
        if channel.solo_safe == safe {
            return Ok(());
        }
        self.checkpoint("Solo safe", None);
        if let Some(model) = self.project.channel_mut(target) {
            model.solo_safe = safe;
        }
        self.rebuild_graph();
        Ok(())
    }

    /// Add a return track. An empty name gives a default name.
    pub fn add_return(&mut self, name: &str) -> ReturnId {
        let name = if name.is_empty() {
            format!("Return {}", self.project.returns().len() + 1)
        } else {
            name.to_owned()
        };
        self.checkpoint("Add return track", None);
        let id = self.project.add_return(name);
        self.rebuild_graph();
        id
    }

    /// Remove a return track and all sends to it.
    ///
    /// # Errors
    ///
    /// Gives a message if the return track does not exist.
    pub fn remove_return(&mut self, id: ReturnId) -> Result<(), String> {
        self.project
            .return_track(id)
            .ok_or_else(|| format!("Return track {id} is gone. Select another return track."))?;
        self.checkpoint("Remove return track", None);
        self.project
            .remove_return(id)
            .ok_or_else(|| format!("Return track {id} is gone. Select another return track."))?;
        self.rebuild_graph();
        Ok(())
    }

    /// Set a send from a track to a return track. `level` is a linear gain.
    ///
    /// # Errors
    ///
    /// Gives a message if the track or the return track does not exist.
    pub fn set_send(
        &mut self,
        track: TrackId,
        target: ReturnId,
        level: f32,
        pre_fader: bool,
    ) -> Result<(), String> {
        if self.project.track(track).is_none() || self.project.return_track(target).is_none() {
            return Err(format!(
                "Track {track} or return track {target} is gone. Select others."
            ));
        }
        self.checkpoint("Send", Some(&format!("send {track} {target}")));
        self.project
            .set_send(track, target, level, pre_fader)
            .ok_or_else(|| {
                format!("Track {track} or return track {target} is gone. Select others.")
            })?;
        self.send(Command::SetSend {
            track,
            target,
            level,
            pre_fader,
        });
        self.touch_parameter(
            ChannelTarget::Track(track),
            AutomationTarget::Send(target),
            level,
        );
        Ok(())
    }
}
