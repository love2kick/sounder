//! The browser catalog: all instruments, effects, plugins, presets, drum kits
//! and samples that the user can add from one place.
//!
//! [`scan`] makes a [`Catalog`] from the plugin list and the folders. It reads
//! folders, so the window runs it in a worker thread. The catalog is plain
//! data: the window shows it, and [`crate::controller::Controller::use_item`]
//! puts an item into the project.

use std::fs;
use std::path::{Path, PathBuf};

use sounder_model::{
    DeviceKind, InstrumentKind, PRESET_EXTENSION, PluginFormat, TRACK_PRESET_EXTENSION,
};
use sounder_plugin::PluginInfo;

use crate::controller::{DeviceChoice, InstrumentChoice};
use crate::kit::KIT_EXTENSION;
use crate::presets;

/// The file name extensions of audio files.
const AUDIO_EXTENSIONS: &[&str] = &[
    "wav", "wave", "aif", "aiff", "flac", "mp3", "ogg", "oga", "m4a", "caf",
];

/// The file name extensions of MIDI files.
const MIDI_EXTENSIONS: &[&str] = &["mid", "midi"];

/// The largest number of files that the scan of one folder reads.
const MAX_FILES: usize = 20_000;

/// The deepest folder level that the scan of a folder reads.
const MAX_DEPTH: usize = 8;

/// A group of the browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    /// The built-in instruments.
    Instruments,
    /// The built-in MIDI effects.
    MidiEffects,
    /// The built-in audio effects.
    AudioEffects,
    /// The CLAP plugins.
    Plugins,
    /// The presets of all devices.
    Presets,
    /// The Sounder Patch instruments and effects: the presets of the two
    /// Sounder Patch devices, with the kind as a tag.
    Patches,
    /// The track presets: tracks with their instrument and devices.
    Tracks,
    /// The drum kit files.
    Kits,
    /// The audio and MIDI files of Sounder (the demo).
    Samples,
    /// The factory wavetables of Synth v2.
    Wavetables,
    /// The files of a user folder (index in [`Catalog::folders`]).
    Folder(usize),
}

impl Category {
    /// The categories that do not depend on the user folders, in the order of the browser.
    pub const FIXED: [Self; 10] = [
        Self::Instruments,
        Self::MidiEffects,
        Self::AudioEffects,
        Self::Plugins,
        Self::Presets,
        Self::Patches,
        Self::Tracks,
        Self::Kits,
        Self::Samples,
        Self::Wavetables,
    ];

    /// The title for people. A user folder has the folder name as its title.
    pub fn title(self) -> &'static str {
        match self {
            Self::Instruments => "Instruments",
            Self::MidiEffects => "MIDI effects",
            Self::AudioEffects => "Audio effects",
            Self::Plugins => "Plugins",
            Self::Presets => "Presets",
            Self::Patches => "Patches",
            Self::Tracks => "Tracks",
            Self::Kits => "Drum kits",
            Self::Samples => "Samples",
            Self::Wavetables => "Wavetables",
            Self::Folder(_) => "Folder",
        }
    }
}

/// Something that the user can add from the browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowserItem {
    /// An instrument: a built-in kind or a CLAP instrument.
    Instrument(InstrumentChoice),
    /// An effect: a built-in MIDI or audio effect, or a CLAP effect.
    Effect(DeviceChoice),
    /// A preset file of the device with this preset ID (see [`crate::presets`]).
    Preset {
        /// The preset ID: a plugin ID or `builtin.<label>`.
        device: String,
        /// The preset file.
        path: PathBuf,
    },
    /// A track preset file: it makes a new track.
    Track(PathBuf),
    /// A drum kit file.
    Kit(PathBuf),
    /// An audio file or a MIDI file.
    Sample(PathBuf),
    /// A factory wavetable (its name, see `sounder_dsp::wavefactory`) for
    /// oscillator 1 of a Synth v2.
    Wavetable(String),
}

impl BrowserItem {
    /// Give a text that names the item in the favorites and the recent list of the settings.
    pub fn key(&self) -> String {
        match self {
            Self::Instrument(InstrumentChoice::Builtin(kind)) => {
                format!("instrument:{}", kind.label())
            }
            Self::Instrument(InstrumentChoice::Plugin(id)) => format!("plugin:{id}"),
            Self::Effect(DeviceChoice::Builtin(kind)) => format!("effect:{}", kind.label()),
            Self::Effect(DeviceChoice::Plugin(id)) => format!("plugin:{id}"),
            Self::Preset { path, .. } => format!("preset:{}", path.display()),
            Self::Track(path) => format!("track:{}", path.display()),
            Self::Kit(path) => format!("kit:{}", path.display()),
            Self::Sample(path) => format!("sample:{}", path.display()),
            Self::Wavetable(name) => format!("wavetable:{name}"),
        }
    }

    /// Tell if the item is a file that the preview can play: a sample or a kit.
    pub fn can_preview(&self) -> bool {
        match self {
            Self::Sample(path) => !has_extension(path, MIDI_EXTENSIONS),
            Self::Kit(_) => true,
            _ => false,
        }
    }
}

