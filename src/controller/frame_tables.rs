//! The frame tables of the plugin MDRC: wave, pitch, pulse width and cutoff on the frames.
//!
//! The tables are a line of the plugin state (see [`sounder_mdrc::FrameTables`]). A change loads
//! the state with the new line into the running plugin, and a note that sounds goes on. The model
//! keeps the state.

use sounder_mdrc::{FrameTables, decode_frame_tables, replace_frame_tables};
use sounder_plugin::Owner;

use super::mods::ModOwner;
use super::{Controller, NoticeKind};

/// The undo label of a change of the tables.
const LABEL: &str = "Frame tables";

impl Controller {
    /// Give the frame tables of the MDRC of `owner`.
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument is not an MDRC.
    pub fn frame_tables(&self, owner: ModOwner) -> Result<FrameTables, String> {
        Ok(self.project_frame_tables(self.mdrc(owner)?))
    }

    /// Replace the frame tables of the MDRC of `owner` in one undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument is not an MDRC or the plugin cannot load the state.
    pub fn set_frame_tables(
        &mut self,
        owner: ModOwner,
        tables: &FrameTables,
    ) -> Result<(), String> {
        self.set_frame_tables_merged(owner, tables, None)
    }

    /// Replace the frame tables of the MDRC of `owner`, as
    /// [`set_frame_tables`](Self::set_frame_tables) does. Fast edits with the same `merge` key give
    /// one undo step: a drag that draws.
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument is not an MDRC or the plugin cannot load the state.
    pub fn set_frame_tables_merged(
        &mut self,
        owner: ModOwner,
        tables: &FrameTables,
        merge: Option<&str>,
    ) -> Result<(), String> {
        let plugin = self.mdrc(owner)?;
        if self.project_frame_tables(plugin) == *tables {
            return Ok(());
        }
        let state = self.load_frame_tables(plugin, tables)?;
        self.checkpoint(LABEL, merge);
        if let Some(plugin_ref) = self.plugin_ref_mut(plugin) {
            plugin_ref.state = Some(state);
        }
        Ok(())
    }

    /// Load the frame tables of the project into each running MDRC that plays other ones (after an
    /// undo or a redo).
    pub(super) fn sync_plugin_frame_tables(&mut self) {
        for plugin in self.plugin_owners() {
            if self
                .plugin_ref(plugin)
                .is_none_or(|p| p.id != sounder_mdrc::ID)
            {
                continue;
            }
            let Some(live) = self.plugins.live_state(plugin) else {
                continue;
            };
            let tables = self.project_frame_tables(plugin);
            if decode_frame_tables(&String::from_utf8_lossy(&live)) != tables
                && let Err(text) = self.load_frame_tables(plugin, &tables)
            {
                self.notice(NoticeKind::Error, text);
            }
        }
    }

    /// Give the plugin owner of the MDRC of `owner`.
    fn mdrc(&self, owner: ModOwner) -> Result<Owner, String> {
        self.synth_plugin(owner, sounder_mdrc::ID, ("frame tables", "MDRC"))
    }

    /// Give the tables of `plugin` in the project.
    fn project_frame_tables(&self, plugin: Owner) -> FrameTables {
        let state = self.plugin_ref(plugin).and_then(|p| p.state.as_deref());
        state.map_or_else(FrameTables::default, |state| {
            decode_frame_tables(&String::from_utf8_lossy(state))
        })
    }

    /// Load `tables` into `plugin`, if it runs. Give its state with them.
    fn load_frame_tables(
        &mut self,
        plugin: Owner,
        tables: &FrameTables,
    ) -> Result<Vec<u8>, String> {
        self.plugin_state_with(plugin, |state| replace_frame_tables(state, tables))
            .map_err(|e| format!("The plugin cannot load the frame tables: {e}."))
    }
}

#[cfg(test)]
mod tests;
