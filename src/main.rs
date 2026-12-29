//! Sounder application: starts the threads and connects the crates.

#[macro_use]
mod console_out;
mod audio_edit;
mod browser;
mod candidates;
mod choices;
mod cli;
mod console;
mod console_app;
mod controller;
mod cpu;
mod demo;
#[cfg(test)]
mod factory_presets;
#[cfg(test)]
mod fingerprints;
mod gui;
mod importer;
mod impulses;
mod job_queue;
mod kit;
mod mcp;
mod midi_file;
mod midi_io;
mod monitor_choices;
mod overview;
mod pad_picture;
mod presets;
mod preview_level;
mod process_mark;
mod program_folder;
mod project_io;
mod project_views;
mod random;
mod sample_info;
mod settings;
mod stop_watch;
mod updates;
#[cfg(test)]
mod value_texts;
mod views;
mod warp_render;
#[cfg(any(windows, test))]
mod windows_console;

use std::path::{Path, PathBuf};

use anyhow::Context;
use clap::Parser;
use sounder_io::audio::OutputRequest;
use sounder_io::import::ImportOptions;
use sounder_model::PROJECT_EXTENSION;
use tracing_subscriber::EnvFilter;

use crate::controller::Controller;
use crate::importer::Importer;
use crate::project_io::{ExportContent, ExportRequest, Mp3Options};
use crate::settings::{Settings, StartProject};
use sounder_io::export::FileType;
use sounder_io::mp3::MP3_RATES;

/// The log filter when `RUST_LOG` is not set.
const DEFAULT_LOG_FILTER: &str = "info";

/// The name of the cache folder in the system temporary folder.
const CACHE_DIR_NAME: &str = "sounder-cache";

// In debug builds, an allocation inside `assert_no_alloc` stops the program.
// The audio callback runs inside `assert_no_alloc`.
#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

fn main() -> anyhow::Result<()> {
    cpu::check();
    let result = run();
    #[cfg(windows)]
    if let Err(error) = &result {
        windows_console::show_error(&format!("Sounder stops: {error:#}"));
    }
    result
}

