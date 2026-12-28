//! Song edits: locators, the tempo map and the time signature changes.
//!
//! Each edit is one undo step. A change of the tempo map compiles a new render
//! graph (the graph carries the tempo changes to the transport) and renders the
//! warped clips again for the tempo at their start.

use sounder_core::time::{MAX_TEMPO, MIN_TEMPO, TimeSignature};
use sounder_model::{Locator, POINT_EPSILON, SignatureChange, TempoPoint};

use super::Controller;
use super::undo::Step;

impl Controller {
    // --- Locators ---

    /// Add a locator at `tick`. An empty name gives "Locator N". Give its index.
    pub fn add_locator(&mut self, tick: f64, name: &str) -> usize {
        self.edit(Step::quiet("Add locator"), |project| {
            let song = project.song_mut();
            let name = if name.trim().is_empty() {
                format!("Locator {}", song.locators.len() + 1)
            } else {
                name.trim().to_owned()
            };
            let tick = tick.max(0.0);
            song.locators.push(Locator { tick, name });
            song.sort();
            song.locators
                .iter()
                .rposition(|l| l.tick == tick)
                .unwrap_or_default()
        })
    }

    /// Rename the locator at `index`.
    ///
    /// # Errors
    ///
    /// Gives a message if the locator does not exist or the name is empty.
    pub fn rename_locator(&mut self, index: usize, name: &str) -> Result<(), String> {
        self.locator(index)?;
        if name.trim().is_empty() {
            return Err("A locator needs a name.".into());
        }
        self.edit(Step::quiet("Rename locator"), |project| {
            project.song_mut().locators[index].name = name.trim().to_owned();
        });
        Ok(())
    }

    /// Move the locator at `index` to `tick`. Give its new index.
    ///
    /// # Errors
    ///
    /// Gives a message if the locator does not exist.
    pub fn move_locator(&mut self, index: usize, tick: f64) -> Result<usize, String> {
        let name = self.locator(index)?.name.clone();
        let step = Step::quiet("Move locator").merge(format!("move locator {name}"));
        let index = self.edit(step, |project| {
            let song = project.song_mut();
            song.locators[index].tick = tick.max(0.0);
            song.sort();
            song.locators
                .iter()
                .position(|l| l.name == name && l.tick == tick.max(0.0))
                .unwrap_or_default()
        });
        Ok(index)
    }

    /// Remove the locator at `index`.
    ///
    /// # Errors
    ///
    /// Gives a message if the locator does not exist.
    pub fn remove_locator(&mut self, index: usize) -> Result<(), String> {
        self.locator(index)?;
        self.edit(Step::quiet("Remove locator"), |project| {
            project.song_mut().locators.remove(index);
        });
        Ok(())
    }

    /// Go to the locator at `index`.
    ///
    /// # Errors
    ///
    /// Gives a message if the locator does not exist.
    pub fn locate_locator(&mut self, index: usize) -> Result<(), String> {
        let tick = self.locator(index)?.tick;
        self.locate(tick);
        Ok(())
    }

    /// Go to the next locator after the play position (`next`), or to the
    /// last one before it. Give the locator position in ticks.
    ///
    /// # Errors
    ///
    /// Gives a message if there is no such locator.
    pub fn jump_to_locator(&mut self, next: bool) -> Result<f64, String> {
        let position = self.settings.position;
        let song = self.project.song();
        let locator = if next {
            song.next_locator(position)
        } else {
            song.previous_locator(position)
        };
        let tick = locator.map(|l| l.tick).ok_or_else(|| {
            if next {
                "No locator after the play position.".to_owned()
            } else {
                "No locator before the play position.".to_owned()
            }
        })?;
        self.locate(tick);
        Ok(tick)
    }

    fn locator(&self, index: usize) -> Result<&Locator, String> {
        self.project
            .song()
            .locators
            .get(index)
            .ok_or_else(|| format!("Locator {} is gone. Select another locator.", index + 1))
    }

    // --- Tempo map ---

    /// Add a tempo point. A point at the same position gets the new values.
    /// Give its index.
    ///
    /// # Errors
    ///
    /// Gives a message if the tempo is not 20 to 999 BPM.
    pub fn add_tempo_point(&mut self, tick: f64, tempo: f64, ramp: bool) -> Result<usize, String> {
        check_tempo(tempo)?;
        let index = self.edit(Step::quiet("Add tempo point"), |project| {
            let tick = tick.max(0.0);
            let song = project.song_mut();
            song.tempo.retain(|p| (p.tick - tick).abs() > POINT_EPSILON);
            song.tempo.push(TempoPoint { tick, tempo, ramp });
            song.sort();
            song.tempo
                .iter()
                .position(|p| p.tick == tick)
                .unwrap_or_default()
        });
        self.tempo_map_changed();
        Ok(index)
    }

