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
        let sound = |page: usize, part: &str, name: &str, note: &str, choice: Choice| Sound {
            page,
            part: part.to_owned(),
            name: name.to_owned(),
            note: note.to_owned(),
            tags: Vec::new(),
            choice,
        };
        self.pages = vec!["Usual".to_owned()];
        self.sounds.clear();
        if adds {
            let own = key.default_track.as_deref().and_then(Path::file_stem);
            let name = own.map_or("Synth".into(), |stem| stem.to_string_lossy());
            let name = format!("Default: {name}");
            self.sounds
                .push(sound(0, "", &name, "Ctrl+Shift+T", Choice::Default));
            if own.is_some() {
                let name = "Use the factory default again";
                self.sounds
                    .push(sound(0, "", name, "", Choice::FactoryDefault));
            }
            self.sounds
                .push(sound(0, "", "No instrument", "", Choice::NoInstrument));
        }
        let files = [
            (Category::Tracks, "Tracks", "Tracks", "track"),
            (
                Category::Kits,
                "Drum kits",
                crate::browser::instrument_name(InstrumentKind::Drums),
                "kit",
            ),
        ];
        for (category, page, part, note) in files {
            // A track preset makes a track: it does not replace an instrument.
            if category == Category::Tracks && !adds {
                continue;
            }
            self.pages.push(page.to_owned());
            let page = self.pages.len() - 1;
            self.sounds.extend(catalog.category(category).map(|entry| {
                let choice = Choice::Item(entry.item.clone());
                Sound {
                    tags: entry.tags.clone(),
                    ..sound(page, part, &entry.name, note, choice)
                }
            }));
        }
        // The preset ID, the part and the name of each instrument.
        let mut devices: Vec<(String, usize, String)> = Vec::new();
        let own_page = catalog.category(Category::Instruments);
        let plugins = catalog.category(Category::Plugins);
        let mut plugin_page = None;
        for entry in own_page.chain(plugins) {
            let device = match &entry.item {
                BrowserItem::Instrument(InstrumentChoice::Builtin(InstrumentKind::Plugin)) => {
                    continue;
                }
                BrowserItem::Instrument(InstrumentChoice::Builtin(kind)) => {
                    presets::builtin_id(kind.label())
                }
                BrowserItem::Instrument(InstrumentChoice::Plugin(id)) => id.clone(),
                _ => continue,
            };
            let page = if entry.category == Category::Plugins {
                *plugin_page.get_or_insert_with(|| {
                    self.pages.push("Plugins".to_owned());
                    self.pages.len() - 1
                })
            } else {
                self.pages.push(entry.name.clone());
                self.pages.len() - 1
            };
            devices.push((device, page, entry.name.clone()));
            let choice = Choice::Item(entry.item.clone());
            self.sounds.push(Sound {
                tags: vec![entry.detail.clone(), entry.badge.to_owned()],
                ..sound(page, &entry.name, &entry.name, entry.badge, choice)
            });
        }
        for entry in catalog.category(Category::Presets) {
            let BrowserItem::Preset { device, .. } = &entry.item else {
                continue;
            };
            let Some((_, page, part)) = devices.iter().find(|(id, ..)| id == device) else {
                continue;
            };
            let note = entry.tags.first().map_or("", String::as_str);
            let choice = Choice::Item(entry.item.clone());
            self.sounds.push(Sound {
                tags: entry.tags.clone(),
                ..sound(*page, part, &entry.name, note, choice)
            });
        }
        self.page = self.page.min(self.pages.len() - 1);
    }
}