/// Run the program. Not inlined: the instructions of an x86-64-v2 build must
/// not come before [`cpu::check`].
#[inline(never)]
fn run() -> anyhow::Result<()> {
    let cli = cli::Cli::parse();
    controller::register_builtin_synths();
    let plugin_process = cli.clap_scan.is_some() || cli.plugin_host.is_some();
    #[cfg(windows)]
    if cli.console || cli.opens_window() {
        windows_console::prepare(cli.opens_window());
    }
    if plugin_process && sounder_plugin::plugin_processes_log() {
        init_logging();
    }
    if let Some(file) = &cli.clap_scan {
        // A child process of the plugin scan: the output is the result only. A log goes
        // to the error output.
        println!("{}", sounder_plugin::catalog::scan_output(file));
        return Ok(());
    }
    if let Some(file) = &cli.plugin_host {
        // A plugin process: the standard output carries the replies.
        return sounder_plugin::isolation::run_child(file).map_err(anyhow::Error::msg);
    }
    sounder_plugin::prepare_process();
    init_logging();
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "Sounder starts");

    if cli.list_devices {
        return console::print_devices();
    }

    cli.check_files().map_err(anyhow::Error::msg)?;
    let (projects, audio_files): (Vec<PathBuf>, Vec<PathBuf>) = cli
        .files
        .iter()
        .cloned()
        .partition(|file| file.extension().is_some_and(|e| e == PROJECT_EXTENSION));
    if projects.len() > 1 {
        anyhow::bail!("give at most one project file");
    }
    let project = projects.into_iter().next();
    let settings_path = settings::settings_path();
    let saved = load_settings(settings_path.as_deref());
    // The command line flags change the settings for this run only.
    let settings = with_flags(&saved, &cli);
    let cache_dir = settings
        .cache_dir
        .clone()
        .unwrap_or_else(|| std::env::temp_dir().join(CACHE_DIR_NAME));

    if let Some(path) = &cli.export {
        return export_headless(&cli, project.as_deref(), path, cache_dir, &saved);
    }

    let request = OutputRequest {
        device_id: settings.output_device.clone(),
        block_size: settings.block_size,
        sample_rate: settings.sample_rate,
    };
    let importer = Importer::new(cache_dir.clone(), settings.stream_threshold)
        .context("cannot start the disk thread")?;
    let mut controller = Controller::new(request, importer, Some(cache_dir));
    controller.start_archive(settings.archive_limit_mb);
    controller.use_plugin_folders(settings.plugin_folders.clone());
    if let Some(message) = program_folder::missing_message() {
        controller.start_problem(message);
    }
    let window = cli.opens_window();
    if window {
        // The window opens at once with the cached plugins. The scan runs meanwhile.
        controller.start_with_plugin_cache();
    } else {
        // An agent or a script gets all plugins before its first command.
        controller.scan_plugins_now(false);
    }
    if let Some(dir) = cli.record_dir {
        controller.set_record_dir(dir);
    }
    controller.set_input_device(settings.input_device.clone());
    controller.set_realtime(settings.realtime);
    controller.set_warp_new_loops(settings.warp_new_loops);
    controller.set_eq_start_points(settings.eq_start_points);
    controller.set_default_midi_track(settings.default_midi_track.clone());
    controller.set_cue(settings.cue_output.then_some(settings.cue_volume));
    controller.set_preview_loudness(settings.preview_loudness);
    if !window {
        controller.set_monitor_choices(saved.monitor_choices());
        // The window puts the list of its settings into the controller itself.
        *controller.candidates_mut() =
            candidates::Candidates::in_file(saved.candidates.clone(), settings_path.clone());
    }
    if let Err(message) = controller.set_threads(settings.threads) {
        tracing::warn!(message, "Tracks run on the audio thread only");
    }
    if !cli.no_audio {
        controller
            .start_audio()
            .context("cannot start the audio output")?;
    }
    let watches = window && !cli.no_audio && std::env::var_os("SOUNDER_SCREENSHOT").is_none();
    open_midi_ports(&mut controller, &settings, watches);
    let template = project_io::default_template();
    let demo = !cli.no_demo && !cli.mcp;
    let start = match &project {
        Some(path) => Some(StartProject::Project(path.clone())),
        None if audio_files.is_empty() => {
            // The last project opens only in the window: an agent or a
            // script gets the same start each time.
            let last = (window && !cli.no_demo)
                .then(|| project_io::recent_projects().into_iter().next())
                .flatten();
            Some(settings.start_with.resolve(last, template.clone(), demo))
        }
        None => None,
    };
    let start_file = match &start {
        Some(StartProject::Project(path)) => Some(path.as_path()),
        _ => None,
    };
    let mut recovery = project_io::recovery_candidate(start_file);
    let last_start = project.is_none() && start_file.is_some();
    if last_start {
        // The autosave of an untitled project after a crash stays on offer
        // when the last project opens.
        recovery = recovery.or_else(|| project_io::recovery_candidate(None));
    }
    if let Some(start) = start
        && !open_start(&mut controller, start, last_start)
        && last_start
    {
        // The last project does not open: the next choice opens.
        let next = settings.start_with.resolve(None, template, demo);
        open_start(&mut controller, next, false);
    }
    controller.set_recovery(recovery);
    // Another Sounder with the same project: ask before both write one autosave.
    if let Some(path) = controller.project_path().map(Path::to_path_buf)
        && let Some(pid) = project_io::lock_owner(
            &project_io::autosave_path(Some(&path)),
            project_io::process_runs,
        )
    {
        controller.set_open_elsewhere(path, pid);
    }
    controller.keep_autosave_lock();
    for file in audio_files {
        // The audio output runs, so a load cannot fail here.
        if let Err(message) = controller.load(file) {
            tracing::warn!(message, "Cannot load a file");
        }
    }

    if cli.mcp {
        let mut allowed = settings.agent_paths.clone();
        allowed.extend(
            cli.allow_path
                .iter()
                .filter(|path| !path.as_os_str().is_empty())
                .filter_map(|path| std::path::absolute(path).ok()),
        );
        mcp::stdio::run(controller, mcp::paths::Roots { allowed })
    } else if cli.console {
        console_app::run(controller);
        Ok(())
    } else {
        gui::run(controller, saved, settings_path, !cli.no_audio)
    }
}

