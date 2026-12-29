//! A map whose values are shared by its copies: the undo steps of a drawing hold a model's geometry and
//! its pictures once, not once each.

use std::borrow::Borrow;
use std::collections::{BTreeMap, btree_map};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

/// Names to large values. A copy of the map shares them; one that is changed ([`SharedMap::get_mut`]) is
/// copied first when another map still holds it. Written as a plain map.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SharedMap<T>(BTreeMap<String, Arc<T>>);

type Pair<'a, T> = (&'a String, &'a T);

/// The entries of a [`SharedMap`] by name.
pub type Iter<'a, T> = std::iter::Map<btree_map::Iter<'a, String, Arc<T>>, fn((&'a String, &'a Arc<T>)) -> Pair<'a, T>>;

impl<T> SharedMap<T> {
    /// The number of entries.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The value of `key`.
    pub fn get<Q: Ord + ?Sized>(&self, key: &Q) -> Option<&T>
    where
        String: Borrow<Q>,
    {
        self.0.get(key).map(|v| &**v)
    }

    /// The values as the maps share them.
    pub fn all_shared(&self) -> impl Iterator<Item = &Arc<T>> {
        self.0.values()
    }

    /// Whether there is a value of `key`.
    pub fn contains_key<Q: Ord + ?Sized>(&self, key: &Q) -> bool
    where
        String: Borrow<Q>,
    {
        self.0.contains_key(key)
    }

    /// Give `key` a value; the one it had.
    pub fn insert(&mut self, key: String, value: impl Into<Arc<T>>) -> Option<Arc<T>> {
        self.0.insert(key, value.into())
    }

    /// Give `key` a value unless it has one.
    pub fn insert_new(&mut self, key: String, value: impl Into<Arc<T>>) {
        self.0.entry(key).or_insert_with(|| value.into());
    }

    /// Take `key` out.
    pub fn remove<Q: Ord + ?Sized>(&mut self, key: &Q) -> Option<Arc<T>>
    where
        String: Borrow<Q>,
    {
        self.0.remove(key)
    }

    /// Keep the entries `keep` says.
    pub fn retain(&mut self, mut keep: impl FnMut(&String, &T) -> bool) {
        self.0.retain(|k, v| keep(k, v));
    }

    /// Take all entries out.
    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// The entries by name.
    pub fn iter(&self) -> Iter<'_, T> {
        self.0.iter().map(|(k, v)| (k, &**v))
    }

    /// The names in order.
    pub fn keys(&self) -> btree_map::Keys<'_, String, Arc<T>> {
        self.0.keys()
    }

    /// The values by name.
    pub fn values(&self) -> impl DoubleEndedIterator<Item = &T> + Clone {
        self.0.values().map(|v| &**v)
    }

    /// The shared value of `key`.
    pub fn shared<Q: Ord + ?Sized>(&self, key: &Q) -> Option<&Arc<T>>
    where
        String: Borrow<Q>,
    {
        self.0.get(key)
    }
}

impl<T: Clone> SharedMap<T> {
    /// The value of `key` to change, this map's own from then on.
    pub fn get_mut<Q: Ord + ?Sized>(&mut self, key: &Q) -> Option<&mut T>
    where
        String: Borrow<Q>,
    {
        self.0.get_mut(key).map(Arc::make_mut)
    }
}

impl<T> Default for SharedMap<T> {
    fn default() -> Self {
        SharedMap(BTreeMap::new())
    }
}

/// Values two maps share are not looked through.
impl<T: PartialEq> PartialEq for SharedMap<T> {
    fn eq(&self, other: &Self) -> bool {
        let same = |a: &Arc<T>, b: &Arc<T>| Arc::ptr_eq(a, b) || **a == **b;
        self.len() == other.len() && self.0.iter().zip(&other.0).all(|((ka, a), (kb, b))| ka == kb && same(a, b))
    }
}

impl<T, Q: Ord + ?Sized> std::ops::Index<&Q> for SharedMap<T>
where
    String: Borrow<Q>,
{
    type Output = T;

    fn index(&self, key: &Q) -> &T {
        &self.0[key]
    }
}

impl<'a, T> IntoIterator for &'a SharedMap<T> {
    type Item = Pair<'a, T>;
    type IntoIter = Iter<'a, T>;

    fn into_iter(self) -> Iter<'a, T> {
        self.iter()
    }
}

impl<T> FromIterator<(String, T)> for SharedMap<T> {
    fn from_iter<I: IntoIterator<Item = (String, T)>>(entries: I) -> Self {
        SharedMap(entries.into_iter().map(|(k, v)| (k, Arc::new(v))).collect())
    }
}

impl<T> Extend<(String, T)> for SharedMap<T> {
    fn extend<I: IntoIterator<Item = (String, T)>>(&mut self, entries: I) {
        self.0.extend(entries.into_iter().map(|(k, v)| (k, Arc::new(v))));
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::super::{ArchModel, ImageRgba, SymbolMesh};
    use super::*;

    #[test]
    fn copies_of_a_model_share_its_symbols_and_pictures() {
        let mut m = ArchModel::default();
        m.symbols.insert("fir".into(), SymbolMesh { key: "fir".into(), ..Default::default() });
        m.images.insert("oak".into(), ImageRgba { width: 1, height: 1, rgba: vec![9; 4], ..Default::default() });
        let mut step = m.clone();
        assert!(Arc::ptr_eq(m.symbols.shared("fir").unwrap(), step.symbols.shared("fir").unwrap()));
        assert!(Arc::ptr_eq(m.images.shared("oak").unwrap(), step.images.shared("oak").unwrap()));
        assert!(step == m);
        // A change stays the changed copy's.
        step.symbols.get_mut("fir").unwrap().key = "pine".into();
        assert_eq!(m.symbols.get("fir").unwrap().key, "fir");
        assert!(step != m);
    }

    #[test]
    fn it_is_written_as_a_plain_map() {
        let shared: SharedMap<u32> = [("b".to_string(), 2), ("a".to_string(), 1)].into_iter().collect();
        assert_eq!(serde_json::to_string(&shared).unwrap(), r#"{"a":1,"b":2}"#);
        assert!(serde_json::from_str::<SharedMap<u32>>(r#"{"a":1,"b":2}"#).unwrap() == shared);
    }
}
