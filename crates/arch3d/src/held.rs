//! The lists a mesh is made of. A copy of a [`Held`] list shares its items until one of the two is changed, so a
//! scene of a garden with thousands of plants is copied in no time and takes no second place in memory. What was once
//! worked out of the items ([`Held::print`], [`Held::reach`]) stays with them until they change.

use std::ops::{Deref, DerefMut};
use std::sync::{Arc, OnceLock};

/// What a [`Held`] list may hold: something that can be told apart by its bits.
pub trait Item: Clone {
    /// Give `feed` the bits of the item, 32 at a time.
    fn bits(&self, feed: &mut impl FnMut(u32));

    /// Whether it is no infinite number and no number that is none.
    fn is_finite(&self) -> bool;
}

impl Item for u32 {
    fn bits(&self, feed: &mut impl FnMut(u32)) {
        feed(*self);
    }

    fn is_finite(&self) -> bool {
        true
    }
}

impl<const N: usize> Item for [f32; N] {
    fn bits(&self, feed: &mut impl FnMut(u32)) {
        self.iter().for_each(|v| feed(v.to_bits()));
    }

    fn is_finite(&self) -> bool {
        self.iter().all(|v| v.is_finite())
    }
}

/// What was worked out of the items, each when it was first asked for.
#[derive(Clone, Debug, Default)]
struct Known {
    print: OnceLock<u64>,
    finite: OnceLock<bool>,
    reach: OnceLock<[[f32; 3]; 2]>,
}

#[derive(Clone, Debug)]
struct Inner<T> {
    items: Vec<T>,
    known: Known,
}

/// A list whose copies share its items until one is changed. It reads and writes like a `Vec`.
pub struct Held<T>(Arc<Inner<T>>);

impl<T: Item> Held<T> {
    pub fn new() -> Self {
        Vec::new().into()
    }

    /// Whether the two are one list in memory, so equal without a look at their items.
    pub fn is_one(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// A number that tells the list apart from any other in memory now. It may belong to another list once the last
    /// copy of this one is gone.
    pub fn address(&self) -> usize {
        Arc::as_ptr(&self.0) as usize
    }

    /// A number made of the items: equal lists have equal ones.
    pub fn print(&self) -> u64 {
        *self.0.known.print.get_or_init(|| {
            let mut h = 0x9e37_79b9_7f4a_7c15u64 ^ self.0.items.len() as u64;
            for item in &self.0.items {
                item.bits(&mut |v| h = (h ^ u64::from(v)).wrapping_mul(0xff51_afd7_ed55_8ccd).rotate_left(29));
            }
            h ^ (h >> 32)
        })
    }

    /// Whether every number in it is one, and finite.
    pub fn is_finite(&self) -> bool {
        *self.0.known.finite.get_or_init(|| self.0.items.iter().all(Item::is_finite))
    }
}

impl Held<[f32; 3]> {
    /// The least and the largest coordinates of the points, turned inside out when there are none. What is not a number
    /// is passed over.
    pub fn reach(&self) -> [[f32; 3]; 2] {
        *self.0.known.reach.get_or_init(|| {
            let wider = |[lo, hi]: [[f32; 3]; 2], p: &[f32; 3]| {
                [[lo[0].min(p[0]), lo[1].min(p[1]), lo[2].min(p[2])], [hi[0].max(p[0]), hi[1].max(p[1]), hi[2].max(p[2])]]
            };
            self.0.items.iter().fold([[f32::INFINITY; 3], [f32::NEG_INFINITY; 3]], wider)
        })
    }
}

impl<T> Clone for Held<T> {
    fn clone(&self) -> Self {
        Held(Arc::clone(&self.0))
    }
}

impl<T: Item> Default for Held<T> {
    fn default() -> Self {
        Held::new()
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for Held<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.items.fmt(f)
    }
}

impl<T: PartialEq> PartialEq for Held<T> {
    /// As two `Vec`s are equal: a list with something in it that is not a number is not equal to itself.
    fn eq(&self, other: &Self) -> bool {
        self.0.items == other.0.items
    }
}

impl<T: PartialEq> PartialEq<Vec<T>> for Held<T> {
    fn eq(&self, other: &Vec<T>) -> bool {
        self.0.items == *other
    }
}

impl<T: PartialEq> PartialEq<Held<T>> for Vec<T> {
    fn eq(&self, other: &Held<T>) -> bool {
        *self == other.0.items
    }
}

impl<T> From<Vec<T>> for Held<T> {
    fn from(items: Vec<T>) -> Self {
        Held(Arc::new(Inner { items, known: Known::default() }))
    }
}

impl<T: Clone> From<Held<T>> for Vec<T> {
    fn from(held: Held<T>) -> Self {
        Arc::try_unwrap(held.0).map_or_else(|shared| shared.items.clone(), |own| own.items)
    }
}

impl<T> FromIterator<T> for Held<T> {
    fn from_iter<I: IntoIterator<Item = T>>(items: I) -> Self {
        items.into_iter().collect::<Vec<T>>().into()
    }
}

impl<T> Deref for Held<T> {
    type Target = Vec<T>;

    fn deref(&self) -> &Vec<T> {
        &self.0.items
    }
}

impl<T: Clone> DerefMut for Held<T> {
    fn deref_mut(&mut self) -> &mut Vec<T> {
        let inner = Arc::make_mut(&mut self.0);
        inner.known = Known::default();
        &mut inner.items
    }
}

impl<'a, T> IntoIterator for &'a Held<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.items.iter()
    }
}

impl<'a, T: Clone> IntoIterator for &'a mut Held<T> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

impl<T: Clone> IntoIterator for Held<T> {
    type Item = T;
    type IntoIter = std::vec::IntoIter<T>;

    fn into_iter(self) -> Self::IntoIter {
        Vec::from(self).into_iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_shares_until_it_is_changed() {
        let a: Held<u32> = vec![1, 2, 3].into();
        let mut b = a.clone();
        assert!(a.is_one(&b) && a.print() == b.print());
        b.push(4);
        assert!(!a.is_one(&b) && a.print() != b.print());
        assert_eq!((a.len(), b.len()), (3, 4));
        b.pop();
        assert_eq!(a, b);
        assert_eq!(a.print(), b.print(), "a print is of the items as they are now");
    }

    #[test]
    fn the_box_follows_the_points() {
        let mut p: Held<[f32; 3]> = vec![[0.0, 1.0, 2.0], [3.0, -1.0, 0.0]].into();
        assert_eq!((p.reach(), p.is_finite()), ([[0.0, -1.0, 0.0], [3.0, 1.0, 2.0]], true));
        p[0][2] = f32::NAN;
        assert!(!p.is_finite());
        assert_eq!(p.reach()[1][2], 0.0, "what is no number is in no box");
        assert!(Held::<[f32; 3]>::new().reach()[0][0] > 0.0);
    }

    /// Two lists that differ only by the sign of a zero, or in what is not a number, are told apart.
    #[test]
    fn prints_are_of_the_bits() {
        let of = |v: f32| Held::from(vec![[v, 1.0]]).print();
        assert_ne!(of(0.0), of(-0.0));
        assert_eq!(of(f32::NAN), of(f32::NAN));
        assert_ne!(Held::from(vec![1u32, 2]).print(), Held::from(vec![2u32, 1]).print());
    }
}