/// One line of the browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The name for people.
    pub name: String,
    /// A short description, the vendor or the folder, for the hover text and the search.
    pub detail: String,
    /// The subgroup in the category, for example the device of a preset or a
    /// folder of samples. Empty for no subgroup.
    pub group: String,
    /// The category.
    pub category: Category,
    /// What the entry adds.
    pub item: BrowserItem,
    /// The tags of a preset (for example `bass`, `dark`), for the search. Empty for other entries.
    pub tags: Vec<String>,
    /// A short label after the name, for example `VST3` for a VST3 plugin.
    /// The search finds it. Empty for no label.
    pub badge: &'static str,
}

impl Entry {
    /// Tell if the entry contains all words of `query` in its name, detail,
    /// group or tags (case is ignored).
    pub fn matches(&self, query: &str) -> bool {
        let text = format!(
            "{} {} {} {} {}",
            self.name,
            self.detail,
            self.group,
            self.tags.join(" "),
            self.badge
        )
        .to_lowercase();
        query
            .to_lowercase()
            .split_whitespace()
            .all(|word| text.contains(word))
    }
}

/// All entries of the browser.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Catalog {
    /// The entries, in the order of the categories.
    pub entries: Vec<Entry>,
    /// The user folders, in the order of [`Category::Folder`].
    pub folders: Vec<PathBuf>,
}

impl Catalog {
    /// Give the entries of one category.
    pub fn category(&self, category: Category) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(move |e| e.category == category)
    }

    /// Find the entry with this key (see [`BrowserItem::key`]).
    pub fn find(&self, key: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.item.key() == key)
    }

    /// Give the number of items that `wanted` takes. An item in two
    /// categories (for example a kit in a user folder) counts once.
    pub fn count(&self, wanted: impl Fn(&Entry) -> bool) -> usize {
        let mut keys: Vec<String> = self
            .entries
            .iter()
            .filter(|e| wanted(e))
            .map(|e| e.item.key())
            .collect();
        keys.sort_unstable();
        keys.dedup();
        keys.len()
    }

    /// Give the `count` most frequent preset tags, the most frequent first.
    pub fn frequent_tags(&self, count: usize) -> Vec<String> {
        let mut tags: Vec<(usize, &str)> = Vec::new();
        for tag in self.entries.iter().flat_map(|e| &e.tags) {
            match tags.iter_mut().find(|(_, t)| t.eq_ignore_ascii_case(tag)) {
                Some((n, _)) => *n += 1,
                None => tags.push((1, tag)),
            }
        }
        tags.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
        tags.into_iter()
            .take(count)
            .map(|(_, t)| t.to_lowercase())
            .collect()
    }
}

/// The kind of a browser item, for the colored badge of its row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// An instrument or an instrument plugin.
    Instrument,
    /// A MIDI effect.
    MidiEffect,
    /// An audio effect or an effect plugin.
    AudioEffect,
    /// A preset file.
    Preset,
    /// A track preset file.
    Track,
    /// A drum kit file.
    Kit,
    /// An audio file.
    Sample,
    /// A MIDI file.
    MidiFile,
    /// A factory wavetable.
    Wavetable,
}

impl Kind {
    /// The short text of the badge.
    pub fn label(self) -> &'static str {
        match self {
            Self::Instrument => "INST",
            Self::MidiEffect => "MIDI",
            Self::AudioEffect => "FX",
            Self::Preset => "PRE",
            Self::Track => "TRK",
            Self::Kit => "KIT",
            Self::Sample => "WAV",
            Self::MidiFile => "MID",
            Self::Wavetable => "WT",
        }
    }

    /// The name of the kind for people.
    pub fn name(self) -> &'static str {
        match self {
            Self::Instrument => "Instrument",
            Self::MidiEffect => "MIDI effect",
            Self::AudioEffect => "Audio effect",
            Self::Preset => "Preset",
            Self::Track => "Track preset",
            Self::Kit => "Drum kit",
            Self::Sample => "Sample",
            Self::MidiFile => "MIDI file",
            Self::Wavetable => "Wavetable",
        }
    }
}

impl Entry {
    /// Give the kind of the entry.
    pub fn kind(&self) -> Kind {
        match &self.item {
            BrowserItem::Instrument(_) => Kind::Instrument,
            BrowserItem::Effect(_) if self.category == Category::MidiEffects => Kind::MidiEffect,
            BrowserItem::Effect(_) => Kind::AudioEffect,
            BrowserItem::Preset { .. } => Kind::Preset,
            BrowserItem::Track(_) => Kind::Track,
            BrowserItem::Kit(_) => Kind::Kit,
            BrowserItem::Sample(path) if has_extension(path, MIDI_EXTENSIONS) => Kind::MidiFile,
            BrowserItem::Sample(_) => Kind::Sample,
            BrowserItem::Wavetable(_) => Kind::Wavetable,
        }
    }
}

/// Give the line for a search with no result, with the most frequent tags as a hint.
pub fn no_result_text(query: &str, tags: &[String]) -> String {
    if tags.is_empty() {
        format!("No item for '{query}'. Try fewer or shorter words.")
    } else {
        format!("No item for '{query}'. Try a tag: {}", tags.join(", "))
    }
}

