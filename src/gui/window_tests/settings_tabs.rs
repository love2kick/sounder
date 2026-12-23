//! Window tests of phase 142: the tabs of the Settings window, the plugin
//! folders and the appearance.

use std::path::{Path, PathBuf};

use sounder_engine::ChannelTarget;
use sounder_model::PluginFormat;
use sounder_plugin::{Owner, PluginStatus, Scanner};
use sounder_test_plugins::{GAIN_ID, VST3_GAIN_CID};

use super::settings::Tab;
use super::*;
use crate::controller::DeviceChoice;
use crate::settings::{Accent, Settings};

/// Give an empty folder for a test.
pub(super) fn test_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sounder-w142-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Give the library of the test plugins next to the test program.
fn library() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    let name = format!(
        "{}sounder_test_plugins{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    );
    let deps = exe.parent().unwrap();
    [deps.join(&name), deps.parent().unwrap().join(&name)]
        .into_iter()
        .find(|path| path.is_file())
        .expect("Cargo builds the test plugin file")
}

/// Put the CLAP test plugins into `folder`.
pub(super) fn add_clap(folder: &Path) {
    std::fs::create_dir_all(folder).unwrap();
    std::os::unix::fs::symlink(library(), folder.join("SounderTest.clap")).unwrap();
}

/// Put the bundle of the VST3 test plugins into `folder`.
pub(super) fn add_vst3(folder: &Path) {
    let binary = folder.join(format!(
        "SounderTest.vst3/Contents/{}-linux",
        std::env::consts::ARCH
    ));
    std::fs::create_dir_all(&binary).unwrap();
    std::os::unix::fs::symlink(library(), binary.join("SounderTest.so")).unwrap();
}

/// Open the window with the settings file `file` and no standard plugin
/// folder, and show the Settings tab "Plugins". The scan reads the files in
/// this process.
fn plugins_window(file: &Path) -> Harness<'static, SounderApp> {
    let mut controller = offline_controller();
    controller.stop_autosave();
    controller.set_plugin_scan_source(Vec::new(), Scanner::InProcess);
    let mut saved = Settings::load(file).unwrap();
    whats_new_title().clone_into(&mut saved.whats_new_seen);
    // As `main` does it at the start.
    controller.use_plugin_folders(saved.plugin_folders.clone());
    controller.start_with_plugin_cache();
    let mut harness = open_window(controller, saved.clone(), View::Session);
    harness.state_mut().settings = SettingsUi::new(saved, Some(file.to_owned()));
    wait_scan(&mut harness);
    open_tab(&mut harness, Tab::Plugins);
    harness
}

/// Click the tab `tab` of the Settings window. Open the window if it is closed.
pub(super) fn open_tab(harness: &mut Harness<'static, SounderApp>, tab: Tab) {
    if !harness.state().settings.open {
        click_label(harness, "Settings");
        frames(harness, 3);
    }
    let window = settings_rect(harness);
    let rect = rects_of(harness, tab.label())
        .into_iter()
        .find(|rect| window.contains_rect(*rect))
        .unwrap_or_else(|| panic!("no tab {tab:?}"));
    click_at(harness, rect.center(), Modifiers::NONE);
    frames(harness, 3);
    assert_eq!(harness.state().settings.tab, tab);
}

/// Give the rectangle of the Settings window.
pub(super) fn settings_rect(harness: &Harness<'static, SounderApp>) -> Rect {
    let id = window_id("Settings");
    harness
        .ctx
        .memory(|memory| memory.area_rect(id))
        .expect("the Settings window is open")
}

/// Run frames until no plugin scan runs.
pub(super) fn wait_scan(harness: &mut Harness<'static, SounderApp>) {
    wait_for(harness, "the end of the scan", |h| {
        !controller(h).plugin_scan_running()
    });
    frames(harness, 3);
}

/// Click "Add folder…" of the list of `format`. The dialog gives `folder`.
fn add_folder(harness: &mut Harness<'static, SounderApp>, format: PluginFormat, folder: &Path) {
    let answer = folder.to_owned();
    harness.state_mut().settings.folder_picker = std::sync::Arc::new(move |_| Some(answer.clone()));
    let mut buttons = rects_of(harness, "Add folder…");
    buttons.sort_by(|a, b| a.top().total_cmp(&b.top()));
    assert_eq!(buttons.len(), 2, "one button for each list");
    let index = usize::from(format == PluginFormat::Clap);
    click_at(harness, buttons[index].center(), Modifiers::NONE);
    let path = folder.to_owned();
    wait_for(harness, "the new folder", |h| {
        let folders = &h.state().settings.saved().plugin_folders;
        folders.of(format).own.contains(&path)
    });
    wait_scan(harness);
}

