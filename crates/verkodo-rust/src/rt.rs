//! What the rules stand on: numbers that never wrap around, and lists that know where to find what is looked up.
//! The same in every file verkodo writes.

use std::hash::Hash;
use std::sync::OnceLock;

/// Why a rule has no value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// A number does not fit into `Int`.
    TooLarge,
    DivisionByZero,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Error::TooLarge => "a number is too large",
            Error::DivisionByZero => "a division by zero",
        })
    }
}

impl std::error::Error for Error {}

/// A day, as the number of days since 1970-01-01.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date(pub Int);

pub fn add(a: Int, b: Int) -> Result<Int, Error> {
    a.checked_add(b).ok_or(Error::TooLarge)
}

pub fn sub(a: Int, b: Int) -> Result<Int, Error> {
    a.checked_sub(b).ok_or(Error::TooLarge)
}

pub fn mul(a: Int, b: Int) -> Result<Int, Error> {
    a.checked_mul(b).ok_or(Error::TooLarge)
}

pub fn neg(a: Int) -> Result<Int, Error> {
    a.checked_neg().ok_or(Error::TooLarge)
}

pub fn abs(a: Int) -> Result<Int, Error> {
    a.checked_abs().ok_or(Error::TooLarge)
}

/// The quotient whose remainder is never negative.
pub fn div(a: Int, b: Int) -> Result<Int, Error> {
    if b == 0 { Err(Error::DivisionByZero) } else { a.checked_div_euclid(b).ok_or(Error::TooLarge) }
}

/// The remainder, never negative.
pub fn rem(a: Int, b: Int) -> Result<Int, Error> {
    if b == 0 { Err(Error::DivisionByZero) } else { Ok(a.wrapping_rem_euclid(b)) }
}

pub fn count<T>(rows: impl Iterator<Item = T>) -> Int {
    // A list in memory has at most `isize::MAX` elements.
    rows.count() as Int
}