/// Read the settings file. A missing file or a file with an error gives the defaults.
fn load_settings(path: Option<&Path>) -> Settings {
    let Some(path) = path else {
        return Settings::default();
    };
    Settings::load(path).unwrap_or_else(|message| {
        tracing::warn!(message, "Using the default settings");
        Settings::default()
    })
}

/// Give the settings with the values of the command line flags.
fn with_flags(saved: &Settings, cli: &cli::Cli) -> Settings {
    let mut settings = saved.clone();
    if cli.device.is_some() {
        settings.output_device.clone_from(&cli.device);
    }
    settings.block_size = cli.block_size.or(settings.block_size);
    settings.sample_rate = cli.sample_rate.or(settings.sample_rate);
    if cli.input_device.is_some() {
        settings.input_device.clone_from(&cli.input_device);
    }
    if let Some(threads) = cli.threads {
        settings.threads = usize::from(threads);
    }
    if let Some(seconds) = cli.stream_threshold {
        settings.stream_threshold = seconds;
    }
    if cli.cache_dir.is_some() {
        settings.cache_dir.clone_from(&cli.cache_dir);
    }
    settings
}

/// Open the MIDI ports and the MIDI clock settings. A missing port is a warning, not an error.
///
/// With `watches`, the window looks for the input ports and opens them by itself.
fn open_midi_ports(controller: &mut Controller, settings: &Settings, watches: bool) {
    if watches {
        controller.watch_midi_ports();
    }
    for port in settings.midi_inputs.iter().filter(|_| !watches) {
        if let Err(message) = controller.open_midi_input(port) {
            tracing::warn!(message, "Cannot open a MIDI input of the settings");
        }
    }
    for port in &settings.midi_outputs {
        if let Err(message) = controller.open_midi_output(port) {
            tracing::warn!(message, "Cannot open a MIDI output of the settings");
        }
    }
    for port in &settings.clock_outputs {
        controller.set_clock_output(port, true);
    }
    controller.set_clock_follow(settings.clock_follow.clone());
    controller.set_program_mappings(&settings.program_midi, &settings.program_keys);
    for message in controller.set_surfaces(&settings.surfaces) {
        tracing::warn!(message, "Cannot open a control surface of the settings");
    }
}

