//! The order of the browser lists: A to Z, most used, last used or by type.
//!
//! [`CatalogOrder`] has the A to Z place of each entry. It reads all names, so the worker
//! thread of the scan makes it. [`arrange`] then only compares numbers: the window calls it
//! for each new search.

use std::collections::HashMap;
use std::ops::Range;

use serde::{Deserialize, Serialize};

use super::Catalog;
use super::uses::Used;

/// The order of the rows and the groups in each section of the browser.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SortOrder {
    /// A to Z. Numbers count as numbers, upper and lower case are equal.
    #[default]
    Name,
    /// The items that the user added most often come first.
    MostUsed,
    /// The items that the user added last come first.
    LastUsed,
    /// The order of the catalog: the effects by their task, the factory files first.
    Type,
}

impl SortOrder {
    /// All orders, in the order of the menu.
    pub const ALL: [Self; 4] = [Self::Name, Self::MostUsed, Self::LastUsed, Self::Type];

    /// The name for people.
    pub fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::MostUsed => "Most used",
            Self::LastUsed => "Last used",
            Self::Type => "By type",
        }
    }

    /// A sentence that tells the order.
    pub fn hint(self) -> &'static str {
        match self {
            Self::Name => "A to Z. \"Kick 2\" comes before \"Kick 10\"",
            Self::MostUsed => {
                "What you add most often comes first. A preview does not count. The rest is A to Z"
            }
            Self::LastUsed => {
                "What you added last comes first. A preview does not count. The rest is A to Z"
            }
            Self::Type => {
                "Effects by their task: EQ and filters, dynamics, drive, modulation, time, space, \
                 tools. Factory presets come before your own"
            }
        }
    }
}

/// The key and the A to Z place of each entry of a catalog.
#[derive(Debug, Default)]
pub struct CatalogOrder {
    /// The key of each entry (see [`super::BrowserItem::key`]).
    pub keys: Vec<String>,
    /// The place of the name of each entry. No two entries have the same place.
    names: Vec<usize>,
    /// The place of the group of each entry. Entries of one group have the same place.
    groups: Vec<usize>,
}

impl CatalogOrder {
    /// Read the names and the groups of `catalog`.
    pub fn new(catalog: &Catalog) -> Self {
        let entries = &catalog.entries;
        let mut by_name: Vec<usize> = (0..entries.len()).collect();
        by_name.sort_by_cached_key(|&i| (natural_key(&entries[i].name), &entries[i].name, i));
        let mut names = vec![0; entries.len()];
        for (place, index) in by_name.into_iter().enumerate() {
            names[index] = place;
        }
        let mut titles: Vec<&str> = entries.iter().map(|e| e.group.as_str()).collect();
        titles.sort_unstable();
        titles.dedup();
        // A subfolder comes directly after its folder: `/` sorts before all other characters.
        titles.sort_by_cached_key(|t| (natural_key(&t.replace('/', "\u{1}")), *t));
        let places: HashMap<&str, usize> = titles.into_iter().zip(0..).collect();
        Self {
            keys: entries.iter().map(|e| e.item.key()).collect(),
            names,
            groups: entries.iter().map(|e| places[e.group.as_str()]).collect(),
        }
    }
}

/// An entry that a section shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Found {
    /// The index in the catalog.
    pub index: usize,
    /// How well it fits the search: 0 is the best. 0 for all entries without a search.
    pub rank: u8,
}

/// The rows of one group of a section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// The title. Empty for the rows without a group.
    pub title: String,
    /// The places of its rows in the section.
    pub rows: Range<usize>,
}

/// The place of a group in a section, from the most important part to the last one.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct GroupPlace {
    /// The rows without a group come first.
    titled: bool,
    rank: u8,
    use_place: u64,
    /// The place in the A to Z order or of the first row. No two groups share it.
    place: usize,
}

/// Sort the entries `found` of a section, and give its groups.
///
/// The rows of a group stay together. A better [`Found::rank`] comes first in each order,
/// for a row and for a group (its best row). A group has the sum of the uses of its rows, or
/// its last use. With the same use, the A to Z order counts.
pub fn arrange(
    catalog: &Catalog,
    order: &CatalogOrder,
    sort: SortOrder,
    used: &HashMap<&str, Used>,
    found: &mut Vec<Found>,
) -> Vec<Group> {
    let used_of = |index: usize| used.get(order.keys[index].as_str());
    let by_type = sort == SortOrder::Type;
    let mut groups: HashMap<usize, (GroupPlace, u64)> = HashMap::new();
    let mut rows = Vec::with_capacity(found.len());
    for (at, &Found { index, rank }) in found.iter().enumerate() {
        let group = order.groups[index];
        let count = used_of(index).map_or(0, |u| u64::from(u.count));
        let use_place = match sort {
            SortOrder::Name | SortOrder::Type => 0,
            SortOrder::MostUsed => u64::MAX - count,
            SortOrder::LastUsed => used_of(index).map_or(u64::MAX, |u| u.age as u64),
        };
        let (place, total) = groups.entry(group).or_insert((
            GroupPlace {
                titled: !by_type && !catalog.entries[index].group.is_empty(),
                rank,
                use_place,
                place: if by_type { at } else { group },
            },
            0,
        ));
        *total += count;
        place.rank = place.rank.min(rank);
        place.use_place = match sort {
            SortOrder::MostUsed => u64::MAX - *total,
            _ => place.use_place.min(use_place),
        };
        let place = if by_type { at } else { order.names[index] };
        rows.push((group, (rank, use_place, place), found[at]));
    }
    rows.sort_unstable_by_key(|&(group, place, _)| (groups[&group].0, place));
    *found = rows.iter().map(|(.., row)| *row).collect();
    let mut sections: Vec<Group> = Vec::with_capacity(groups.len());
    let mut start = 0;
    for part in rows.chunk_by(|a, b| a.0 == b.0) {
        sections.push(Group {
            title: catalog.entries[part[0].2.index].group.clone(),
            rows: start..start + part.len(),
        });
        start += part.len();
    }
    sections
}

/// Give a text that sorts as people expect: without the case, and with numbers by their
/// value ("Kick 2" before "Kick 10").
fn natural_key(text: &str) -> String {
    let lower = text.to_lowercase();
    let mut key = String::with_capacity(lower.len() + 4);
    let mut rest = lower.as_str();
    while let Some(first) = rest.chars().next() {
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        if digits == 0 {
            key.push(first);
            rest = &rest[first.len_utf8()..];
            continue;
        }
        let (number, after) = rest.split_at(digits);
        let number = number.trim_start_matches('0');
        // The number of digits comes before the digits: a longer number is a larger one.
        // The "0" keeps numbers between the signs and the letters.
        key.push('0');
        let length = u32::try_from(number.len()).unwrap_or(u32::MAX);
        key.push(char::from_u32(length.saturating_add(1)).unwrap_or(char::MAX));
        key.push_str(number);
        rest = after;
    }
    key
}

#[cfg(test)]
#[path = "sort_tests.rs"]
mod tests;
