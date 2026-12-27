//! How often and how recently the user added each browser item.
//!
//! The settings file keeps the list. It stays on this computer.

use std::cmp::Reverse;
use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// The most items with a count.
pub const MAX_USES: usize = 500;

/// The number of adds of one item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Use {
    /// The key of the item (see [`super::BrowserItem::key`]).
    key: String,
    count: u32,
}

/// The use of an item, for the sort.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Used {
    /// The number of adds.
    pub count: u32,
    /// The number of other items that the user added after it.
    pub age: usize,
}

/// The items that the user added, the newest first, at most [`MAX_USES`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Uses(Vec<Use>);

impl Uses {
    /// Start with the recent list `keys` (the newest first): each item has one use.
    pub fn from_recent(keys: &[String]) -> Self {
        let mut uses = Self::default();
        for key in keys.iter().rev() {
            uses.add(key);
        }
        uses
    }

    /// Count one more use of an item. A full list loses the item with the fewest uses, the
    /// oldest one of these.
    pub fn add(&mut self, key: &str) {
        let old = self.0.iter().position(|u| u.key == key);
        let count = old.map_or(0, |at| self.0.remove(at).count);
        let key = key.to_owned();
        let count = count.saturating_add(1);
        self.0.insert(0, Use { key, count });
        while self.0.len() > MAX_USES {
            let others = self.0.iter().enumerate().skip(1);
            let least = others.min_by_key(|(at, u)| (u.count, Reverse(*at)));
            let least = least.map_or(0, |(at, _)| at);
            self.0.remove(least);
        }
    }

    /// The number of items with a count.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Give the use of each item by its key.
    pub fn by_key(&self) -> HashMap<&str, Used> {
        let uses = self.0.iter().enumerate();
        uses.map(|(age, u)| {
            (
                u.key.as_str(),
                Used {
                    count: u.count,
                    age,
                },
            )
        })
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_use_counts_and_goes_to_the_front() {
        let mut uses = Uses::from_recent(&["new".into(), "old".into()]);
        uses.add("old");
        uses.add("third");
        let used = uses.by_key();
        assert_eq!(used["third"], Used { count: 1, age: 0 });
        assert_eq!(used["old"], Used { count: 2, age: 1 });
        assert_eq!(used["new"], Used { count: 1, age: 2 });
        assert_eq!(uses.len(), 3);
    }

    /// The list has a limit. What the user needs often stays, also when it is old.
    #[test]
    fn a_full_list_loses_the_oldest_item_with_the_fewest_uses() {
        let mut uses = Uses::default();
        uses.add("often");
        uses.add("often");
        for n in 0..MAX_USES + 5 {
            uses.add(&n.to_string());
        }
        let used = uses.by_key();
        assert_eq!(uses.len(), MAX_USES);
        assert_eq!(used["often"].count, 2);
        assert!(!used.contains_key("5") && used.contains_key("6"));
        assert_eq!(used[(MAX_USES + 4).to_string().as_str()].age, 0);
    }
}
