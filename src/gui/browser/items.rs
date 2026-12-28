//! The items of the browser: the catalog of the last scan and the scan that runs.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use eframe::egui;

use crate::browser::sort::CatalogOrder;
use crate::browser::{self, Catalog, Entry, ScanInput};
use crate::controller::Controller;
use crate::settings::Settings;

/// The items that the last scan found.
#[derive(Default)]
pub(super) struct Items {
    catalog: Catalog,
    /// The keys and the A to Z places of the entries of the catalog.
    order: CatalogOrder,
    /// The index of each entry of the catalog by its key.
    index: HashMap<String, usize>,
    /// The catalog that a worker thread makes now.
    scan: Option<Receiver<(Catalog, CatalogOrder)>>,
    /// The folders and the revision of the plugin catalog of the last scan. A change starts a new scan.
    scanned: Option<(Vec<PathBuf>, u64)>,
    /// The count of catalogs that a scan made: a new catalog makes the lists again.
    generation: u64,
}

impl Items {
    /// The catalog of the last scan.
    pub(super) fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    /// The keys and the A to Z places of the entries of the catalog.
    pub(super) fn order(&self) -> &CatalogOrder {
        &self.order
    }

    /// The index of each entry of the catalog by its key.
    pub(super) fn index(&self) -> &HashMap<String, usize> {
        &self.index
    }

    /// The number of the catalog: 0 before the first scan ends.
    pub(super) fn generation(&self) -> u64 {
        self.generation
    }

    /// Tell if a scan runs.
    pub(super) fn scans(&self) -> bool {
        self.scan.is_some()
    }

    /// Find the entry with this key. [`Catalog::find`] makes the key of each entry:
    /// that is too slow for each frame with thousands of files.
    pub(super) fn find(&self, key: &str) -> Option<&Entry> {
        self.catalog.entries.get(*self.index.get(key)?)
    }

    /// Read the folders again at the next update.
    pub(super) fn rescan(&mut self) {
        self.scanned = None;
    }

    /// Take a finished scan, and start a new one if the folders or the plugins changed.
    /// Tell if there is a new catalog.
    pub(super) fn update(
        &mut self,
        ctx: &egui::Context,
        controller: &Controller,
        settings: &Settings,
    ) -> bool {
        let done = self.scan.as_ref().and_then(|r| r.try_recv().ok());
        let new = done.is_some();
        if let Some((catalog, order)) = done {
            self.take(catalog, order);
        }
        let revision = controller.plugin_catalog_revision();
        let same = self.scanned.as_ref().is_some_and(|(folders, plugins)| {
            *folders == settings.user_folders && *plugins == revision
        });
        if self.scan.is_none() && !same {
            self.start(ctx, controller, settings);
            self.scanned = Some((settings.user_folders.clone(), revision));
        }
        new
    }

    /// Take the finished catalog of a scan.
    fn take(&mut self, catalog: Catalog, order: CatalogOrder) {
        self.index.clear();
        for (index, key) in order.keys.iter().enumerate() {
            // The first entry counts, as in `Catalog::find`.
            self.index.entry(key.clone()).or_insert(index);
        }
        self.catalog = catalog;
        self.order = order;
        self.generation += 1;
        self.scan = None;
    }

    /// Start a scan in a worker thread.
    fn start(&mut self, ctx: &egui::Context, controller: &Controller, settings: &Settings) {
        // A copy of the plugin list only for a new scan: the update runs in each frame.
        let catalog = controller.plugin_catalog();
        let plugins: Vec<_> = catalog
            .effects()
            .chain(catalog.instruments())
            .cloned()
            .collect();
        let input = ScanInput {
            plugins,
            factory_presets: crate::presets::factory_root(),
            user_presets: crate::presets::user_root(),
            demo: crate::demo::find_dir(),
            impulses: crate::impulses::find_dir(),
            folders: settings.user_folders.clone(),
        };
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let catalog = browser::scan(&input);
            let order = CatalogOrder::new(&catalog);
            // The receiver is gone if the window closed: nothing to do then.
            let _ = sender.send((catalog, order));
            ctx.request_repaint();
        });
        self.scan = Some(receiver);
    }
}
