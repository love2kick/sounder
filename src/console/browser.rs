//! The browser and the candidates.

use crate::browser;
use crate::controller::Controller;

/// Give the plugin ID for a plugin number of the `plugins` list or a plugin ID.
/// Make the browser catalog with the user folders of the settings file.
pub(crate) fn browse_catalog(controller: &Controller) -> browser::Catalog {
    let folders = crate::settings::settings_path()
        .and_then(|path| crate::settings::Settings::load(&path).ok())
        .map(|settings| settings.user_folders)
        .unwrap_or_default();
    browser::scan(&browser::ScanInput::new(controller, folders))
}

/// Give browser entry `number` (from 1) of the catalog.
pub(crate) fn browse_item(
    controller: &Controller,
    number: usize,
) -> Result<browser::BrowserItem, String> {
    let catalog = browse_catalog(controller);
    catalog
        .entries
        .get(number - 1)
        .map(|entry| entry.item.clone())
        .ok_or_else(|| format!("The browser has {} entries.", catalog.entries.len()))
}

/// Give the key of a browser entry from its number (from 1) or its key.
pub(crate) fn candidate_key(controller: &Controller, entry: &str) -> Result<String, String> {
    if let Ok(number @ 1..) = entry.parse() {
        return browse_item(controller, number).map(|item| item.key());
    }
    let catalog = browse_catalog(controller);
    let found = catalog.find(entry).map(|e| e.item.key());
    found.ok_or_else(|| format!("The browser has no entry with the key `{entry}`."))
}

/// The name of a browser category for the console: the folder name for a user folder.
pub(crate) fn category_name(catalog: &browser::Catalog, category: browser::Category) -> String {
    match category {
        browser::Category::Folder(index) => catalog.folders[index]
            .file_name()
            .map_or_else(|| "Folder".to_owned(), |n| n.to_string_lossy().into_owned()),
        other => other.title().to_owned(),
    }
}