/// Tell if the catalog of the window has the plugin `id`.
fn has_plugin(harness: &Harness<'static, SounderApp>, id: &str) -> bool {
    controller(harness).plugin_catalog().find(id).is_some()
}

/// Tell if the list of the browser finds the item `name`.
fn browser_shows(harness: &mut Harness<'static, SounderApp>, name: &str) -> bool {
    // The search field shows only a part of the name.
    let part = name.split_once(' ').unwrap().1;
    harness.state_mut().browser.set_search(part);
    // The browser reads the new catalog in its own thread.
    for _ in 0..60 {
        frames(harness, 1);
        std::thread::sleep(Duration::from_millis(5));
    }
    let left = Rect::from_min_size(Pos2::ZERO, Vec2::new(330.0, SIZE.y));
    let shown = texts_in(harness, left)
        .iter()
        .any(|(found, _)| found.contains(name));
    harness.state_mut().browser.set_search("");
    frames(harness, 2);
    shown
}

/// P-1: each setting of the old window is in a tab, and the window keeps its
/// size and its place when the tab changes, in the three themes and at 125 %.
#[test]
fn the_tabs_have_all_settings_and_the_window_keeps_its_size() {
    // The labels of the old window (phase 137), each with its new tab.
    let old: [(Tab, &[&str]); 7] = [
        (
            Tab::Audio,
            &[
                "Output device",
                "Block size",
                "Sample rate",
                "Input device (recording)",
                "Worker threads",
                "Audio thread and worker threads",
                "Stream from disk above",
                "Preview on channels 3 and 4",
            ],
        ),
        (
            Tab::Midi,
            &[
                "MIDI inputs",
                "MIDI outputs",
                "Follow the clock of",
                "+ Add a controller",
            ],
        ),
        (Tab::Plugins, &["Scan all again", "No plugin file failed."]),
        (
            Tab::Appearance,
            &[
                "Dark",
                "Light",
                "High contrast",
                "Interface size",
                "Larger text",
                "Play frame rate",
                "Show the frame rate in the info view",
            ],
        ),
        (
            Tab::Folders,
            &["Browser folders", "Choose…", "Cache folder"],
        ),
        (
            Tab::Agents,
            &["Allow MCP connections", "Port", "Allow the browser folders"],
        ),
        (
            Tab::General,
            &[
                "At start",
                "Loops follow the project tempo",
                "Devices and clip side by side",
                "Space starts at",
                "Open the clip after a slot recording",
                "Play steps on click",
            ],
        ),
    ];
    for (theme, zoom) in [
        (Theme::Dark, 1.0),
        (Theme::Light, 1.25),
        (Theme::HighContrast, 1.0),
    ] {
        let mut harness = window_with(|s| {
            s.theme = theme;
            s.agent_token = "token".into();
            s.larger_text = zoom > 1.0;
        });
        // The harness keeps its size in points: the zoom only scales the pixels.
        harness.set_size(SIZE / zoom);
        frames(&mut harness, 2);
        open_tab(&mut harness, Tab::Audio);
        let rect = settings_rect(&harness);
        for (tab, labels) in old {
            open_tab(&mut harness, tab);
            frames(&mut harness, 10);
            assert_eq!(settings_rect(&harness), rect, "{theme:?} {tab:?}");
            for label in labels {
                assert!(
                    !rects_of(&harness, label).is_empty(),
                    "{tab:?} has no {label}"
                );
            }
        }
    }
}

/// "Defaults" changes only the open tab: the plugin folders and the browser
/// folders of the user stay.
#[test]
fn defaults_reset_only_the_open_tab() {
    let mut harness = window_with(|s| {
        s.theme = Theme::Light;
        s.accent = Accent::Pink;
        s.user_folders = vec!["/music/samples".into()];
        s.plugin_folders.vst3.own = vec!["/music/vst3".into()];
    });
    open_tab(&mut harness, Tab::Appearance);
    click_exact(&mut harness, "Defaults");
    frames(&mut harness, 3);
    let saved = harness.state().settings.saved();
    assert_eq!((saved.theme, saved.accent), (Theme::Dark, Accent::Blue));
    assert_eq!(saved.user_folders.len(), 1);
    assert_eq!(saved.plugin_folders.vst3.own.len(), 1);
}

