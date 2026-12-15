//! Counts for the query endpoint's `total`, kept until the table's next
//! change event. Counting a big filtered table is the slow half of a page.

use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard, PoisonError},
};

use serde_json::Value;

pub const MAX_ENTRIES: usize = 1_000;

/// One query's count: the table, the filter, the search and, when the
/// filter says `"me"`, who is asking.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TotalKey {
    table: String,
    /// The `where` JSON as text; serde_json sorts object keys.
    filter: String,
    search: Option<String>,
    me: Option<String>,
    /// With a search, the fields it looked in: an app sees fewer than the workspace.
    searched: Option<String>,
}

impl TotalKey {
    pub fn new(table: &str, filter: Option<&Value>, search: Option<&str>, me: &str) -> Self {
        let filter = filter.filter(|v| !v.is_null());
        TotalKey {
            table: table.to_owned(),
            filter: filter.map(Value::to_string).unwrap_or_default(),
            search: search.map(str::to_owned),
            me: filter.is_some_and(mentions_me).then(|| me.to_owned()),
            searched: None,
        }
    }

    /// Records which fields `search` covered, so apps with narrower grants
    /// don't share counts with the workspace.
    pub fn searching(mut self, fields: &[crate::meta::Field]) -> Self {
        if self.search.is_some() {
            self.searched = Some(
                fields
                    .iter()
                    .map(|f| f.id.as_str())
                    .collect::<Vec<_>>()
                    .join(","),
            );
        }
        self
    }
}

/// True when `"me"` appears anywhere in the filter. Over-cautious (it
/// also matches a text field compared with "me"), which only costs a count.
fn mentions_me(v: &Value) -> bool {
    match v {
        Value::String(s) => s == "me",
        Value::Array(items) => items.iter().any(mentions_me),
        Value::Object(map) => map.values().any(mentions_me),
        _ => false,
    }
}

#[derive(Default)]
pub struct TotalCache {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    counts: HashMap<TotalKey, u32>,
    /// Bumped by every invalidation. A count started before a bump is stale.
    generation: u64,
}

impl TotalCache {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn get(&self, key: &TotalKey) -> Option<u32> {
        self.lock().counts.get(key).copied()
    }

    /// Read before counting; pass to [`Self::put`].
    pub fn generation(&self) -> u64 {
        self.lock().generation
    }

    /// Keeps a count, unless something changed since `generation`.
    pub fn put(&self, key: TotalKey, generation: u64, total: u32) {
        let mut inner = self.lock();
        if inner.generation != generation {
            return;
        }
        if inner.counts.len() >= MAX_ENTRIES && !inner.counts.contains_key(&key) {
            if let Some(old) = inner.counts.keys().next().cloned() {
                inner.counts.remove(&old);
            }
        }
        inner.counts.insert(key, total);
    }

    pub fn forget_table(&self, table: &str) {
        let mut inner = self.lock();
        inner.counts.retain(|k, _| k.table != table);
        inner.generation += 1;
    }

    pub fn clear(&self) {
        let mut inner = self.lock();
        inner.counts.clear();
        inner.generation += 1;
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.lock().counts.len()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn key(table: &str, filter: Option<Value>, search: Option<&str>, me: &str) -> TotalKey {
        TotalKey::new(table, filter.as_ref(), search, me)
    }

    #[test]
    fn counts_are_kept_per_query_until_their_table_changes() {
        let cache = TotalCache::default();
        let all = key("tbl_a", None, None, "usr_1");
        let done = key("tbl_a", Some(json!({ "fld_done": true })), None, "usr_1");
        let other = key("tbl_b", None, None, "usr_1");
        let g = cache.generation();
        cache.put(all.clone(), g, 5);
        cache.put(done.clone(), g, 2);
        cache.put(other.clone(), g, 9);
        assert_eq!(
            (cache.get(&all), cache.get(&done), cache.get(&other)),
            (Some(5), Some(2), Some(9))
        );
        assert_eq!(cache.get(&key("tbl_a", None, Some("inv"), "usr_1")), None);

        cache.forget_table("tbl_a");
        assert_eq!(
            (cache.get(&all), cache.get(&done), cache.get(&other)),
            (None, None, Some(9))
        );
        cache.clear();
        assert_eq!(cache.get(&other), None);
    }

    #[test]
    fn a_count_that_raced_a_change_isnt_kept() {
        let cache = TotalCache::default();
        let all = key("tbl_a", None, None, "usr_1");
        let g = cache.generation();
        cache.forget_table("tbl_a"); // an event arrives while the count runs
        cache.put(all.clone(), g, 5);
        assert_eq!(cache.get(&all), None);
    }

    #[test]
    fn only_filters_on_me_are_kept_per_user() {
        let mine = |me| {
            key(
                "tbl_a",
                Some(json!({ "and": [{ "fld_own": { "in": ["me"] } }] })),
                None,
                me,
            )
        };
        assert_ne!(mine("usr_1"), mine("usr_2"));
        let theirs = |me| key("tbl_a", Some(json!({ "fld_own": "usr_1" })), None, me);
        assert_eq!(theirs("usr_1"), theirs("usr_2"));
        assert_eq!(
            key("tbl_a", Some(Value::Null), None, "usr_1"),
            key("tbl_a", None, None, "usr_2")
        );
    }

    #[test]
    fn the_cache_holds_at_most_1000_counts() {
        let cache = TotalCache::default();
        let g = cache.generation();
        for i in 0..1_500_u32 {
            cache.put(key(&format!("tbl_{i}"), None, None, "usr_1"), g, i);
        }
        assert_eq!(cache.len(), MAX_ENTRIES);
        assert_eq!(
            cache.get(&key("tbl_1499", None, None, "usr_1")),
            Some(1_499)
        );
    }
}
