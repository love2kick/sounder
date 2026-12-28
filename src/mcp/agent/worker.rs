//! The tools that render or analyze on a worker thread.

use std::sync::Arc;

use serde_json::{Map, Value, json};

use super::Agent;
use crate::console::{ConsoleCommand, ProjectCommand};
use crate::controller::Controller;
use crate::mcp::args::input;
use crate::mcp::tools::console::ConsoleArgs;
use crate::mcp::tools::presets::PreviewArgs;
use crate::mcp::tools::references::{ProfileBuildArgs, ReferenceArgs, TimbreArgs};
use crate::mcp::tools::render::{AnalyzeArgs, VariantChange, VariantsArgs};
use crate::mcp::{audit, checks, ears, harmony, profile, repetition, rhythm, timbre, variants};
use crate::project_io::ExportProgress;

/// The tools that render or analyze on a worker thread with a low priority.
pub(super) const WORKER_TOOLS: [&str; 16] = [
    "render",
    "render_diff",
    "render_variants",
    "mix_audit",
    "rhythm_check",
    "repetition_check",
    "arrangement_map",
    "analyze_file",
    "masking",
    "music_check",
    "sound_check",
    "reference_compare",
    "timbre_compare",
    "profile_build",
    "profile_compare",
    "preset_preview",
];

impl Agent {
    /// Prepare a tool of [`WORKER_TOOLS`]: check the input and give the task
    /// for a worker thread.
    pub(super) fn worker_task(
        &mut self,
        c: &mut Controller,
        tool: &str,
        args: Map<String, Value>,
        progress: Arc<ExportProgress>,
    ) -> Result<ears::Task, String> {
        match tool {
            "render" => ears::render(c, input(args)?, progress),
            "render_diff" => ears::render_diff(c, input(args)?),
            "arrangement_map" => ears::arrangement_map(c, input(args)?, progress),
            "analyze_file" => {
                let args: AnalyzeArgs = input(args)?;
                let path = self.path(c, &args.path)?;
                ears::analyze(c, path, &args)
            }
            "masking" => checks::masking(c, input(args)?),
            "mix_audit" => audit::mix_audit(c, input(args)?),
            "rhythm_check" => rhythm::rhythm_check(c, input(args)?),
            "repetition_check" => repetition::repetition_check(c, input(args)?),
            "render_variants" => {
                let mut args: VariantsArgs = input(args)?;
                for value in &mut args.values {
                    self.check_zone_files(c, value)?;
                }
                let presets = match args.change {
                    VariantChange::Preset => args
                        .values
                        .iter()
                        .map(|key| {
                            let key = key.as_str().ok_or("Give the preset keys as texts.")?;
                            self.preset_path(c, key)
                        })
                        .collect::<Result<Vec<_>, String>>()?,
                    _ => Vec::new(),
                };
                let reference = match &args.reference {
                    Some(path) => Some(self.path(c, path)?),
                    None => None,
                };
                variants::render_variants(c, args, presets, reference)
            }
            "music_check" => harmony::music_check(c, input(args)?),
            "sound_check" => checks::sound_check(c, input(args)?),
            "timbre_compare" => {
                let args: TimbreArgs = input(args)?;
                let path = self.path(c, &args.path)?;
                let preset = match &args.preset {
                    Some(key) => Some(self.preset_path(c, key)?),
                    None => None,
                };
                timbre::timbre_compare(c, path, preset, &args)
            }
            "profile_build" => {
                let args: ProfileBuildArgs = input(args)?;
                let files = match (&args.paths, &args.folder) {
                    (Some(paths), None) => paths.iter().map(|p| self.path(c, p)).collect::<Result<
                        Vec<_>,
                        String,
                    >>(
                    )?,
                    (None, Some(folder)) => profile::audio_files(&self.path(c, folder)?)?
                        .iter()
                        // A link in an allowed folder can point out of it.
                        .map(|file| self.path(c, &file.to_string_lossy()))
                        .collect::<Result<Vec<_>, String>>()?,
                    _ => return Err("Give one of `paths` and `folder`.".into()),
                };
                profile::profile_build(c, &args.name, files)
            }
            "profile_compare" => profile::profile_compare(c, &input(args)?),
            "reference_compare" => {
                let args: ReferenceArgs = input(args)?;
                let path = self.path(c, &args.path)?;
                checks::reference_compare(c, path, &args)
            }
            "preset_preview" => {
                let args: PreviewArgs = input(args)?;
                let path = self.preset_path(c, &args.preset)?;
                checks::preset_preview(c, path, &args)
            }
            "console" => {
                let line = input::<ConsoleArgs>(args)?.line;
                let Some(ConsoleCommand::Project(ProjectCommand::Export(request))) =
                    self.console_command(c, &line)?
                else {
                    return Err("Only `export` of `console` runs on a worker thread.".into());
                };
                if let Some(parent) = request.path.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|e| format!("Cannot make {}: {e}", parent.display()))?;
                }
                // The answer comes when the file is done (D104).
                let export = c.export_task(request, progress);
                Ok(Box::new(move || {
                    let summary = export()?;
                    Ok((
                        json!(crate::controller::export_text(&summary)),
                        ears::Pictures::new(),
                    ))
                }))
            }
            _ => Err(format!("`{tool}` does not run on a worker thread.")),
        }
    }
}

/// Give the thread that runs now a lower priority than the window and the
/// audio (a nice value of 10 on Linux). Other systems keep the priority.
pub(super) fn lower_this_thread() {
    #[cfg(target_os = "linux")]
    // SAFETY: `setpriority` with the ID of the calling thread changes only
    // the nice value of this thread. A failure leaves the priority as it is.
    unsafe {
        let _ = libc::setpriority(libc::PRIO_PROCESS, libc::gettid() as libc::id_t, 10);
    }
}
