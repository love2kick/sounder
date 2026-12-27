//! Tests of the order of the browser lists.

use std::path::PathBuf;

use super::*;
use crate::browser::uses::Uses;
use crate::browser::{BrowserItem, Category, Entry, ScanInput, scan};

/// A catalog of samples with these groups and names. The key is `sample:<group>/<name>`.
fn catalog(rows: &[(&str, &str)]) -> Catalog {
    let entry = |&(group, name): &(&str, &str)| Entry {
        name: name.into(),
        detail: String::new(),
        group: group.into(),
        category: Category::Samples,
        item: BrowserItem::Sample(PathBuf::from(format!("{group}/{name}"))),
        tags: Vec::new(),
        badge: "",
    };
    Catalog {
        entries: rows.iter().map(entry).collect(),
        folders: Vec::new(),
    }
}

/// Sort all entries. Give the names, and the titles of the groups with their sizes.
fn sorted(
    catalog: &Catalog,
    sort: SortOrder,
    uses: &Uses,
    rank: impl Fn(&Entry) -> u8,
) -> (Vec<String>, Vec<(String, usize)>) {
    let entries = catalog.entries.iter().enumerate();
    let mut found = entries
        .map(|(index, e)| Found {
            index,
            rank: rank(e),
        })
        .collect();
    let order = CatalogOrder::new(catalog);
    let groups = arrange(catalog, &order, sort, &uses.by_key(), &mut found);
    let names = found.iter().map(|f| catalog.entries[f.index].name.clone());
    let groups = groups.into_iter().map(|g| (g.title, g.rows.len()));
    (names.collect(), groups.collect())
}

fn names(catalog: &Catalog, sort: SortOrder, uses: &Uses) -> Vec<String> {
    sorted(catalog, sort, uses, |_| 0).0
}

#[test]
fn names_sort_with_their_numbers_and_without_the_case() {
    let expected = [
        "808 Kick",
        "_Kick",
        "Bass",
        "Init",
        "Kick",
        "kick 1b",
        "KICK 2",
        "Kick 02",
        "Kick 10",
        "Kick 99999999999999999999998",
        "Kick 99999999999999999999999",
        "Kick A",
        "snare",
        "Бас",
        "бочка 9",
        "Бочка 10",
    ];
    let mut mixed: Vec<(&str, &str)> = expected.iter().map(|n| ("", *n)).collect();
    mixed.reverse();
    let found = names(&catalog(&mixed), SortOrder::Name, &Uses::default());
    assert_eq!(found, expected);
}

#[test]
fn groups_stay_together_and_sort_too() {
    let catalog = catalog(&[
        ("Pack 10", "b"),
        ("Pack 2", "c"),
        ("Pack 10", "a"),
        ("Pack 2 more", "x"),
        ("Pack 2/deep", "d"),
        ("", "z"),
    ]);
    let none = Uses::default();
    let titles = |sort, uses: &Uses| {
        let groups = sorted(&catalog, sort, uses, |_| 0).1;
        groups.into_iter().map(|(t, _)| t).collect::<Vec<_>>()
    };
    let (rows, groups) = sorted(&catalog, SortOrder::Name, &none, |_| 0);
    assert_eq!(rows, ["z", "c", "d", "x", "a", "b"]);
    assert_eq!(groups[4], ("Pack 10".to_owned(), 2));
    // Rows without a group first, and a subfolder after its folder.
    assert_eq!(
        titles(SortOrder::Name, &none),
        ["", "Pack 2", "Pack 2/deep", "Pack 2 more", "Pack 10"]
    );
    // The order of the catalog, each group one time.
    assert_eq!(
        titles(SortOrder::Type, &none),
        ["Pack 10", "Pack 2", "Pack 2 more", "Pack 2/deep", ""]
    );
    assert_eq!(names(&catalog, SortOrder::Type, &none)[..2], ["b", "a"]);
    let mut uses = Uses::default();
    for key in ["10/a", "10/b", "2/c"] {
        uses.add(&format!("sample:Pack {key}"));
    }
    // Two uses in "Pack 10", but the last one in "Pack 2".
    assert_eq!(titles(SortOrder::MostUsed, &uses)[1], "Pack 10");
    assert_eq!(titles(SortOrder::LastUsed, &uses)[1], "Pack 2");
}

#[test]
fn uses_sort_and_the_same_use_sorts_by_name() {
    let catalog = catalog(&[("", "d"), ("", "c"), ("", "b 10"), ("", "b 9"), ("", "a")]);
    let mut uses = Uses::default();
    for name in ["d", "d", "c", "b 10", "b 9"] {
        uses.add(&format!("sample:/{name}"));
    }
    assert_eq!(
        names(&catalog, SortOrder::MostUsed, &uses),
        ["d", "b 9", "b 10", "c", "a"]
    );
    assert_eq!(
        names(&catalog, SortOrder::LastUsed, &uses),
        ["b 9", "b 10", "c", "d", "a"]
    );
}

/// A better result of a search comes first in each order, also its group.
#[test]
fn a_good_result_stays_high() {
    let catalog = catalog(&[("A", "a"), ("A", "best"), ("B", "b"), ("C", "best too")]);
    let mut uses = Uses::default();
    uses.add("sample:B/b");
    uses.add("sample:A/a");
    let rank = |e: &Entry| u8::from(!e.name.starts_with("best"));
    for sort in SortOrder::ALL {
        let (rows, groups) = sorted(&catalog, sort, &uses, rank);
        assert_eq!(groups[2].0, "B", "{sort:?}");
        assert_eq!(rows[3], "b", "{sort:?}");
        let best = rows.iter().position(|n| n == "best").unwrap();
        assert_eq!(rows[best + 1], "a", "{sort:?}");
    }
}

/// "By type" keeps the order of the catalog, and "Name" finds the EQ under E.
#[test]
fn the_effects_keep_their_order_by_type() {
    let mut catalog = scan(&ScanInput::default());
    catalog
        .entries
        .retain(|e| e.category == Category::AudioEffects);
    let none = Uses::default();
    let own: Vec<String> = catalog.entries.iter().map(|e| e.name.clone()).collect();
    assert_eq!(names(&catalog, SortOrder::Type, &none), own);
    let by_name = names(&catalog, SortOrder::Name, &none);
    assert!(by_name.is_sorted_by_key(|n| n.to_lowercase()));
    assert_ne!(by_name, own);
}