/// P-2, P-3: "Add folder…" of each list finds the plugins at once, the
/// folders stay after a restart, and a removed folder takes its plugins out
/// of the browser.
#[test]
fn plugin_folders_add_restart_and_remove() {
    let dir = test_dir("folders");
    let (vst3, clap) = (dir.join("my vst3"), dir.join("my clap/vendor"));
    add_vst3(&vst3);
    add_clap(&clap);
    let clap = dir.join("my clap");
    let file = dir.join("settings.ron");
    let mut harness = plugins_window(&file);
    assert!(!has_plugin(&harness, GAIN_ID));

    add_folder(&mut harness, PluginFormat::Vst3, &vst3);
    assert!(has_plugin(&harness, VST3_GAIN_CID));
    assert!(!has_plugin(&harness, GAIN_ID), "only the VST3 folder");
    let line = &controller(&harness).plugin_folder_lines(PluginFormat::Vst3)[0];
    let count = line.report.as_ref().unwrap().plugins;
    assert!(count > 0);
    assert!(shows_text(&harness, &format!("{count} plugin")));
    assert_eq!(line.warnings(), Vec::<String>::new());

    // A folder is searched with its sub-folders.
    add_folder(&mut harness, PluginFormat::Clap, &clap);
    let name = controller(&harness)
        .plugin_catalog()
        .find(GAIN_ID)
        .expect("the CLAP plugin")
        .name
        .clone();
    assert!(browser_shows(&mut harness, &name));
    drop(harness);

    let mut harness = plugins_window(&file);
    let saved = &harness.state().settings.saved().plugin_folders;
    assert_eq!(saved.vst3.own, [vst3]);
    assert_eq!(saved.clap.own, std::slice::from_ref(&clap));
    assert!(has_plugin(&harness, GAIN_ID) && has_plugin(&harness, VST3_GAIN_CID));

    click_exact(&mut harness, &format!("Remove {}", clap.display()));
    wait_scan(&mut harness);
    assert!(!has_plugin(&harness, GAIN_ID));
    assert!(has_plugin(&harness, VST3_GAIN_CID), "the other list stays");
    assert!(!browser_shows(&mut harness, &name));
    let saved = Settings::load(&file).unwrap();
    assert!(saved.plugin_folders.clap.own.is_empty());
    drop(harness);
    let _ = std::fs::remove_dir_all(dir);
}

/// P-3, P-4: a folder with the files of the other list tells it and offers
/// the other list. VST2 files, an empty and a missing folder have a line.
#[test]
fn a_plugin_folder_tells_its_problems() {
    let dir = test_dir("problems");
    let folder = dir.join("plugins");
    add_clap(&folder);
    std::fs::write(folder.join("old.so"), "x").unwrap();
    let mut harness = plugins_window(&dir.join("settings.ron"));
    add_folder(&mut harness, PluginFormat::Vst3, &folder);
    assert!(shows_text(&harness, "⚠ No VST3 files in this folder."));
    assert!(shows_text(&harness, "⚠ 1 CLAP file in this folder"));
    assert!(shows_text(&harness, "⚠ 1 .so file (VST2"));
    assert!(!has_plugin(&harness, GAIN_ID));
    click_exact(&mut harness, "Add to the CLAP folders");
    wait_scan(&mut harness);
    assert!(has_plugin(&harness, GAIN_ID));
    assert!(!shows_text(&harness, "⚠ 1 CLAP file"));

    // A second add changes nothing.
    let before = harness.state().settings.saved().plugin_folders.clone();
    let answer = folder.clone();
    let picker = std::sync::Arc::new(move |_: &str| Some(answer.clone()));
    harness.state_mut().settings.folder_picker = picker;
    let button = rects_of(&harness, "Add folder…")[0];
    click_at(&mut harness, button.center(), Modifiers::NONE);
    let message = format!("{} is in the VST3 folders already.", folder.display());
    wait_for(&mut harness, "the message", |h| shows_text(h, &message));
    assert_eq!(harness.state().settings.saved().plugin_folders, before);

    std::fs::remove_dir_all(&folder).unwrap();
    click_exact(&mut harness, "Scan all again");
    wait_scan(&mut harness);
    assert!(shows_text(&harness, "⚠ The folder does not exist."));
    assert!(!has_plugin(&harness, GAIN_ID));
    drop(harness);
    let _ = std::fs::remove_dir_all(dir);
}