/// The start of the plugin IDs of the Sounder synths.
const SOUNDER_PLUGIN_PREFIX: &str = "org.sounder.";

/// The start of the plugin IDs of the test plugins.
const TEST_PLUGIN_PREFIX: &str = "org.sounder.test.";

/// The subgroup of the Sounder synth plugins in the instruments.
pub const SOUNDER_SYNTHS: &str = "Sounder synths";

/// The places that the scan reads.
#[derive(Debug, Clone, Default)]
pub struct ScanInput {
    /// The CLAP plugins.
    pub plugins: Vec<PluginInfo>,
    /// The folder of the factory presets.
    pub factory_presets: Option<PathBuf>,
    /// The folder of the user presets.
    pub user_presets: Option<PathBuf>,
    /// The demo folder: its kits and audio files.
    pub demo: Option<PathBuf>,
    /// The folder of the factory impulses (see [`crate::impulses`]).
    pub impulses: Option<PathBuf>,
    /// The user folders of the settings.
    pub folders: Vec<PathBuf>,
}

impl ScanInput {
    /// Give the scan input for the plugins of a controller, the preset
    /// folders, the demo folder and the user folders `folders`.
    pub fn new(controller: &crate::controller::Controller, folders: Vec<PathBuf>) -> Self {
        let catalog = controller.plugin_catalog();
        Self {
            plugins: catalog
                .effects()
                .chain(catalog.instruments())
                .cloned()
                .collect(),
            factory_presets: presets::factory_root(),
            user_presets: presets::user_root(),
            demo: crate::demo::find_dir(),
            impulses: crate::impulses::find_dir(),
            folders,
        }
    }
}

/// Make the catalog. It reads the preset roots, the demo folder and the user folders.
pub fn scan(input: &ScanInput) -> Catalog {
    let mut entries = Vec::new();
    for kind in InstrumentKind::ALL {
        entries.push(builtin(
            Category::Instruments,
            instrument_name(kind),
            instrument_detail(kind),
            BrowserItem::Instrument(InstrumentChoice::Builtin(kind)),
        ));
    }
    for kind in DeviceKind::MIDI_EFFECTS
        .into_iter()
        .chain([DeviceKind::MidiRack])
    {
        entries.push(builtin(
            Category::MidiEffects,
            kind.name(),
            effect_detail(kind),
            BrowserItem::Effect(DeviceChoice::Builtin(kind)),
        ));
    }
    for kind in DeviceKind::ALL.into_iter().chain([DeviceKind::AudioRack]) {
        entries.push(builtin(
            Category::AudioEffects,
            kind.name(),
            effect_detail(kind),
            BrowserItem::Effect(DeviceChoice::Builtin(kind)),
        ));
    }
    let mut plugins: Vec<&PluginInfo> = input.plugins.iter().collect();
    plugins.sort_by_key(|p| p.name.to_lowercase());
    for plugin in plugins {
        let sounder = plugin.id.starts_with(SOUNDER_PLUGIN_PREFIX)
            && !plugin.id.starts_with(TEST_PLUGIN_PREFIX);
        let (group, item) = if plugin.is_instrument() {
            (
                if sounder {
                    SOUNDER_SYNTHS
                } else {
                    "Instruments"
                },
                BrowserItem::Instrument(InstrumentChoice::Plugin(plugin.id.clone())),
            )
        } else {
            (
                "Effects",
                BrowserItem::Effect(DeviceChoice::Plugin(plugin.id.clone())),
            )
        };
        entries.push(Entry {
            name: plugin.name.clone(),
            detail: format!("{} {}", plugin.vendor, plugin.version)
                .trim()
                .to_owned(),
            group: group.to_owned(),
            // The Sounder synths are next to the built-in instruments.
            category: if group == SOUNDER_SYNTHS {
                Category::Instruments
            } else {
                Category::Plugins
            },
            item,
            tags: Vec::new(),
            badge: match plugin.format {
                PluginFormat::Clap => "",
                PluginFormat::Vst3 => "VST3",
            },
        });
    }
    entries.extend(preset_entries(input));
    let tracks = presets::list_tracks(
        input.factory_presets.as_deref(),
        input.user_presets.as_deref(),
    );
    entries.extend(tracks.into_iter().map(|preset| Entry {
        name: preset.name,
        detail: if preset.factory { "factory" } else { "user" }.to_owned(),
        group: String::new(),
        category: Category::Tracks,
        tags: presets::all_tags(&preset.path, Vec::new()),
        item: BrowserItem::Track(preset.path),
        badge: "",
    }));
    for (name, group) in sounder_dsp::wavefactory::names() {
        entries.push(Entry {
            group: group.to_owned(),
            ..builtin(
                Category::Wavetables,
                name,
                "A factory wavetable for oscillator 1 of Synth v2",
                BrowserItem::Wavetable(name.to_owned()),
            )
        });
    }
    if let Some(demo) = &input.demo {
        for file in files(demo) {
            if let Some(entry) = file_entry(&file, demo, Category::Samples) {
                // The demo project and the kits of the demo are not samples.
                let category = if matches!(entry.item, BrowserItem::Kit(_)) {
                    Category::Kits
                } else {
                    entry.category
                };
                entries.push(Entry { category, ..entry });
            }
        }
    }
    // The impulses show as the folder "impulses" of the samples.
    if let Some(impulses) = &input.impulses {
        let root = impulses.parent().unwrap_or(impulses);
        for file in files(impulses) {
            if let Some(entry) = file_entry(&file, root, Category::Samples) {
                entries.push(entry);
            }
        }
    }
    for (index, folder) in input.folders.iter().enumerate() {
        for file in files(folder) {
            if let Some(entry) = file_entry(&file, folder, Category::Folder(index)) {
                entries.push(entry);
            }
        }
    }
    // The kits of user folders also show in the kit category, each kit one
    // time: the folders and the demo folder can hold the same file (D109).
    let real = |e: &Entry| match &e.item {
        BrowserItem::Kit(path) => fs::canonicalize(path).unwrap_or_else(|_| path.clone()),
        _ => PathBuf::new(),
    };
    let mut kit_keys: std::collections::HashSet<PathBuf> = entries
        .iter()
        .filter(|e| e.category == Category::Kits)
        .map(real)
        .collect();
    let kits: Vec<Entry> = entries
        .iter()
        .filter(|e| {
            matches!(e.category, Category::Folder(_)) && matches!(e.item, BrowserItem::Kit(_))
        })
        .filter(|e| kit_keys.insert(real(e)))
        .map(|e| Entry {
            category: Category::Kits,
            ..e.clone()
        })
        .collect();
    entries.extend(kits);
    Catalog {
        entries,
        folders: input.folders.clone(),
    }
}