    /// Move the tempo point at `index` to `tick` with the tempo `tempo`. Give its new index.
    ///
    /// # Errors
    ///
    /// Gives a message if the point does not exist or the tempo is not valid.
    pub fn move_tempo_point(
        &mut self,
        index: usize,
        tick: f64,
        tempo: f64,
    ) -> Result<usize, String> {
        check_tempo(tempo)?;
        let ramp = self.tempo_point(index)?.ramp;
        let step = Step::quiet("Move tempo point").merge(format!("move tempo point {index}"));
        let new_index = self.edit(step, |project| {
            let tick = tick.max(0.0);
            let song = project.song_mut();
            song.tempo.remove(index);
            song.tempo.retain(|p| (p.tick - tick).abs() > POINT_EPSILON);
            song.tempo.push(TempoPoint { tick, tempo, ramp });
            song.sort();
            song.tempo
                .iter()
                .position(|p| p.tick == tick)
                .unwrap_or_default()
        });
        self.tempo_map_changed();
        Ok(new_index)
    }

    /// Turn the ramp to the next tempo point on or off.
    ///
    /// # Errors
    ///
    /// Gives a message if the point does not exist.
    pub fn set_tempo_ramp(&mut self, index: usize, ramp: bool) -> Result<(), String> {
        self.tempo_point(index)?;
        self.edit(Step::quiet("Tempo ramp"), |project| {
            project.song_mut().tempo[index].ramp = ramp;
        });
        self.tempo_map_changed();
        Ok(())
    }

    /// Remove the tempo point at `index`.
    ///
    /// # Errors
    ///
    /// Gives a message if the point does not exist.
    pub fn remove_tempo_point(&mut self, index: usize) -> Result<(), String> {
        self.tempo_point(index)?;
        self.edit(Step::quiet("Remove tempo point"), |project| {
            project.song_mut().tempo.remove(index);
        });
        self.tempo_map_changed();
        Ok(())
    }

    /// Add a time signature change at the bar line at or after `tick`. Give its index.
    ///
    /// # Errors
    ///
    /// Gives a message if the time signature is not valid.
    pub fn add_signature_change(
        &mut self,
        tick: f64,
        signature: TimeSignature,
    ) -> Result<usize, String> {
        // The change starts on a bar line of the signature before it.
        let state = self.tempo_timeline_48k().state_at(tick.max(0.0));
        let bar = f64::from(state.signature.ticks_per_bar());
        let tick =
            state.bar_origin + ((tick.max(0.0) - state.bar_origin) / bar - 1e-9).ceil() * bar;
        let index = self.edit(Step::quiet("Add time signature change"), |project| {
            let song = project.song_mut();
            song.signatures
                .retain(|c| (c.tick - tick).abs() > POINT_EPSILON);
            song.signatures.push(SignatureChange {
                tick,
                numerator: signature.numerator(),
                denominator: signature.denominator(),
            });
            song.sort();
            song.signatures
                .iter()
                .position(|c| c.tick == tick)
                .unwrap_or_default()
        });
        self.tempo_map_changed();
        Ok(index)
    }

    /// Remove the time signature change at `index`.
    ///
    /// # Errors
    ///
    /// Gives a message if the change does not exist.
    pub fn remove_signature_change(&mut self, index: usize) -> Result<(), String> {
        if index >= self.project.song().signatures.len() {
            return Err(format!(
                "Time signature change {} is gone. Select another change.",
                index + 1
            ));
        }
        self.edit(Step::quiet("Remove time signature change"), |project| {
            project.song_mut().signatures.remove(index);
        });
        self.tempo_map_changed();
        Ok(())
    }

    /// Give the tempo (BPM) that plays: of the grid, or of the song at its position.
    pub fn tempo_at_position(&self) -> f64 {
        if self.is_grid_playing() {
            return self.play_tempo();
        }
        self.tempo_timeline_48k().tempo_at(self.settings.position)
    }

    fn tempo_point(&self, index: usize) -> Result<TempoPoint, String> {
        self.project
            .song()
            .tempo
            .get(index)
            .copied()
            .ok_or_else(|| format!("Tempo point {} is gone. Select another point.", index + 1))
    }

    /// Send the new tempo map to the engine and render the warped clips again.
    pub(super) fn tempo_map_changed(&mut self) {
        self.rebuild_graph();
        self.refresh_warp();
    }
}

/// Check a tempo of a tempo point.
fn check_tempo(tempo: f64) -> Result<(), String> {
    if (MIN_TEMPO..=MAX_TEMPO).contains(&tempo) {
        Ok(())
    } else {
        Err(format!("The tempo must be {MIN_TEMPO} to {MAX_TEMPO} BPM."))
    }
}

#[cfg(test)]
mod tests;