/// P-2: the check box of a standard folder leaves it out of the search.
#[test]
fn a_standard_plugin_folder_can_be_off() {
    let dir = test_dir("standard");
    add_clap(&dir);
    let mut harness = window();
    controller_mut(&mut harness).set_plugin_scan_source(vec![dir.clone()], Scanner::InProcess);
    controller_mut(&mut harness).start_plugin_scan(false);
    wait_scan(&mut harness);
    assert!(has_plugin(&harness, GAIN_ID));
    open_tab(&mut harness, Tab::Plugins);
    let label = format!("Search {}", dir.display());
    for on in [false, true] {
        click_exact(&mut harness, &label);
        wait_scan(&mut harness);
        assert_eq!(has_plugin(&harness, GAIN_ID), on);
        let off = &harness.state().settings.saved().plugin_folders.clap.off;
        assert_eq!(off.is_empty(), on);
    }
    drop(harness);
    let _ = std::fs::remove_dir_all(dir);
}

/// P-5: a plugin of the project whose folder is removed stops and shows as
/// missing. Its state and its values stay, and it runs again with them when
/// the folder comes back.
#[test]
fn a_plugin_of_a_removed_folder_is_missing_and_keeps_its_state() {
    let dir = test_dir("missing");
    let folder = dir.join("clap");
    add_clap(&folder);
    let mut harness = plugins_window(&dir.join("settings.ron"));
    add_folder(&mut harness, PluginFormat::Clap, &folder);
    let live = controller_mut(&mut harness);
    let device = live
        .insert_device(
            ChannelTarget::Master,
            None,
            &DeviceChoice::Plugin(GAIN_ID.into()),
        )
        .unwrap();
    live.set_device_param(device, 0, 0.25).unwrap();
    // No audio output runs in the test: compile a graph to start the plugin.
    let compile = |harness: &mut Harness<'static, SounderApp>| {
        drop(controller_mut(harness).compile_graph(48_000));
        frames(harness, 2);
        controller(harness).plugin_status(Owner::Device(device))
    };
    assert_eq!(compile(&mut harness), Some(PluginStatus::Running));

    click_exact(&mut harness, &format!("Remove {}", folder.display()));
    wait_scan(&mut harness);
    let status = compile(&mut harness);
    assert!(
        matches!(status, Some(PluginStatus::Missing(_))),
        "{status:?}"
    );
    let model = |harness: &Harness<'static, SounderApp>| {
        let device = controller(harness).project().device(device).unwrap();
        let state = device.plugin.as_ref().unwrap().state.clone();
        (state, device.params[0])
    };
    let (state, value) = model(&harness);
    assert!(state.is_some(), "the project has the state");
    assert_eq!(value, 0.25);

    add_folder(&mut harness, PluginFormat::Clap, &folder);
    assert_eq!(compile(&mut harness), Some(PluginStatus::Running));
    assert_eq!(model(&harness), (state, 0.25));
    drop(harness);
    let _ = std::fs::remove_dir_all(dir);
}

