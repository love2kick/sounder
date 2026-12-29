//! The changes of the parts of a Sounder synth.

use std::path::PathBuf;

use sounder_engine::TrackId;
use sounder_model::ClipId;

use crate::controller::mods::ModOwner;
use crate::controller::{Controller, PatchOwner};

/// A change of the parts of a Sounder synth: Mod kit, patch, route, wavetables and zones.
#[derive(Debug, Clone, PartialEq)]
pub enum SynthAction {
    /// Add a Mod kit route to an instrument (with the kit modulators that it reads).
    AddModRoute(ModOwner, sounder_modkit::Route),
    /// Replace the Mod kit patch of an instrument: routes, LFOs, envelopes and lanes.
    SetMods(ModOwner, sounder_modkit::ModPatch),
    /// Replace the frame tables of an MDRC. Edits with the same merge key that come fast are one
    /// undo step.
    SetFrameTables(ModOwner, Box<sounder_mdrc::FrameTables>, Option<String>),
    /// Replace the patch of a Sounder Patch in one undo step (the label),
    /// which merges with the steps of the same merge key that come fast.
    SetPatch(
        PatchOwner,
        Box<sounder_patch::Patch>,
        String,
        Option<String>,
    ),
    /// Load the audio file of a clip into a sample (from 0) of a Sounder Patch instrument.
    PatchSampleFromClip(PatchOwner, usize, ClipId),
    /// Load an audio file into a sample (from 0) of a Sounder Patch instrument.
    PatchSample(PatchOwner, usize, PathBuf),
    /// Remove a sample (from 0) of a Sounder Patch instrument.
    ClearPatchSample(PatchOwner, usize),
    /// Link two nodes of the voice route of a Synth v2 with a level (or set the level of the link).
    LinkNodes(
        ModOwner,
        sounder_core::route::Node,
        sounder_core::route::Node,
        f32,
    ),
    /// Remove a link of the voice route of a Synth v2 (from, to).
    UnlinkNodes(
        ModOwner,
        sounder_core::route::Node,
        sounder_core::route::Node,
    ),
    /// Put a ready route on a Synth v2.
    RoutePreset(ModOwner, crate::controller::RoutePreset),
    /// Remove all links of the voice route of a Synth v2: the fixed flow plays.
    ClearRoute(ModOwner),
    /// Set the drawn response of filter 1 or 2 (0 or 1) of a Synth v2. No points: the default.
    FilterResponse(ModOwner, usize, Vec<[f32; 2]>),
    /// Import a WAV file as the user wavetable of an oscillator of a Synth v2.
    ImportWavetable(TrackId, usize, PathBuf),
    /// Make the user wavetable of an oscillator of a Synth v2 from an audio clip.
    WavetableFromClip(TrackId, usize, ClipId),
    /// Remove the user wavetable of an oscillator of a Synth v2.
    ClearWavetable(TrackId, usize),
    /// Apply an editor edit to the user wavetable of an oscillator of a Synth v2.
    EditWavetable(TrackId, usize, sounder_dsp::wavedit::WaveEdit),
    /// Put a factory wavetable (by its name) on an oscillator of a Synth v2.
    FactoryWavetable(TrackId, usize, String),
    /// Set the remap curve of an oscillator of a Synth v2 (no points: none).
    SetRemap(TrackId, usize, Vec<[f32; 2]>),
    /// Add a sample zone for each file to a Workstation, from a key.
    AddZoneFiles(TrackId, Vec<PathBuf>, u8),
    /// Add a sample zone with the audio of a clip to a Workstation on a key.
    AddZoneClip(TrackId, ClipId, u8),
    /// Replace the sample zones of a Workstation.
    SetZones(TrackId, sounder_core::zones::ZoneMap),
    /// Replace the sample zones of a Workstation in a drag of the value with this name.
    DragZones(TrackId, sounder_core::zones::ZoneMap, String),
}

impl SynthAction {
    /// Do the action in the controller.
    pub(super) fn apply(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::AddModRoute(owner, route) => {
                controller.add_mod_route(owner, route)?;
            }
            Self::SetMods(owner, mods) => controller.set_mods(owner, mods)?,
            Self::SetFrameTables(owner, tables, merge) => {
                controller.set_frame_tables_merged(owner, &tables, merge.as_deref())?;
            }
            Self::SetPatch(owner, patch, label, merge) => {
                controller.set_patch_merged(owner, *patch, &label, merge.as_deref())?;
            }
            Self::PatchSampleFromClip(owner, slot, clip) => {
                controller.load_sample_from_clip(owner, slot, clip)?;
            }
            Self::PatchSample(owner, slot, path) => {
                controller.load_patch_sample(owner, slot, path)?
            }
            Self::ClearPatchSample(owner, slot) => controller.clear_patch_sample(owner, slot)?,
            Self::LinkNodes(owner, from, to, level) => {
                controller.link_nodes(owner, from, to, level)?;
            }
            Self::UnlinkNodes(owner, from, to) => controller.unlink_nodes(owner, from, to)?,
            Self::RoutePreset(owner, preset) => controller.route_preset(owner, preset)?,
            Self::ClearRoute(owner) => controller.clear_route_links(owner)?,
            Self::FilterResponse(owner, filter, points) => {
                controller.set_filter_response(owner, filter, points)?;
            }
            Self::ImportWavetable(track, osc, path) => controller.import_wavetable(
                ModOwner::Track(track),
                osc,
                &path,
                sounder_dsp::wavebank::TableForm::Auto,
            )?,
            Self::WavetableFromClip(track, osc, clip) => controller.wavetable_from_clip(
                ModOwner::Track(track),
                osc,
                clip,
                sounder_dsp::wavebank::TableForm::Auto,
            )?,
            Self::ClearWavetable(track, osc) => {
                controller.set_wavetable(ModOwner::Track(track), osc, None)?;
            }
            Self::AddZoneFiles(track, files, key) => {
                controller.add_zone_files(ModOwner::Track(track), &files, key)?;
            }
            Self::AddZoneClip(track, clip, key) => {
                controller.add_zone_clip(ModOwner::Track(track), clip, key)?;
            }
            Self::SetZones(track, zones) => controller.set_zones(ModOwner::Track(track), zones)?,
            Self::DragZones(track, zones, value) => {
                controller.drag_zones(ModOwner::Track(track), zones, &value)?;
            }
            Self::EditWavetable(track, osc, edit) => {
                controller.edit_wavetable(ModOwner::Track(track), osc, &edit)?;
            }
            Self::FactoryWavetable(track, osc, name) => {
                controller.factory_wavetable(ModOwner::Track(track), osc, &name)?;
            }
            Self::SetRemap(track, osc, points) => {
                controller.set_remap(ModOwner::Track(track), osc, points)?;
            }
        }
        Ok(())
    }
}
