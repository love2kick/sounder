//! The tools of the browser and its candidates.

use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::browser::{self, Category};
use crate::candidates::MAX_CANDIDATES;
use crate::controller::Controller;
use crate::mcp::agent::Files;
use crate::mcp::paths::AgentPath;
use crate::mcp::tools::table::{Body, Effect, NO_PATHS, Tool, Transport};

/// Give the tools of this module.
pub(super) fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "browser_search",
            about: "Find instruments, effects, plugins, presets, track presets, kits and samples. Gives the keys for `device_add`.",
            answer: "`items` (list of `key`, `name`, `category`)",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Reads,
            body: Body::now(|agent, c, args: BrowserArgs| {
                browser_search(&mut agent.files, c, &args)
            }),
        },
        Tool {
            name: "candidates",
            about: "Show or change the candidates: at most 32 browser items that wait for a choice of the person. Use it when the person asks for a few sounds, for example \"five kicks that fit this bass\": add them here and do not choose for the person. In the browser of the window, the person hears them one after the other (Shift+Right) and keeps one. It changes no project and makes no undo step. `in_browser` is false for a file outside the folders of the browser: it shows no row there. The person can add the folder in the browser.",
            answer: "`items` (list of `key`, `name`, `in_browser`), `limit`",
            transport: Transport::Never,
            paths: &["paths[]", "keys[]"],
            effect: Effect::Beside,
            body: Body::now(|agent, c, args: CandidatesArgs| {
                candidates(&mut agent.files, c, &args)
            }),
        },
    ]
}

/// The input of `browser_search`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BrowserArgs {
    /// Words that the name, the group or the tags must contain, for example `bass` or `reverb`.
    /// Empty gives all entries.
    #[serde(default)]
    pub query: String,
    /// Only this category: `instruments`, `midi_effects`, `audio_effects`, `plugins`,
    /// `presets`, `tracks` (track presets), `kits` or `samples`.
    pub category: Option<String>,
    /// The most entries in the result (default 50, at most 200).
    pub limit: Option<usize>,
}

/// What `candidates` does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CandidatesAction {
    /// Show the list.
    List,
    /// Put items at the end of the list.
    Add,
    /// Take items out of the list.
    Remove,
    /// Take all items out of the list.
    Clear,
}

/// The input of `candidates`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CandidatesArgs {
    /// `list`, `add`, `remove` or `clear`.
    pub action: CandidatesAction,
    /// For `add` and `remove`: full paths of audio files, MIDI files, kits or presets.
    #[serde(default)]
    pub paths: Vec<AgentPath>,
    /// For `add` and `remove`: browser keys from `browser_search`, for example `preset:...`.
    #[serde(default)]
    pub keys: Vec<String>,
}

/// Search in the browser.
fn browser_search(files: &mut Files, c: &Controller, args: &BrowserArgs) -> Result<Value, String> {
    let category = args.category.as_deref().map(parse_category).transpose()?;
    let limit = args.limit.unwrap_or(50).min(200);
    // A new search reads the preset folders again: an agent can save presets.
    let entries: Vec<Value> = files
        .new_catalog(c)
        .entries
        .iter()
        .filter(|e| category.is_none_or(|k| in_category(e, k)))
        .filter(|e| e.matches(&args.query))
        .take(limit)
        .map(|e| {
            let mut entry = json!({
                "key": e.item.key(),
                "name": e.name,
                "category": e.category.title(),
                "group": e.group,
                "detail": e.detail,
                "tags": e.tags,
            });
            if let browser::BrowserItem::Preset { path, .. } = &e.item
                && let Some(description) = crate::presets::description(path)
            {
                entry["description"] = json!(description);
            }
            entry
        })
        .collect();
    Ok(json!(entries))
}

