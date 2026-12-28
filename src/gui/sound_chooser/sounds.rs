//! The sounds of the window, from the instruments, the presets and the browser catalog.

use std::path::Path;

use sounder_engine::InstrumentKind;

use super::Open;
use super::goal::SoundGoal;
use super::rows::ListsKey;
use crate::browser::{BrowserItem, Catalog, Category};
use crate::controller::{InstrumentChoice, TrySound};
use crate::presets;

/// The result of a row.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Choice {
    /// The default MIDI track.
    Default,
    /// Take the own default MIDI track away. This adds no track.
    FactoryDefault,
    /// A MIDI track without an instrument.
    NoInstrument,
    /// An instrument, a preset, a track preset or a kit.
    Item(BrowserItem),
}

impl Choice {
    /// Give the sound that a try plays, or `None` for a row without a sound.
    pub(super) fn sound(&self) -> Option<TrySound> {
        match self {
            Self::Default => Some(TrySound::Default),
            Self::Item(item) => Some(TrySound::Item(item.clone())),
            Self::FactoryDefault | Self::NoInstrument => None,
        }
    }
}

/// One sound of the window.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Sound {
    /// The part at the left that lists it.
    pub(super) page: usize,
    /// The instrument of a preset, or the kind of the sound.
    pub(super) part: String,
    pub(super) name: String,
    /// The text at the right: the first tag, or the kind.
    pub(super) note: String,
    pub(super) tags: Vec<String>,
    pub(super) choice: Choice,
}

impl Sound {
    /// Tell if it is an instrument with its default sound.
    pub(super) fn is_instrument(&self) -> bool {
        matches!(self.choice, Choice::Item(BrowserItem::Instrument(_)))
    }
}

/// Tell if `item` loads a plugin, which can take long.
pub(super) fn is_plugin(item: &BrowserItem) -> bool {
    match item {
        BrowserItem::Instrument(InstrumentChoice::Plugin(_)) => true,
        BrowserItem::Preset { device, .. } => presets::builtin_label(device).is_none(),
        _ => false,
    }
}

impl Open {
    /// Read the parts and the sounds from the catalog.
    pub(super) fn make_sounds(&mut self, catalog: &Catalog, key: &ListsKey) {
        let adds = matches!(self.goal, SoundGoal::Add(_));
        let mut parts = Parts::default();
        parts.page("Usual");
        if adds {
            parts.usual(key.default_track.as_deref());
            // A track preset makes a track: it does not replace an instrument.
            parts.files(catalog, Category::Tracks, ["Tracks", "Tracks", "track"]);
        }
        let drums = crate::browser::instrument_name(InstrumentKind::Drums);
        parts.files(catalog, Category::Kits, ["Drum kits", drums, "kit"]);
        let devices = parts.instruments(catalog);
        parts.presets(catalog, &devices);
        self.page = self.page.min(parts.pages.len() - 1);
        self.pages = parts.pages;
        self.sounds = parts.sounds;
    }
}

/// An instrument that can have presets.
struct Device {
    /// The ID of the instrument in its presets.
    id: String,
    /// The part at the left that lists it.
    page: usize,
    name: String,
}

/// The parts at the left and their sounds while they are made.
#[derive(Default)]
struct Parts {
    pages: Vec<String>,
    sounds: Vec<Sound>,
}

impl Parts {
    /// Add a part at the left. Give its number.
    fn page(&mut self, name: &str) -> usize {
        self.pages.push(name.to_owned());
        self.pages.len() - 1
    }

    /// Add the sounds of "Usual" that are not in the catalog. `own` is the file of the own
    /// default MIDI track.
    fn usual(&mut self, own: Option<&Path>) {
        let mut add = |name: &str, note: &str, choice| {
            self.sounds.push(Sound {
                page: 0,
                part: String::new(),
                name: name.to_owned(),
                note: note.to_owned(),
                tags: Vec::new(),
                choice,
            });
        };
        let own = own.and_then(Path::file_stem);
        let name = own.map_or("Synth".into(), |stem| stem.to_string_lossy());
        add(&format!("Default: {name}"), "Ctrl+Shift+T", Choice::Default);
        if own.is_some() {
            add("Use the factory default again", "", Choice::FactoryDefault);
        }
        add("No instrument", "", Choice::NoInstrument);
    }

    /// Add a part with the files of `category`: `texts` are the name of the part, the
    /// instrument and the note of each file.
    fn files(&mut self, catalog: &Catalog, category: Category, texts: [&str; 3]) {
        let [name, part, note] = texts;
        let page = self.page(name);
        let files = catalog.category(category).map(|entry| Sound {
            page,
            part: part.to_owned(),
            name: entry.name.clone(),
            note: note.to_owned(),
            tags: entry.tags.clone(),
            choice: Choice::Item(entry.item.clone()),
        });
        self.sounds.extend(files);
    }

    /// Add the instruments with their default sounds: each own one has its part, the
    /// plugins have one part.
    fn instruments(&mut self, catalog: &Catalog) -> Vec<Device> {
        let mut devices = Vec::new();
        let own = catalog.category(Category::Instruments);
        let plugins = catalog.category(Category::Plugins);
        let mut plugin_page = None;
        for entry in own.chain(plugins) {
            let BrowserItem::Instrument(instrument) = &entry.item else {
                continue;
            };
            let id = match instrument {
                InstrumentChoice::Builtin(InstrumentKind::Plugin) => continue,
                InstrumentChoice::Builtin(kind) => presets::builtin_id(kind.label()),
                InstrumentChoice::Plugin(id) => id.clone(),
            };
            let page = if entry.category == Category::Plugins {
                *plugin_page.get_or_insert_with(|| self.page("Plugins"))
            } else {
                self.page(&entry.name)
            };
            let name = entry.name.clone();
            devices.push(Device { id, page, name });
            self.sounds.push(Sound {
                page,
                part: entry.name.clone(),
                name: entry.name.clone(),
                note: entry.badge.to_owned(),
                tags: vec![entry.detail.clone(), entry.badge.to_owned()],
                choice: Choice::Item(entry.item.clone()),
            });
        }
        devices
    }

    /// Add the presets of `devices` to the parts of their instruments.
    fn presets(&mut self, catalog: &Catalog, devices: &[Device]) {
        for entry in catalog.category(Category::Presets) {
            let BrowserItem::Preset { device, .. } = &entry.item else {
                continue;
            };
            let Some(device) = devices.iter().find(|d| d.id == *device) else {
                continue;
            };
            self.sounds.push(Sound {
                page: device.page,
                part: device.name.clone(),
                name: entry.name.clone(),
                note: entry.tags.first().cloned().unwrap_or_default(),
                tags: entry.tags.clone(),
                choice: Choice::Item(entry.item.clone()),
            });
        }
    }
}