/// Make the entry of a built-in device.
fn builtin(category: Category, name: &str, detail: &str, item: BrowserItem) -> Entry {
    Entry {
        name: name.to_owned(),
        detail: detail.to_owned(),
        group: String::new(),
        category,
        item,
        tags: Vec::new(),
        badge: "",
    }
}

/// The name for people of a built-in instrument.
pub fn instrument_name(kind: InstrumentKind) -> &'static str {
    match kind {
        InstrumentKind::Synth2 => "Synth",
        InstrumentKind::Synth => "Synth (classic)",
        InstrumentKind::Sampler => "Sampler",
        InstrumentKind::Drums => "Drum machine",
        InstrumentKind::Plugin => "Plugin",
        InstrumentKind::Rack => "Instrument rack",
        InstrumentKind::External => "External instrument",
        InstrumentKind::Patch => "Sounder Patch",
    }
}

/// A short description of a built-in instrument.
fn instrument_detail(kind: InstrumentKind) -> &'static str {
    match kind {
        InstrumentKind::Synth2 => {
            "Three oscillators with unison and wavetables, two filters, a modulation matrix and effects"
        }
        InstrumentKind::Synth => {
            "The first synth: two oscillators, one filter. Old projects use it"
        }
        InstrumentKind::Sampler => {
            "Plays samples at the pitch of each note, in zones of keys and velocities"
        }
        InstrumentKind::Drums => "16 pads with samples or drum voices, and a step view",
        InstrumentKind::Plugin => "A CLAP instrument",
        InstrumentKind::Rack => "Parallel chains of synths and effects, with key zones and macros",
        InstrumentKind::External => {
            "A hardware synth: notes out through a MIDI port, sound back on the audio input"
        }
        InstrumentKind::Patch => "A modular instrument: build it from modules and cables",
    }
}