pub fn try_any<T>(rows: impl Iterator<Item = T>, holds: impl Fn(T) -> Result<bool, Error>) -> Result<bool, Error> {
    for row in rows {
        if holds(row)? {
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn try_all<T>(rows: impl Iterator<Item = T>, holds: impl Fn(T) -> Result<bool, Error>) -> Result<bool, Error> {
    for row in rows {
        if !holds(row)? {
            return Ok(false);
        }
    }
    Ok(true)
}

pub fn try_count<T>(rows: impl Iterator<Item = T>, keep: impl Fn(T) -> Result<bool, Error>) -> Result<Int, Error> {
    let mut n = 0;
    for row in rows {
        if keep(row)? {
            n += 1;
        }
    }
    Ok(n)
}

/// Adds up from the first element to the last; every sum on the way has to fit.
pub fn try_sum<T: Copy>(
    rows: impl Iterator<Item = T>,
    keep: impl Fn(T) -> Result<bool, Error>,
    value: impl Fn(T) -> Result<Int, Error>,
) -> Result<Int, Error> {
    let mut sum = 0;
    for row in rows {
        if keep(row)? {
            sum = add(sum, value(row)?)?;
        }
    }
    Ok(sum)
}

/// Where in a list each key is; made when it is first asked for, and kept up to date by `List::push`.
#[derive(Debug)]
pub struct Index<K>(OnceLock<std::collections::HashMap<K, Vec<usize>>>);

impl<K> Default for Index<K> {
    fn default() -> Self {
        Index(OnceLock::new())
    }
}

impl<K: Eq + Hash> Index<K> {
    /// Notes that the element at `at` has `key`, if the index has been made.
    pub fn enter(&mut self, key: K, at: usize) {
        if let Some(map) = self.0.get_mut() {
            map.entry(key).or_default().push(at);
        }
    }
}

/// An element of a list, with the indexes the rules look it up by.
pub trait Row {
    type Indexes: Default;
    fn enter(&self, at: usize, indexes: &mut Self::Indexes);
}

/// A list the rules go through. Reads like a slice; grows by `push`.
pub struct List<T: Row> {
    items: Vec<T>,
    indexes: T::Indexes,
}

/// Below this many elements, looking at each is faster than an index.
const FEW: usize = 16;

#[cfg(test)]
thread_local! {
    /// The tests ask for every case twice: once with indexes for every list, once without for short ones.
    pub static INDEX_ALL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn few() -> usize {
    #[cfg(test)]
    if INDEX_ALL.get() {
        return 0;
    }
    FEW
}

impl<T: Row> List<T> {
    pub fn new() -> Self {
        Vec::new().into()
    }

    pub fn push(&mut self, item: T) {
        item.enter(self.items.len(), &mut self.indexes);
        self.items.push(item);
    }

    pub fn into_vec(self) -> Vec<T> {
        self.items
    }

    /// The elements whose `key` is `wanted`, in order.
    pub fn having<'a, K: Copy + Eq + Hash + 'a, F: Fn(&T) -> K>(
        &'a self,
        index: impl Fn(&T::Indexes) -> &Index<K>,
        key: F,
        wanted: K,
    ) -> Having<'a, T, K, F> {
        if self.items.len() < few() {
            return Having::Each { rest: self.items.iter(), key, wanted };
        }
        let map = self.positions(index(&self.indexes), &key);
        Having::Known { items: &self.items, rest: map.get(&wanted).map_or(&[][..], |v| v).iter() }
    }

    /// The first element for each value of `key`, in order.
    pub fn distinct<'a, K: Copy + Eq + Hash + 'a, F: Fn(&T) -> K + 'a>(
        &'a self,
        index: impl Fn(&T::Indexes) -> &Index<K>,
        key: F,
    ) -> impl Iterator<Item = &'a T> {
        let map = (self.items.len() >= few()).then(|| self.positions(index(&self.indexes), &key));
        self.items.iter().enumerate().filter(move |(at, item)| match map {
            Some(map) => map.get(&key(item)).is_none_or(|all| all[0] == *at),
            None => self.items[..*at].iter().all(|before| key(before) != key(item)),
        }).map(|(_, item)| item)
    }

    fn positions<'a, K: Copy + Eq + Hash>(
        &self,
        index: &'a Index<K>,
        key: &impl Fn(&T) -> K,
    ) -> &'a std::collections::HashMap<K, Vec<usize>> {
        index.0.get_or_init(|| {
            let mut map = std::collections::HashMap::<K, Vec<usize>>::new();
            for (at, item) in self.items.iter().enumerate() {
                map.entry(key(item)).or_default().push(at);
            }
            map
        })
    }
}

/// What `List::having` finds.
pub enum Having<'a, T, K, F> {
    Each { rest: std::slice::Iter<'a, T>, key: F, wanted: K },
    Known { items: &'a [T], rest: std::slice::Iter<'a, usize> },
}

impl<'a, T, K: Eq, F: Fn(&T) -> K> Iterator for Having<'a, T, K, F> {
    type Item = &'a T;

    fn next(&mut self) -> Option<&'a T> {
        match self {
            Having::Each { rest, key, wanted } => rest.find(|item| key(item) == *wanted),
            Having::Known { items, rest } => rest.next().map(|&at| &items[at]),
        }
    }
}

impl<T: Row> From<Vec<T>> for List<T> {
    fn from(items: Vec<T>) -> Self {
        List { items, indexes: T::Indexes::default() }
    }
}

impl<T: Row> FromIterator<T> for List<T> {
    fn from_iter<I: IntoIterator<Item = T>>(items: I) -> Self {
        items.into_iter().collect::<Vec<T>>().into()
    }
}

impl<T: Row> Default for List<T> {
    fn default() -> Self {
        List::new()
    }
}

impl<T: Row> std::ops::Deref for List<T> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        &self.items
    }
}

impl<T: Row + Clone> Clone for List<T> {
    fn clone(&self) -> Self {
        self.items.clone().into()
    }
}

impl<T: Row + std::fmt::Debug> std::fmt::Debug for List<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.items.fmt(f)
    }
}

impl<T: Row + PartialEq> PartialEq for List<T> {
    fn eq(&self, other: &Self) -> bool {
        self.items == other.items
    }
}

impl<T: Row + Eq> Eq for List<T> {}