/// Render a project to WAV, FLAC or MP3 without an audio device and stop. Without a
/// project file, the demo project renders. `saved` gives the plugin folders.
fn export_headless(
    cli: &cli::Cli,
    project: Option<&Path>,
    path: &Path,
    cache_dir: PathBuf,
    saved: &Settings,
) -> anyhow::Result<()> {
    let project = match project {
        Some(project) => project.to_owned(),
        None => demo::find_dir()
            .map(|dir| dir.join(demo::PROJECT_FILE))
            .context("no project file and no demo project")?,
    };
    let loaded = controller::read_project(&project).map_err(anyhow::Error::msg)?;
    let settings = controller::engine_settings(&loaded.transport);
    let options = ImportOptions {
        sample_rate: cli.export_rate,
        cache_dir: cache_dir.clone(),
        stream_threshold: u64::MAX,
    };
    let file_type = FileType::of_path(path).unwrap_or_default();
    if file_type == FileType::Mp3 && !MP3_RATES.contains(&cli.export_rate) {
        anyhow::bail!("an MP3 export needs --export-rate 44100 or 48000");
    }
    let request = ExportRequest {
        path: path.to_owned(),
        file_type,
        format: cli.format,
        dither: cli.dither,
        range: cli.range,
        tail_seconds: cli.tail,
        content: if cli.stems {
            ExportContent::Stems
        } else {
            ExportContent::Mix
        },
        mp3: Mp3Options {
            bitrate: cli.bitrate,
            sample_rate: cli.export_rate,
            margin_db: cli.mp3_margin,
            title: project
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
            ..Mp3Options::default()
        },
        target: project_io::LoudnessTarget::from_values(cli.lufs, cli.true_peak)
            .map_err(anyhow::Error::msg)?,
    };
    let cache = controller::scan_cache_file(&cache_dir);
    let plugins = controller::scan_catalog(&saved.plugin_folders, Some(&cache));
    let summary = project_io::Exporter::new(cli.export_rate, plugins, options)
        .export(
            &loaded.project,
            &settings,
            &request,
            &project_io::ExportProgress::default(),
        )
        .map_err(anyhow::Error::msg)?;
    for file in &summary.files {
        println!("{}", file.display());
    }
    println!(
        "Exported {} file(s): {:.2} s of audio, {} at {} Hz, in {:.2} s ({:.0}x real time, {}).",
        summary.files.len(),
        summary.seconds,
        match file_type {
            FileType::Mp3 => cli.bitrate.to_string(),
            FileType::Wav | FileType::Flac => cli.format.to_string(),
        },
        cli.export_rate,
        summary.elapsed,
        summary.speed(),
        controller::threads_text(summary.threads)
    );
    if let Some(loudness) = summary.loudness {
        println!(
            "Loudness: {:.1} LUFS integrated, {:.1} LU range, true peak {:.1} dBTP.",
            loudness.integrated, loudness.range, loudness.true_peak
        );
    }
    if let Some(input) = summary.encoder_input {
        println!(
            "The loudness is of the decoded MP3. True peak before the encoder: {:.1} dBTP.",
            input.true_peak
        );
    }
    if let Some(text) = summary.target_text() {
        println!("{text}");
    }
    if let Some(warning) = summary.lossy_warning() {
        println!("Warning: {warning}");
    }
    if let Some(warning) = summary.silent_pads {
        println!("Warning: {warning}");
    }
    Ok(())
}

/// Open the project of the start. With `last`, the project file is the last
/// project and a start toast names it. Gives `false` if the project file does
/// not open. A template or the demo that does not open is only a warning.
fn open_start(controller: &mut Controller, start: StartProject, last: bool) -> bool {
    match start {
        StartProject::Project(path) => match controller.open_project(&path) {
            Ok(()) => {
                if last {
                    // This message takes the place of the message of the open.
                    let notes = controller.open_notes_text();
                    let notes = notes.map_or_else(String::new, |n| format!("{n}. "));
                    controller.start_notice(format!(
                        "{notes}Opened the last project {}. Settings → General → At start changes \
                         this.",
                        path.file_stem().unwrap_or_default().to_string_lossy()
                    ));
                }
                true
            }
            Err(message) => {
                tracing::warn!(message, "Cannot open the project");
                false
            }
        },
        // A default template replaces the demo at the start.
        StartProject::Template(template) => {
            if let Err(message) = controller.new_from_template(&template) {
                tracing::warn!(message, "Cannot open the default template");
            }
            true
        }
        StartProject::Demo => {
            load_demo(controller);
            true
        }
        StartProject::Empty => true,
    }
}

/// Open the demo project as a template. A missing demo folder or an error is not fatal.
fn load_demo(controller: &mut Controller) {
    let Some(dir) = demo::find_dir() else {
        tracing::warn!("Demo files not found. Starting with an empty project");
        return;
    };
    let path = dir.join(demo::PROJECT_FILE);
    tracing::info!(file = %path.display(), "Opening the demo project");
    if let Err(message) = controller.open_template(&path, demo::NAME) {
        tracing::warn!(message, "Cannot open the demo project");
    }
}

/// Configure the global log output.
///
/// The `RUST_LOG` environment variable sets the filter, for example
/// `RUST_LOG=sounder_engine=debug`. Without it, the filter is `info`. The log
/// goes to the standard error: the standard output is for the console answers,
/// the scan results of a child process and the MCP messages.
fn init_logging() {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(DEFAULT_LOG_FILTER));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();
}