/// A short description of a built-in effect.
fn effect_detail(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Eq => "Up to 8 points on a picture: bells, shelves, cuts, notches",
        DeviceKind::Compressor => {
            "Makes loud parts quieter: peak or RMS, knee, lookahead, a filter on the side-chain"
        }
        DeviceKind::Gate => {
            "Silences the signal below a threshold: hold, hysteresis, a filter on the side-chain"
        }
        DeviceKind::Delay => {
            "Echoes with tempo sync, two times, tape drive, diffusion, reverse and freeze"
        }
        DeviceKind::Reverb => {
            "Room, hall, plate and ambience with decay time, damping, ducking and freeze"
        }
        DeviceKind::Patch => "A modular effect: build it from modules and cables",
        DeviceKind::Convolution => {
            "Reverb from an impulse file or a factory space: cut, fade, stretch, shelves, ducking"
        }
        DeviceKind::Filter => {
            "Low-pass, high-pass, band-pass and notch with 12 or 24 dB, combs and vowels, with drive"
        }
        DeviceKind::Utility => "Gain, pan, stereo width, mid and side, polarity and mono bass",
        DeviceKind::Limiter => {
            "Keeps the peaks below a ceiling, with lookahead and the loudness of its output"
        }
        DeviceKind::Glue => {
            "Bus compressor with fixed steps, auto release, peak or RMS, a filter on the side-chain"
        }
        DeviceKind::Multiband => {
            "Three bands on a picture: each makes loud sound quieter and quiet sound louder"
        }
        DeviceKind::Clipper => "Cuts the peaks at a ceiling, with a hard or a soft knee",
        DeviceKind::Saturator => {
            "Warm or hard drive with seven curves and one that you draw, tone before and after"
        }
        DeviceKind::Overdrive => {
            "Simple tube-like drive on one frequency band. For more bands and types: Distortion"
        }
        DeviceKind::Distortion => {
            "Up to 4 bands, each with its own drive, filter, level and pan. For a simple drive: Overdrive"
        }
        DeviceKind::Redux => {
            "Bit depth and sample rate reduction with a picture of the steps, two cuts and dither"
        }
        DeviceKind::AutoFilter => {
            "A filter that an LFO and the input level move, with the movement on a picture"
        }
        DeviceKind::AutoPan => {
            "Moves the sound between the sides, a tremolo or a gate, with a shape that you draw"
        }
        DeviceKind::Chorus => {
            "Chorus, ensemble and vibrato with up to 8 voices, which move on a picture"
        }
        DeviceKind::Phaser => {
            "Phaser and flanger with tempo sync and the moving notches on a picture"
        }
        DeviceKind::BeatRepeat => {
            "Repeats short parts on the tempo grid by chance, with a filter and a picture of the repeats"
        }
        DeviceKind::TimeShaper => {
            "Tape stop, half-time, reverse and stutter on the beat, or a time and a volume curve that you draw"
        }
        DeviceKind::GrainDelay => {
            "A delay of up to 8 short grains with random pitch, direction and pan, which play on a picture"
        }
        DeviceKind::FilterDelay => {
            "Three echoes on a time grid, each with its own filter, feedback, pan and level"
        }
        DeviceKind::Vocoder => {
            "A voice lets another track, noise or a saw speak: up to 32 bands that you draw, formant shift, consonants and freeze"
        }
        DeviceKind::Spectrum => "Shows the spectrum of the signal and a spectrogram",
        DeviceKind::Tuner => "Shows the note and the cents of the signal, and mutes the output",
        DeviceKind::Loudness => {
            "Shows the loudness (LUFS) over the time, the range and the true peak"
        }
        DeviceKind::Plugin => "A CLAP effect",
        DeviceKind::Arpeggiator => "Plays the held notes one after the other",
        DeviceKind::Chord => "Adds notes at fixed intervals to each note",
        DeviceKind::Scale => "Moves each note to the nearest note of a scale",
        DeviceKind::NoteLength => "Gives each note a fixed length",
        DeviceKind::Velocity => "Changes the note velocities",
        DeviceKind::Random => "Changes the note pitches by chance",
        DeviceKind::AudioRack => "Parallel chains of effects, with a mix and macros",
        DeviceKind::MidiRack => "Parallel chains of MIDI effects, with key zones and macros",
        DeviceKind::Lfo => "Moves parameters of the track with a wave",
        DeviceKind::EnvelopeFollower => {
            "Moves parameters with the level of the input or of a side-chain"
        }
        DeviceKind::StepModulator => "Moves parameters with a sequence of step values",
        DeviceKind::RandomModulator => "Moves parameters with random values",
    }
}

/// Give the name for people of the device of a preset ID: a built-in kind
/// name, the plugin name, or the ID itself.
pub fn preset_device(id: &str, plugins: &[PluginInfo]) -> String {
    if let Some(label) = presets::builtin_label(id) {
        if let Some(kind) = InstrumentKind::parse(label) {
            return instrument_name(kind).to_owned();
        }
        if let Some(kind) = DeviceKind::parse(label) {
            return kind.name().to_owned();
        }
        return label.to_owned();
    }
    plugins
        .iter()
        .find(|p| p.id == id)
        .map_or_else(|| id.to_owned(), |p| p.name.clone())
}

