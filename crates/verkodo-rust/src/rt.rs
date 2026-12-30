// SPDX-SnippetCopyrightText: 2026 falkOSS – Falcon Lake Open Source Software gUG (haftungsbeschränkt) i. G. and the verkodo contributors
// SPDX-License-Identifier: MIT
//
// Permission is hereby granted, free of charge, to any person obtaining a copy of this software and
// associated documentation files (the "Software"), to deal in the Software without restriction, including
// without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the
// following conditions:
//
// The above copyright notice and this permission notice shall be included in all copies or substantial
// portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT
// LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO
// EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER
// IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE
// USE OR OTHER DEALINGS IN THE SOFTWARE.

//! What the rules stand on: numbers that never wrap around, and lists that know where to find what is looked up.
//! The same in every file verkodo writes.

use std::hash::Hash;
use std::sync::OnceLock;

/// Why a rule has no value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// A number does not fit into `Int`, or a fraction not into two `i128`.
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

/// An exact fraction in lowest terms, above and below the line an `i128`; numbers and percentages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Fraction {
    num: i128,
    den: i128,
}

/// An amount of money in euros, exact: a third of a cent is one too, until the rules round it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Money(pub Fraction);

impl Money {
    pub fn cents(n: i128) -> Money {
        let g = gcd(n, 100);
        Money(Fraction { num: n / g, den: 100 / g })
    }

    /// The amount in cents; none if there are fractions of a cent, or if it is too large.
    pub fn as_cents(self) -> Option<i128> {
        if 100 % self.0.den == 0 { self.0.num.checked_mul(100 / self.0.den) } else { None }
    }
}

/// The greatest common divisor of a number and one above zero.
fn gcd(a: i128, b: i128) -> i128 {
    let (mut a, mut b) = (a.unsigned_abs(), b.unsigned_abs());
    while a != 0 {
        (a, b) = (b % a, a);
    }
    // It divides `b`, so it fits.
    b as i128
}

impl Fraction {
    /// `num / den`, in any terms.
    pub fn new(num: i128, den: i128) -> Result<Fraction, Error> {
        ratio(Fraction { num, den: 1 }, Fraction { num: den, den: 1 })
    }

    pub const fn int(n: Int) -> Fraction {
        Fraction { num: n as i128, den: 1 }
    }

    /// `num / den`, already in lowest terms and `den` above zero, as verkodo writes it.
    pub(super) const fn lowest(num: i128, den: i128) -> Fraction {
        Fraction { num, den }
    }

    /// The numerator in lowest terms; it has the sign.
    pub fn num(self) -> i128 {
        self.num
    }

    /// The denominator in lowest terms, above zero.
    pub fn den(self) -> i128 {
        self.den
    }
}

impl Ord for Fraction {
    /// Exactly and without a product that may not fit: by the whole parts, then by what is left of each, turned over.
    fn cmp(&self, o: &Fraction) -> std::cmp::Ordering {
        use std::cmp::Ordering::*;
        if self.den == o.den {
            return self.num.cmp(&o.num);
        }
        let (mut a, mut b) = ((self.num, self.den), (o.num, o.den));
        loop {
            let whole = a.0.div_euclid(a.1).cmp(&b.0.div_euclid(b.1));
            if whole != Equal {
                return whole;
            }
            match (a.0.rem_euclid(a.1), b.0.rem_euclid(b.1)) {
                (0, 0) => return Equal,
                (0, _) => return Less,
                (_, 0) => return Greater,
                (x, y) => (a, b) = ((b.1, y), (a.1, x)),
            }
        }
    }
}