/// P-3: a new folder during a long scan stops this scan and starts a new one.
#[test]
fn a_new_folder_during_a_scan_is_searched() {
    use std::os::unix::fs::PermissionsExt;
    let dir = test_dir("busy");
    let (slow, new) = (dir.join("slow"), dir.join("new"));
    for (folder, name) in [(&slow, "slow.clap"), (&new, "new.clap")] {
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(folder.join(name), "x").unwrap();
    }
    // The first read of the slow file hangs, the next read answers at once.
    let program = dir.join("scan.sh");
    let mark = dir.join("mark");
    std::fs::write(
        &program,
        format!(
            "#!/bin/sh\ncase $2 in *slow.clap) [ -e '{0}' ] || {{ touch '{0}'; exec sleep 30; }};; \
             esac\necho 'Err(\"no plugin\")'\n",
            mark.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut harness = window();
    let scanner = Scanner::Isolated {
        program,
        timeout: Duration::from_secs(30),
    };
    let live = controller_mut(&mut harness);
    live.set_plugin_scan_source(vec![slow], scanner);
    live.start_plugin_scan(false);
    open_tab(&mut harness, Tab::Plugins);
    wait_for(&mut harness, "the slow file", |_| mark.exists());
    let started = std::time::Instant::now();
    add_folder(&mut harness, PluginFormat::Clap, &new);
    assert!(started.elapsed() < Duration::from_secs(15));
    let errors = controller(&harness).plugin_catalog().errors();
    assert_eq!(errors.len(), 2, "both folders: {errors:?}");
    drop(harness);
    let _ = std::fs::remove_dir_all(dir);
}

/// V-2: a click on an accent changes the selection color at once and stays in
/// the settings. The default accent is the look before the choice.
#[test]
fn an_accent_applies_at_once_and_stays() {
    let dir = test_dir("accent");
    let file = dir.join("settings.ron");
    let mut harness = plugins_window(&file);
    let blue = harness.ctx.global_style().visuals.clone();
    assert_eq!(blue.selection, egui::Visuals::dark().selection);
    open_tab(&mut harness, Tab::Appearance);
    click_exact(&mut harness, "Violet");
    frames(&mut harness, 2);
    let violet = harness.ctx.global_style().visuals.clone();
    assert_ne!(violet.selection.bg_fill, blue.selection.bg_fill);
    assert_eq!(violet.panel_fill, blue.panel_fill);
    assert_eq!(Settings::load(&file).unwrap().accent, Accent::Violet);
    // The accent stays when the theme changes.
    click_exact(&mut harness, "Light");
    frames(&mut harness, 2);
    let light = theme::visuals(Theme::Light, Accent::Violet);
    let shown = harness.ctx.global_style().visuals.selection;
    assert_eq!(shown, light.selection);
    drop(harness);
    let _ = std::fs::remove_dir_all(dir);
}

/// V-3: a menu gives one synth the look of another one, "The look of the
/// window" gives all synths the look of the window. No knob moves.
#[test]
fn the_synth_looks_change_the_panel_and_no_control_moves() {
    use super::synth_skin::{self, SkinColors};
    let mut harness = window();
    builtin_track(&mut harness, InstrumentKind::Synth2);
    let filled = |harness: &Harness<'static, SounderApp>, color: egui::Color32| {
        let panel = harness.state().layout_rects.1;
        harness.output().shapes.iter().any(|clipped| {
            matches!(&clipped.shape, egui::epaint::Shape::Rect(rect)
                if rect.fill == color && panel.contains_rect(rect.rect) && rect.rect.width() > 300.0)
        })
    };
    let knobs = panel_knobs(&harness);
    let visuals = harness.ctx.global_style().visuals.clone();
    let own = SkinColors::of(&synth_skin::SYNTH_V2, &visuals).panel;
    let mono = SkinColors::of(&synth_skin::MONO, &visuals).panel;
    assert!(filled(&harness, own));

    open_tab(&mut harness, Tab::Appearance);
    click_exact(&mut harness, "Look of Synth");
    frames(&mut harness, 3);
    // The name of the synth Mono is in another column than the menu.
    let menu = rects_of(&harness, "Look of Synth")[0];
    let entry = rects_of(&harness, "Mono")
        .into_iter()
        .find(|rect| menu.x_range().contains(rect.center().x))
        .expect("the menu has the look");
    click_at(&mut harness, entry.center(), Modifiers::NONE);
    frames(&mut harness, 3);
    let looks = &harness.state().settings.saved().synth_looks;
    assert_eq!(looks.changed, [("Synth".to_owned(), "Mono".to_owned())]);
    assert!(filled(&harness, mono) && !filled(&harness, own));

    click_exact(&mut harness, "The look of the window");
    frames(&mut harness, 3);
    assert!(harness.state().settings.saved().synth_looks.window);
    assert!(filled(&harness, visuals.panel_fill) && !filled(&harness, mono));

    click_exact(&mut harness, "Own look of each synth");
    frames(&mut harness, 3);
    assert!(filled(&harness, mono), "the choice of the synth is kept");
    press_key(&mut harness, Key::Comma, Modifiers::COMMAND);
    frames(&mut harness, 3);
    assert_eq!(panel_knobs(&harness), knobs, "no knob moves");
}