/// Give the name for people of a preset category (the first tag of a
/// preset): `fx` gives `FX`, `bass` gives `Bass`.
pub fn category_title(tag: &str) -> String {
    if tag.eq_ignore_ascii_case("fx") {
        return "FX".to_owned();
    }
    let mut chars = tag.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// Make the entries of the factory and user presets: one subgroup for each
/// device, or for each category of a device when the presets have tags.
fn preset_entries(input: &ScanInput) -> Vec<Entry> {
    let mut entries = Vec::new();
    let roots = [
        (&input.factory_presets, "factory"),
        (&input.user_presets, "user"),
    ];
    for (root, origin) in roots {
        let Some(root) = root else { continue };
        let Ok(folders) = fs::read_dir(root) else {
            continue;
        };
        let mut folders: Vec<PathBuf> = folders
            .flatten()
            .map(|f| f.path())
            .filter(|p| p.is_dir())
            .collect();
        folders.sort();
        for folder in folders {
            let Some(first) = fs::read_dir(&folder).ok().and_then(|mut files| {
                files.find_map(|f| {
                    f.ok()
                        .map(|f| f.path())
                        .filter(|p| has_extension(p, &[PRESET_EXTENSION]))
                })
            }) else {
                continue;
            };
            // The folder name is a file-safe form of the ID: read the real ID from a file.
            let Ok(preset) = presets::read(&first) else {
                continue;
            };
            let device = preset.plugin_id;
            let device_name = preset_device(&device, &input.plugins);
            for entry in presets::list(&device, Some(root), None) {
                // A preset that cannot be read has no tags: it still shows.
                let tags = presets::read(&entry.path)
                    .map(|preset| preset.tags)
                    .unwrap_or_default();
                // The first tag is the category: the presets of a device show in a subgroup for each.
                let group = match tags.first() {
                    Some(tag) => format!("{device_name} · {}", category_title(tag)),
                    None => device_name.clone(),
                };
                // The description file of the factory presets adds words for the search.
                let tags = presets::all_tags(&entry.path, tags);
                entries.push(Entry {
                    name: entry.name,
                    detail: origin.to_owned(),
                    group,
                    category: Category::Presets,
                    item: BrowserItem::Preset {
                        device: device.clone(),
                        path: entry.path,
                    },
                    tags,
                    badge: "",
                });
            }
        }
    }
    entries.sort_by(|a, b| {
        (a.group.to_lowercase(), a.detail != "factory")
            .cmp(&(b.group.to_lowercase(), b.detail != "factory"))
    });
    let mut patches: Vec<Entry> = entries.iter().filter_map(patch_entry).collect();
    patches.sort_by_key(|e| (e.group.to_lowercase(), e.detail != "factory"));
    entries.extend(patches);
    entries
}

/// Give the entry of the Patches category for a preset of a Sounder Patch
/// device, or `None` for other presets. The group is the kind and the first
/// tag ("Instruments · Keys"). The kind is a tag too, so a search for
/// "instrument" or "effect" finds the patches of the kind.
fn patch_entry(preset: &Entry) -> Option<Entry> {
    let BrowserItem::Preset { device, .. } = &preset.item else {
        return None;
    };
    let (kind, tag) = match presets::builtin_label(device)? {
        label if label == InstrumentKind::Patch.label() => ("Instruments", "instrument"),
        label if label == DeviceKind::Patch.label() => ("Effects", "effect"),
        _ => return None,
    };
    // The group of the preset names the category of its first file tag.
    let group = match preset.group.split_once(" · ") {
        Some((_, category)) => format!("{kind} · {category}"),
        None => kind.to_owned(),
    };
    let mut tags = vec![tag.to_owned(), "patch".to_owned()];
    tags.extend(preset.tags.iter().cloned());
    Some(Entry {
        group,
        category: Category::Patches,
        tags,
        ..preset.clone()
    })
}

/// Make the entry of a file in a folder, or `None` if the browser does not show the file kind.
fn file_entry(path: &Path, root: &Path, category: Category) -> Option<Entry> {
    let item = if has_extension(path, AUDIO_EXTENSIONS) || has_extension(path, MIDI_EXTENSIONS) {
        BrowserItem::Sample(path.to_owned())
    } else if has_extension(path, &[TRACK_PRESET_EXTENSION]) {
        BrowserItem::Track(path.to_owned())
    } else if has_extension(path, &[KIT_EXTENSION]) {
        BrowserItem::Kit(path.to_owned())
    } else if has_extension(path, &[PRESET_EXTENSION]) {
        let preset = presets::read(path).ok()?;
        BrowserItem::Preset {
            device: preset.plugin_id,
            path: path.to_owned(),
        }
    } else {
        return None;
    };
    let name = path.file_stem()?.to_string_lossy().into_owned();
    let group = path
        .parent()
        .and_then(|parent| parent.strip_prefix(root).ok())
        // With `/` on each system, as in the project files.
        .map(|relative| {
            relative
                .display()
                .to_string()
                .replace(std::path::MAIN_SEPARATOR, "/")
        })
        .unwrap_or_default();
    Some(Entry {
        name,
        detail: path.display().to_string(),
        group,
        category,
        item,
        tags: Vec::new(),
        badge: "",
    })
}

/// Give the browser item of a file that is not in the catalog: a sample, a kit, a preset
/// or a track preset. `None` for another kind of file.
pub fn file_item(path: &Path) -> Option<BrowserItem> {
    file_entry(path, path, Category::Samples).map(|entry| entry.item)
}

/// Give the name for people of a key (see [`BrowserItem::key`]) without the catalog: the
/// file name without its extension, or the text after the kind.
pub fn key_name(key: &str) -> String {
    let (kind, name) = key.split_once(':').unwrap_or(("", key));
    let file = matches!(kind, "sample" | "kit" | "preset" | "track");
    let stem = Path::new(name).file_stem().filter(|_| file);
    stem.map_or_else(|| name.to_owned(), |s| s.to_string_lossy().into_owned())
}

/// List the files of a folder and its subfolders, sorted by the folder, then
/// by the name, so the files of one folder are together. Hidden files and
/// folders are skipped. At most [`MAX_FILES`] files and [`MAX_DEPTH`] levels.
pub fn files(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![(root.to_owned(), 0)];
    while let Some((folder, depth)) = folders.pop() {
        let Ok(items) = fs::read_dir(&folder) else {
            continue;
        };
        for item in items.flatten() {
            let path = item.path();
            let hidden = item.file_name().to_string_lossy().starts_with('.');
            let Ok(kind) = item.file_type() else { continue };
            if hidden {
                continue;
            }
            if kind.is_dir() {
                if depth + 1 < MAX_DEPTH {
                    folders.push((path, depth + 1));
                }
            } else if found.len() < MAX_FILES {
                found.push(path);
            }
        }
    }
    found.sort_by_cached_key(|p| {
        let lower = |p: Option<&std::ffi::OsStr>| p.map(|p| p.to_string_lossy().to_lowercase());
        (lower(p.parent().map(Path::as_os_str)), lower(p.file_name()))
    });
    found
}

/// Tell if `path` has one of the extensions (case is ignored).
/// Tell if a file name has the extension of an audio file.
pub fn is_audio_file(path: &Path) -> bool {
    has_extension(path, AUDIO_EXTENSIONS)
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| extensions.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> sounder_test_dir::TestDir {
        sounder_test_dir::TestDir::new(&format!("browser-{name}"))
    }

    fn plugin(id: &str, name: &str, instrument: bool) -> PluginInfo {
        PluginInfo {
            id: id.into(),
            name: name.into(),
            vendor: "Vendor".into(),
            version: "1.0".into(),
            path: PathBuf::from("/x.clap"),
            features: vec![
                if instrument {
                    "instrument"
                } else {
                    "audio-effect"
                }
                .into(),
            ],
            format: PluginFormat::Clap,
        }
    }

    #[test]
    fn catalog_has_builtins_plugins_presets_kits_and_samples() {
        let input = ScanInput {
            plugins: vec![
                plugin("org.a.syn", "Syn", true),
                plugin("org.a.fx", "Fx", false),
            ],
            factory_presets: presets::factory_root(),
            user_presets: None,
            demo: crate::demo::find_dir(),
            impulses: None,
            folders: Vec::new(),
        };
        let catalog = scan(&input);
        // The racks are in the lists too.
        assert_eq!(catalog.category(Category::Instruments).count(), 7);
        assert_eq!(catalog.category(Category::MidiEffects).count(), 7);
        assert_eq!(
            catalog.category(Category::AudioEffects).count(),
            DeviceKind::ALL.len() + 1
        );
        let plugins: Vec<_> = catalog.category(Category::Plugins).collect();
        assert_eq!(plugins.len(), 2);
        let with_synth = scan(&ScanInput {
            plugins: vec![
                plugin("org.sounder.test.sine", "Sine", true),
                plugin("org.sounder.mono", "Mono", true),
            ],
            ..ScanInput::default()
        });
        // The Sounder synths are next to the built-in instruments, the test plugins are not.
        let mono = with_synth
            .category(Category::Instruments)
            .find(|e| e.name == "Mono")
            .unwrap();
        assert_eq!(mono.group, SOUNDER_SYNTHS);
        assert!(
            !with_synth
                .category(Category::Instruments)
                .any(|e| e.name == "Sine")
        );
        assert_eq!(category_title("fx"), "FX");
        assert_eq!(category_title("bass"), "Bass");
        assert_eq!(category_title(""), "");
        assert_eq!(
            plugins[1].item,
            BrowserItem::Instrument(InstrumentChoice::Plugin("org.a.syn".into()))
        );
        // Factory presets of the bundled synths and of the built-in devices.
        assert!(
            catalog
                .category(Category::Presets)
                .any(|e| e.group == "org.sounder.sketch")
        );
        assert!(
            catalog
                .category(Category::Presets)
                .any(|e| e.group == "Reverb")
        );
        // The presets of the synth have a subgroup for each category (the first tag).
        let bass = catalog
            .category(Category::Presets)
            .find(|e| e.name == "Sub bass")
            .unwrap();
        assert_eq!(bass.group, "Synth · Bass");
        assert!(catalog.category(Category::Kits).any(|e| e.name == "drums"));
        assert!(
            catalog
                .category(Category::Samples)
                .any(|e| e.name == "bass_sounder_120" && e.item.can_preview())
        );
        // The demo project file is not an entry.
        assert!(!catalog.entries.iter().any(|e| e.name == "demo"));
    }

    #[test]
    fn user_folders_list_their_files_by_subfolder() {
        let root = temp("folder");
        fs::create_dir_all(root.join("loops/drums")).unwrap();
        fs::create_dir_all(root.join(".hidden")).unwrap();
        fs::write(root.join("loops/drums/Beat.WAV"), b"").unwrap();
        fs::write(root.join("Lead.mid"), b"").unwrap();
        fs::write(root.join("notes.txt"), b"").unwrap();
        fs::write(root.join(".hidden/x.wav"), b"").unwrap();
        fs::write(root.join("Mine.sounderkit"), b"").unwrap();
        let catalog = scan(&ScanInput {
            impulses: None,
            folders: vec![root.to_path_buf()],
            ..ScanInput::default()
        });
        let names: Vec<(&str, &str)> = catalog
            .category(Category::Folder(0))
            .map(|e| (e.name.as_str(), e.group.as_str()))
            .collect();
        // The files of one folder are together: the root first, then the subfolders.
        assert_eq!(names, [("Lead", ""), ("Mine", ""), ("Beat", "loops/drums")]);
        let lead = catalog.category(Category::Folder(0)).next().unwrap();
        assert!(!lead.item.can_preview());
        // The kit also shows in the kit category.
        assert!(catalog.category(Category::Kits).any(|e| e.name == "Mine"));
        // D109: a kit in two folders (the MCP roots can overlap) shows one time.
        let twice = scan(&ScanInput {
            impulses: None,
            folders: vec![root.to_path_buf(), root.to_path_buf()],
            ..ScanInput::default()
        });
        assert_eq!(twice.category(Category::Kits).count(), 1);
    }

    #[test]
    fn files_keep_the_files_of_one_folder_together() {
        // D13: `/` sorts before `_`, so a sort of the full paths put
        // `audio/drums/clap.wav` between two files of `audio`.
        let root = temp("together");
        fs::create_dir_all(root.join("audio/drums")).unwrap();
        for file in [
            "audio/beat.wav",
            "audio/drums/clap.wav",
            "audio/drums_main.wav",
        ] {
            fs::write(root.join(file), b"").unwrap();
        }
        let names: Vec<_> = files(&root)
            .iter()
            .map(|p| {
                p.strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .replace(std::path::MAIN_SEPARATOR, "/")
            })
            .collect();
        assert_eq!(
            names,
            [
                "audio/beat.wav",
                "audio/drums_main.wav",
                "audio/drums/clap.wav"
            ]
        );
    }

    #[test]
    fn search_needs_all_words_in_any_field() {
        let entry = Entry {
            name: "Round bass".into(),
            detail: "factory".into(),
            group: "Sketch".into(),
            category: Category::Presets,
            item: BrowserItem::Kit(PathBuf::from("x")),
            tags: vec!["dark".into()],
            badge: "VST3",
        };
        assert!(entry.matches("bass sketch"));
        assert!(entry.matches("vst3"), "the badge is searchable");
        assert!(entry.matches("ROUND"));
        assert!(entry.matches(""));
        assert!(entry.matches("dark bass"));
        assert!(!entry.matches("bass pad"));
    }

    #[test]
    fn kinds_counts_tags_and_no_result_text() {
        let entry = |name: &str, category, item, tags: &[&str]| Entry {
            name: name.into(),
            detail: String::new(),
            group: String::new(),
            category,
            item,
            tags: tags.iter().map(|t| (*t).to_owned()).collect(),
            badge: "",
        };
        let preset = |name: &str, tags: &[&str]| {
            entry(
                name,
                Category::Presets,
                BrowserItem::Preset {
                    device: "builtin.synth".into(),
                    path: PathBuf::from(format!("/{name}")),
                },
                tags,
            )
        };
        let kit = BrowserItem::Kit(PathBuf::from("/k.sounderkit"));
        let catalog = Catalog {
            entries: vec![
                entry(
                    "Arp",
                    Category::MidiEffects,
                    BrowserItem::Effect(DeviceChoice::Builtin(DeviceKind::Arpeggiator)),
                    &[],
                ),
                entry(
                    "EQ",
                    Category::AudioEffects,
                    BrowserItem::Effect(DeviceChoice::Builtin(DeviceKind::Eq)),
                    &[],
                ),
                entry("Kit", Category::Kits, kit.clone(), &[]),
                entry("Kit", Category::Folder(0), kit, &[]),
                entry(
                    "beat.mid",
                    Category::Folder(0),
                    BrowserItem::Sample(PathBuf::from("/beat.mid")),
                    &[],
                ),
                preset("Deep", &["bass", "dark"]),
                preset("Wide", &["pad", "Dark"]),
            ],
            folders: vec![],
        };
        let kinds: Vec<Kind> = catalog.entries.iter().map(Entry::kind).collect();
        assert_eq!(
            kinds,
            [
                Kind::MidiEffect,
                Kind::AudioEffect,
                Kind::Kit,
                Kind::Kit,
                Kind::MidiFile,
                Kind::Preset,
                Kind::Preset
            ]
        );
        assert_eq!(
            catalog.count(|e| e.matches("kit")),
            1,
            "one kit in two places"
        );
        assert_eq!(catalog.count(|_| true), 6);
        assert_eq!(catalog.frequent_tags(2), ["dark", "bass"]);
        assert_eq!(
            no_result_text("zz", &catalog.frequent_tags(3)),
            "No item for 'zz'. Try a tag: dark, bass, pad"
        );
        assert!(no_result_text("zz", &[]).contains("fewer"));
    }

    #[test]
    fn keys_name_each_item() {
        let items = [
            BrowserItem::Instrument(InstrumentChoice::Builtin(InstrumentKind::Synth)),
            BrowserItem::Effect(DeviceChoice::Builtin(DeviceKind::Eq)),
            BrowserItem::Effect(DeviceChoice::Plugin("org.x".into())),
            BrowserItem::Sample(PathBuf::from("/a.wav")),
        ];
        let keys: Vec<String> = items.iter().map(BrowserItem::key).collect();
        assert_eq!(
            keys,
            [
                "instrument:synth",
                "effect:eq",
                "plugin:org.x",
                "sample:/a.wav"
            ]
        );
        let names = [
            "sample:/kicks/Kick 1.5.wav",
            "preset:/x/Deep.preset",
            "effect:eq",
            "x",
        ];
        assert_eq!(names.map(key_name), ["Kick 1.5", "Deep", "eq", "x"]);
        let item = file_item(Path::new("/kicks/a.wav"));
        assert_eq!(item, Some(BrowserItem::Sample("/kicks/a.wav".into())));
        assert_eq!(file_item(Path::new("/kicks/a.txt")), None);
    }
}
