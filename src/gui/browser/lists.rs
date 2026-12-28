//! The sections of the browser list: which entries match the search, and their order.

use std::borrow::Cow;
use std::collections::HashMap;

use super::BrowserUi;
use crate::browser::sort::{CatalogOrder, Found, Group, SortOrder, arrange};
use crate::browser::uses::Uses;
use crate::browser::{Catalog, Category, Entry, Kind};
use crate::gui::chooser;

/// The sections of the browser with the entries that match the search.
pub struct Lists {
    key: ListsKey<'static>,
    /// The use counts that the order comes from.
    uses: Uses,
    /// The number of items that match the search (0 without a search).
    pub count: usize,
    pub sections: Vec<Section>,
}

/// The values that the sections depend on.
#[derive(Clone, PartialEq)]
pub struct ListsKey<'a> {
    pub generation: u64,
    pub query: Cow<'a, str>,
    pub sort: SortOrder,
    pub favorites: Cow<'a, [String]>,
    pub recent: Cow<'a, [String]>,
    pub candidates: Cow<'a, [String]>,
    /// Tells if the lists have only samples: the hot-swap of a sample takes no other item.
    pub samples_only: bool,
}

impl ListsKey<'_> {
    /// Copy the borrowed values.
    fn into_owned(self) -> ListsKey<'static> {
        ListsKey {
            query: Cow::Owned(self.query.into_owned()),
            favorites: Cow::Owned(self.favorites.into_owned()),
            recent: Cow::Owned(self.recent.into_owned()),
            candidates: Cow::Owned(self.candidates.into_owned()),
            ..self
        }
    }

    /// Tell if `other` is another list for the person: another catalog, search or order.
    fn is_new_list(&self, other: &ListsKey) -> bool {
        self.generation != other.generation || self.query != other.query || self.sort != other.sort
    }
}

/// One section of the browser: its title, the salt of its ID, the entries
/// and the open state at the start.
pub struct Section {
    pub title: String,
    pub salt: String,
    pub entries: Vec<Entry>,
    /// The key of each entry (see [`crate::browser::BrowserItem::key`]), made once with the list.
    pub keys: Vec<String>,
    /// The groups of the entries, in their order.
    pub groups: Vec<Group>,
    pub open: bool,
    /// Tells if this is the section "Candidates": it has buttons and no subgroups.
    pub candidates: bool,
}

impl Section {
    /// Make a section of the entries `found` in their order.
    fn new(
        catalog: &Catalog,
        order: &CatalogOrder,
        (title, salt): (&str, &str),
        found: &[Found],
        groups: Vec<Group>,
        open: bool,
    ) -> Self {
        let entries = found.iter().map(|f| catalog.entries[f.index].clone());
        Self {
            title: title.to_owned(),
            salt: salt.to_owned(),
            entries: entries.collect(),
            keys: found.iter().map(|f| order.keys[f.index].clone()).collect(),
            groups,
            open,
            candidates: false,
        }
    }
}