/// Show or change the candidates of the browser.
fn candidates(
    files: &mut Files,
    c: &mut Controller,
    args: &CandidatesArgs,
) -> Result<Value, String> {
    let given = !(args.paths.is_empty() && args.keys.is_empty());
    match args.action {
        CandidatesAction::List | CandidatesAction::Clear if given => {
            return Err("Give `paths` and `keys` only with `add` and `remove`.".into());
        }
        CandidatesAction::Add | CandidatesAction::Remove if !given => {
            return Err("Give `paths` or `keys`.".into());
        }
        CandidatesAction::List => {}
        CandidatesAction::Clear => {
            c.candidates_mut().clear()?;
        }
        CandidatesAction::Add => {
            let mut keys = Vec::new();
            for path in &args.paths {
                keys.push(files.file_key(c, path)?);
            }
            for key in &args.keys {
                let file = key.strip_prefix("sample:").or(key.strip_prefix("kit:"));
                let found = files.catalog(c).find(key).is_some();
                keys.push(match file {
                    _ if found => key.clone(),
                    // A file that `browser_search` did not give.
                    Some(path) => files.file_key(c, &path.into())?,
                    None => {
                        return Err(format!(
                            "No browser entry has the key `{key}`. Use browser_search."
                        ));
                    }
                });
            }
            c.candidates_mut().add(keys)?;
        }
        CandidatesAction::Remove => {
            let mut keys = args.keys.clone();
            for path in &args.paths {
                // The file can be gone: the list has its key.
                let path = files.plain_path(c, path)?.display().to_string();
                let mut list = c.candidates().keys().iter();
                let same = |k: &&String| k.split_once(':').is_some_and(|(_, p)| p == path);
                keys.push(list.find(same).cloned().unwrap_or(path));
            }
            if let Some(key) = keys.iter().find(|key| !c.candidates().has(key)) {
                return Err(format!(
                    "`{key}` is not a candidate. Use the action `list`."
                ));
            }
            for key in &keys {
                c.candidates_mut().remove(key)?;
            }
        }
    }
    Ok(candidates_answer(c))
}

/// Give the candidates for an agent. An item without a row in the browser is marked: the
/// browser shows only the files of its folders.
fn candidates_answer(c: &Controller) -> Value {
    let folders = crate::settings::settings_path()
        .and_then(|path| crate::settings::Settings::load(&path).ok())
        .map(|settings| settings.user_folders)
        .unwrap_or_default();
    let own = [
        crate::demo::find_dir(),
        crate::impulses::find_dir(),
        crate::presets::factory_root(),
        crate::presets::user_root(),
    ];
    let folders: Vec<PathBuf> = folders
        .into_iter()
        .chain(own.into_iter().flatten())
        .collect();
    let shows = |key: &str| match key.split_once(':') {
        Some(("sample" | "kit" | "preset" | "track", path)) => {
            let path = Path::new(path);
            path.is_file() && folders.iter().any(|folder| path.starts_with(folder))
        }
        _ => true,
    };
    let keys = c.candidates().keys();
    let items: Vec<Value> = keys
        .iter()
        .map(|key| json!({ "key": key, "name": browser::key_name(key), "in_browser": shows(key) }))
        .collect();
    let mut summary = format!("{} of {MAX_CANDIDATES} candidates.", keys.len());
    let hidden = keys.iter().filter(|key| !shows(key)).count();
    if hidden > 0 {
        summary.push_str(&format!(
            " {hidden} show no row in the browser: the files are gone, or outside its folders."
        ));
    }
    json!({ "summary": summary, "items": items, "limit": MAX_CANDIDATES })
}

/// Read a browser category.
fn parse_category(text: &str) -> Result<Category, String> {
    Ok(match text {
        "instruments" => Category::Instruments,
        "midi_effects" => Category::MidiEffects,
        "audio_effects" => Category::AudioEffects,
        "plugins" => Category::Plugins,
        "presets" => Category::Presets,
        "tracks" => Category::Tracks,
        "kits" => Category::Kits,
        "samples" => Category::Samples,
        _ => {
            return Err(format!(
                "`{text}` is not a category. Use instruments, midi_effects, audio_effects, plugins, presets, tracks, kits or samples."
            ));
        }
    })
}

/// Tell if a browser entry is in a category of `browser_search`. The category
/// `plugins` also gives the plugin instruments that the browser shows with the
/// built-in instruments (the Sounder synths).
pub(in crate::mcp) fn in_category(entry: &browser::Entry, category: Category) -> bool {
    entry.category == category
        || (category == Category::Plugins && entry.item.key().starts_with("plugin:"))
}