impl PartialOrd for Fraction {
    fn partial_cmp(&self, o: &Fraction) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

/// What is computed with: `Int` and `Fraction`. What does not fit is `None`.
pub trait Number: Copy {
    const ZERO: Self;
    fn plus(self, o: Self) -> Option<Self>;
    fn times(self, o: Self) -> Option<Self>;
    fn minus(self, o: Self) -> Option<Self>;
    fn size(self) -> Option<Self>;
}

impl Number for Int {
    const ZERO: Int = 0;
    fn plus(self, o: Int) -> Option<Int> {
        self.checked_add(o)
    }
    fn times(self, o: Int) -> Option<Int> {
        self.checked_mul(o)
    }
    fn minus(self, o: Int) -> Option<Int> {
        self.checked_sub(o)
    }
    fn size(self) -> Option<Int> {
        self.checked_abs()
    }
}

impl Number for Fraction {
    const ZERO: Fraction = Fraction::int(0);
    fn plus(self, o: Fraction) -> Option<Fraction> {
        let g = gcd(self.den, o.den);
        let num = self.num.checked_mul(o.den / g)?.checked_add(o.num.checked_mul(self.den / g)?)?;
        // Only what the denominators share can still be divided out.
        let h = gcd(num, g);
        Some(Fraction { num: num / h, den: (self.den / h).checked_mul(o.den / g)? })
    }
    fn times(self, o: Fraction) -> Option<Fraction> {
        let (g, h) = (gcd(self.num, o.den), gcd(o.num, self.den));
        Some(Fraction {
            num: (self.num / g).checked_mul(o.num / h)?,
            den: (self.den / h).checked_mul(o.den / g)?,
        })
    }
    fn minus(self, o: Fraction) -> Option<Fraction> {
        self.plus(Fraction { num: o.num.checked_neg()?, den: o.den })
    }
    fn size(self) -> Option<Fraction> {
        Some(Fraction { num: self.num.checked_abs()?, den: self.den })
    }
}

pub fn add<N: Number>(a: N, b: N) -> Result<N, Error> {
    a.plus(b).ok_or(Error::TooLarge)
}

pub fn sub<N: Number>(a: N, b: N) -> Result<N, Error> {
    a.minus(b).ok_or(Error::TooLarge)
}

pub fn mul<N: Number>(a: N, b: N) -> Result<N, Error> {
    a.times(b).ok_or(Error::TooLarge)
}

pub fn neg<N: Number>(a: N) -> Result<N, Error> {
    sub(N::ZERO, a)
}

pub fn abs<N: Number>(a: N) -> Result<N, Error> {
    a.size().ok_or(Error::TooLarge)
}

/// `a / b`, exactly.
pub fn ratio(a: Fraction, b: Fraction) -> Result<Fraction, Error> {
    if b.num == 0 {
        return Err(Error::DivisionByZero);
    }
    let over = if b.num > 0 { Some((b.den, b.num)) } else { b.den.checked_neg().zip(b.num.checked_neg()) };
    let (num, den) = over.ok_or(Error::TooLarge)?;
    mul(a, Fraction { num, den })
}

/// `n` times the step `u`, where `n` is made from `x / u`.
fn step(x: Fraction, u: Fraction, n: impl Fn(Fraction) -> Option<i128>) -> Result<Fraction, Error> {
    let num = n(ratio(x, u)?).ok_or(Error::TooLarge)?;
    mul(Fraction { num, den: 1 }, u)
}

/// The next multiple of `u` below.
pub fn round_down(x: Fraction, u: Fraction) -> Result<Fraction, Error> {
    step(x, u, |q| Some(q.num.div_euclid(q.den)))
}

/// The next multiple of `u` above.
pub fn round_up(x: Fraction, u: Fraction) -> Result<Fraction, Error> {
    step(x, u, |q| q.num.div_euclid(q.den).checked_add(i128::from(q.num.rem_euclid(q.den) != 0)))
}

/// The nearest multiple of `u`, halves away from zero.
pub fn round(x: Fraction, u: Fraction) -> Result<Fraction, Error> {
    let nearest = |q: Fraction| {
        let rest = q.num.rem_euclid(q.den);
        q.num.div_euclid(q.den).checked_add(i128::from(rest >= q.den - rest))
    };
    if x.num >= 0 {
        step(x, u, nearest)
    } else {
        step(x, u, |q| nearest(Fraction { num: q.num.checked_neg()?, den: q.den })?.checked_neg())
    }
}

/// A day, a year or a number of months that dates are computed with: about 2.7 billion years around 1970.
fn day_in_range(n: Int) -> Result<Int, Error> {
    if (-1_000_000_000_000..=1_000_000_000_000).contains(&n) { Ok(n) } else { Err(Error::TooLarge) }
}

/// Year, month and day of a day (H. Hinnant, "chrono-Compatible Low-Level Date Algorithms").
fn civil(n: Int) -> Result<(Int, Int, Int), Error> {
    let z = day_in_range(n)? + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    Ok((yoe + era * 400 + Int::from(m <= 2), m, doy - (153 * mp + 2) / 5 + 1))
}

pub fn year(n: Int) -> Result<Int, Error> {
    Ok(civil(n)?.0)
}

pub fn quarter(n: Int) -> Result<Int, Error> {
    Ok((civil(n)?.1 - 1) / 3 + 1)
}

pub fn month(n: Int) -> Result<Int, Error> {
    Ok(civil(n)?.1)
}

/// The day of the month.
pub fn day(n: Int) -> Result<Int, Error> {
    Ok(civil(n)?.2)
}

/// 1 Monday … 7 Sunday.
pub fn weekday(n: Int) -> Result<Int, Error> {
    Ok((day_in_range(n)? + 3).rem_euclid(7) + 1)
}

/// The day of a date, counting on past the end of a month or year.
pub fn date(y: Int, m: Int, d: Int) -> Result<Int, Error> {
    let (y, m, d) = (day_in_range(y)?, day_in_range(m)?, day_in_range(d)?);
    let (y, m) = (y + (m - 1).div_euclid(12), (m - 1).rem_euclid(12) + 1);
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5;
    let first = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    day_in_range(first + d - 1)
}

/// The last day of a month.
pub fn last_day(y: Int, m: Int) -> Result<Int, Error> {
    Ok(date(y, add(m, 1)?, 1)? - 1)
}

/// So many months later: the same day of the month, or the last where the month is shorter.
pub fn add_months(n: Int, months: Int) -> Result<Int, Error> {
    let (y, m, d) = civil(n)?;
    let m = add(m, months)?;
    Ok(std::cmp::min(date(y, m, d)?, last_day(y, m)?))
}

pub fn add_years(n: Int, years: Int) -> Result<Int, Error> {
    add_months(n, mul(years, 12)?)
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
pub fn try_sum<T: Copy, N: Number>(
    rows: impl Iterator<Item = T>,
    keep: impl Fn(T) -> Result<bool, Error>,
    value: impl Fn(T) -> Result<N, Error>,
) -> Result<N, Error> {
    let mut sum = N::ZERO;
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