impl Lists {
    /// Find the entries of each section that match the query of `key`, and sort them.
    ///
    /// `index` has the index of each entry by its key: a search for 32 keys in thousands
    /// of files is too slow for a key press.
    fn new(
        catalog: &Catalog,
        order: &CatalogOrder,
        index: &HashMap<String, usize>,
        key: ListsKey<'static>,
        uses: Uses,
    ) -> Self {
        let words = chooser::words(&key.query);
        let fits =
            |&entry: &usize| !key.samples_only || catalog.entries[entry].kind() == Kind::Sample;
        let rank = |entry: usize| {
            let rank = match_rank(&catalog.entries[entry], &words)?;
            Some(Found { index: entry, rank })
        };
        let listed = |keys: &[String]| -> Vec<usize> {
            let entries = keys.iter().filter_map(|key| index.get(key).copied());
            entries.filter(fits).collect()
        };
        let unranked = |index: usize| Found { index, rank: 0 };
        let used = uses.by_key();
        let sorted = |names: (&str, &str), sort, mut found: Vec<Found>, open| {
            let groups = arrange(catalog, order, sort, &used, &mut found);
            Section::new(catalog, order, names, &found, groups, open)
        };

        // The candidates stay in the order of the adds, and the search does not hide them.
        let found: Vec<Found> = listed(&key.candidates).into_iter().map(unranked).collect();
        let all = Group {
            title: String::new(),
            rows: 0..found.len(),
        };
        let names = ("Candidates", "candidates");
        let mut candidates = Section::new(catalog, order, names, &found, vec![all], true);
        candidates.candidates = true;
        let favorites = listed(&key.favorites)
            .into_iter()
            .filter_map(rank)
            .collect();
        // The recent items are always the newest first.
        let mut recent = listed(&key.recent);
        recent.retain(|&entry| rank(entry).is_some());
        let recent = recent.into_iter().map(unranked).collect();
        let mut sections = vec![
            candidates,
            sorted(("Favorites", "fav"), key.sort, favorites, true),
            sorted(("Recent", "recent"), SortOrder::Type, recent, false),
        ];

        let mut found: HashMap<Category, Vec<Found>> = HashMap::new();
        for row in (0..catalog.entries.len()).filter(fits).filter_map(rank) {
            let category = catalog.entries[row.index].category;
            found.entry(category).or_default().push(row);
        }
        let folders = (0..catalog.folders.len()).map(Category::Folder);
        let mut own: Vec<(u8, Section)> = Vec::new();
        for category in Category::FIXED.into_iter().chain(folders) {
            let title = match category {
                Category::Folder(index) => &super::rows::folder_title(&catalog.folders[index]),
                _ => category.title(),
            };
            let salt = format!("{category:?}");
            let rows = found.remove(&category).unwrap_or_default();
            let open = matches!(category, Category::Instruments | Category::AudioEffects);
            let best = rows.iter().map(|row| row.rank).min().unwrap_or(u8::MAX);
            own.push((best, sorted((title, &salt), key.sort, rows, open)));
        }
        let count = if key.query.is_empty() {
            0
        } else {
            // The section with the best result comes first: Enter in the search goes there.
            own.sort_by_key(|(best, _)| *best);
            different_keys(own.iter().map(|(_, section)| section))
        };
        sections.extend(own.into_iter().map(|(_, section)| section));
        Self {
            count,
            sections,
            key,
            uses,
        }
    }
}

/// Give the number of items in the sections. An item in two categories (for example a kit
/// in a user folder) counts once.
fn different_keys<'a>(sections: impl Iterator<Item = &'a Section>) -> usize {
    let mut keys: Vec<&String> = sections.flat_map(|s| &s.keys).collect();
    keys.sort_unstable();
    keys.dedup();
    keys.len()
}

/// Tell how well an entry fits the lower-case search `words`: 0 is the best (see
/// [`chooser::rank`]). `None` if a word is not in it.
fn match_rank(entry: &Entry, words: &[String]) -> Option<u8> {
    if words.is_empty() {
        return Some(0);
    }
    let tags = entry.tags.iter().map(String::as_str);
    let others: Vec<&str> = tags.chain([entry.detail.as_str(), entry.badge]).collect();
    chooser::rank(words, &entry.name, &entry.group, &others)
}

impl BrowserUi {
    /// Give the sections of the list. They are made again only when `wanted` changed.
    ///
    /// `uses` are the counts of now. The order takes them only for a new list: after a new
    /// search, another order, a new catalog, and when the browser shows again (see
    /// [`BrowserUi::renew_order`]). An add in between does not move the rows, so the next
    /// row stays under the pointer.
    pub(super) fn take_lists(&mut self, wanted: ListsKey, uses: Option<&Uses>) -> Lists {
        let old = self.lists.take();
        let uses = match old {
            Some(lists) if lists.key == wanted => return lists,
            Some(lists) if !lists.key.is_new_list(&wanted) => lists.uses,
            _ => uses.cloned().unwrap_or_default(),
        };
        let key = wanted.into_owned();
        Lists::new(
            self.items.catalog(),
            self.items.order(),
            self.items.index(),
            key,
            uses,
        )
    }

    /// Let the next frame sort the lists with the use counts of then.
    pub fn renew_order(&mut self) {
        self.lists = None;
    }
}
