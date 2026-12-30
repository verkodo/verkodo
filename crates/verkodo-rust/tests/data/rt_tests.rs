// SPDX-License-Identifier: AGPL-3.0-or-later
// Tests of what every written file brings along; compiled next to a written file (`written`) by `rust.rs`.
use crate::written::ledger_booking::{Account, Currency, Party, Posting};
use crate::written::rt::*;

fn posting(owner: Int, currency: Int, amount: Int) -> Posting {
    Posting { owner: Party(owner), account: Account(0), amount, currency: Currency(currency) }
}

/// Lists of every length around the one from which indexes are used, with keys that come back.
fn lists() -> impl Iterator<Item = List<Posting>> {
    (0..40).map(|n| (0..n).map(|x| posting(x * 7 % 5, x % 3, x)).collect())
}

fn key(p: &Posting) -> (Party, Currency) {
    (p.owner, p.currency)
}

#[test]
fn finds_what_a_filter_finds() {
    for list in lists() {
        for wanted in (0..6).flat_map(|o| (0..4).map(move |c| (Party(o), Currency(c)))) {
            let slow: Vec<&Posting> = list.iter().filter(|p| key(p) == wanted).collect();
            for all in [false, true] {
                INDEX_ALL.set(all);
                let found: Vec<&Posting> = list.having(|x| &x.by_owner_and_currency, key, wanted).collect();
                assert_eq!(found, slow);
            }
        }
    }
}

#[test]
fn takes_the_first_of_each_key() {
    for list in lists() {
        let mut slow: Vec<&Posting> = Vec::new();
        for p in list.iter() {
            if slow.iter().all(|q| key(q) != key(p)) {
                slow.push(p);
            }
        }
        for all in [false, true] {
            INDEX_ALL.set(all);
            assert_eq!(list.distinct(|x| &x.by_owner_and_currency, key).collect::<Vec<_>>(), slow);
        }
    }
}

#[test]
fn an_index_grows_with_its_list() {
    INDEX_ALL.set(true);
    let mut list: List<Posting> = List::new();
    for n in 0..50 {
        list.push(posting(n % 4, 0, n));
        let found = list.having(|x| &x.by_owner_and_currency, key, (Party(n % 4), Currency(0))).count();
        assert_eq!(found, n as usize / 4 + 1);
        assert_eq!(list.distinct(|x| &x.by_owner_and_currency, key).count(), (n as usize + 1).min(4));
    }
    let copy = list.clone();
    assert_eq!(copy, list);
    assert_eq!(copy.having(|x| &x.by_owner_and_currency, key, (Party(1), Currency(0))).count(), 13);
    assert_eq!(list.into_vec().len(), 50);
}

#[test]
fn numbers_never_wrap_around() {
    let (min, max) = (Int::MIN, Int::MAX);
    assert_eq!((add(max, 1), add(max, 0)), (Err(Error::TooLarge), Ok(max)));
    assert_eq!((sub(min, 1), sub(0, max)), (Err(Error::TooLarge), Ok(-max)));
    assert_eq!((mul(max, 2), mul(-3, 4)), (Err(Error::TooLarge), Ok(-12)));
    assert_eq!((neg(min), neg(max)), (Err(Error::TooLarge), Ok(-max)));
    assert_eq!((abs(min), abs(-5), abs(5)), (Err(Error::TooLarge), Ok(5), Ok(5)));
    assert_eq!((div(1, 0), rem(1, 0)), (Err(Error::DivisionByZero), Err(Error::DivisionByZero)));
    assert_eq!((div(min, -1), rem(min, -1)), (Err(Error::TooLarge), Ok(0)));
}

#[test]
fn division_leaves_no_negative_rest() {
    for a in -9..=9 {
        for b in (-4..=4).filter(|&b| b != 0) {
            let (q, r) = (div(a, b).unwrap(), rem(a, b).unwrap());
            assert!(a == q * b + r && 0 <= r && r < b.abs(), "{a} by {b}: {q}, {r}");
        }
    }
}

#[test]
fn goes_through_lists_as_far_as_needed() {
    let holds = |x: Int| if x == 9 { Err(Error::TooLarge) } else { Ok(x > 2) };
    assert_eq!(try_any([1, 3, 9].into_iter(), holds), Ok(true));
    assert_eq!(try_any([1, 9, 3].into_iter(), holds), Err(Error::TooLarge));
    assert_eq!(try_any([1, 2].into_iter(), holds), Ok(false));
    assert_eq!(try_all([3, 1, 9].into_iter(), holds), Ok(false));
    assert_eq!(try_all([3, 9, 1].into_iter(), holds), Err(Error::TooLarge));
    assert_eq!(try_all([3, 4].into_iter(), holds), Ok(true));
    assert_eq!(try_count([1, 3, 4].into_iter(), holds), Ok(2));
    assert_eq!(count([1, 3, 4].into_iter()), 3);
    assert_eq!(try_sum([1, 3, 4].into_iter(), holds, |x| Ok(x * 10)), Ok(70));
    assert_eq!(try_sum([Int::MAX, 3].into_iter(), holds, Ok), Err(Error::TooLarge));
}

fn f(num: i128, den: i128) -> Fraction {
    Fraction::new(num, den).unwrap()
}

#[test]
fn fractions_are_exact_and_in_lowest_terms() {
    for (a, b) in (-7..=7).flat_map(|a| (1..=6).map(move |b| (a, b))) {
        let x = f(a, b);
        assert_eq!((f(3 * a, 3 * b), f(-a, -b)), (x, x));
        for (c, d) in (-7..=7).flat_map(|c| (1..=6).map(move |d| (c, d))) {
            let y = f(c, d);
            assert_eq!(add(x, y), Ok(f(a * d + c * b, b * d)));
            assert_eq!(sub(x, y), Ok(f(a * d - c * b, b * d)));
            assert_eq!(mul(x, y), Ok(f(a * c, b * d)));
            assert_eq!(ratio(x, y), if c == 0 { Err(Error::DivisionByZero) } else { Ok(f(a * d, b * c)) });
            assert_eq!(x.cmp(&y), (a * d).cmp(&(c * b)));
        }
    }
}

#[test]
fn fractions_too_large_are_errors() {
    let (min, max) = (f(i128::MIN, 1), f(i128::MAX, 1));
    assert_eq!((add(max, f(1, 1)), sub(min, f(1, 1))), (Err(Error::TooLarge), Err(Error::TooLarge)));
    assert_eq!((neg(min), abs(min), abs(max)), (Err(Error::TooLarge), Err(Error::TooLarge), Ok(max)));
    assert_eq!(add(f(1, i128::MAX), f(1, i128::MAX - 1)), Err(Error::TooLarge));
    // The numerator does not fit, though the denominator does.
    assert_eq!(add(max, f(1, 2)), Err(Error::TooLarge));
    assert_eq!(add(f(1, 2), max), Err(Error::TooLarge));
    assert_eq!(mul(f(i128::MAX, 7), f(7, i128::MAX)), Ok(f(1, 1)));
    assert_eq!(Fraction::new(1, i128::MIN), Err(Error::TooLarge));
    assert_eq!(Fraction::new(1, 0), Err(Error::DivisionByZero));
    assert!(min < max && f(i128::MAX - 1, i128::MAX) < f(1, 1) && f(1, i128::MAX) > f(0, 1));
    assert!(f(i128::MAX - 2, i128::MAX - 1) < f(i128::MAX - 1, i128::MAX));
}

#[test]
fn rounds_as_the_law_does() {
    let cent = f(1, 100);
    let all = |num, den| [round_down, round_up, round].map(|r| r(f(num, den), cent).unwrap());
    assert_eq!(all(12_345, 1000), [f(1234, 100), f(1235, 100), f(1235, 100)]);
    assert_eq!(all(-12_345, 1000), [f(-1235, 100), f(-1234, 100), f(-1235, 100)]);
    assert_eq!(all(1, 300), [f(0, 1), f(1, 100), f(0, 1)]);
    assert_eq!(all(7, 1), [f(7, 1); 3]);
    // A step below zero, as Lean's definitions have it.
    assert_eq!([round_down, round_up, round].map(|r| r(f(3, 2), f(-1, 1)).unwrap()), [f(2, 1), f(1, 1), f(1, 1)]);
    assert_eq!(round(f(1, 1), f(0, 1)), Err(Error::DivisionByZero));
    assert_eq!(round(f(i128::MAX, 1), cent), Err(Error::TooLarge));
}

#[test]
fn money_in_cents() {
    assert_eq!(Money::cents(1250), Money(f(25, 2)));
    assert_eq!([0, 1, -99, 1250, i128::MIN].map(|n| Money::cents(n).as_cents()), [0, 1, -99, 1250, i128::MIN].map(Some));
    assert_eq!(Money(f(1, 3)).as_cents(), None);
    assert_eq!(Money(f(i128::MAX, 1)).as_cents(), None);
}

#[test]
fn dates_count_like_the_calendar() {
    // Every day from 1899 to 2101, by counting.
    let (mut n, mut of_week) = (date(1899, 1, 1).unwrap(), 7);
    for y in 1899..=2101 {
        for m in 1..=12 {
            let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
            let days = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][m as usize - 1];
            assert_eq!(last_day(y, m), Ok(n + days - 1));
            for d in 1..=days {
                assert_eq!((year(n), month(n), day(n), date(y, m, d)), (Ok(y), Ok(m), Ok(d), Ok(n)));
                assert_eq!((quarter(n), weekday(n)), (Ok((m + 2) / 3), Ok(of_week)));
                (n, of_week) = (n + 1, of_week % 7 + 1);
            }
        }
    }
    assert_eq!(date(1970, 1, 1), Ok(0));
    assert_eq!((date(2026, 13, 1), date(2026, 3, 0)), (date(2027, 1, 1), last_day(2026, 2)));
    let end_of_january = date(2028, 1, 31).unwrap();
    assert_eq!((add_months(end_of_january, 1), add_months(end_of_january, -2)), (date(2028, 2, 29), date(2027, 11, 30)));
    assert_eq!(add_years(date(2028, 2, 29).unwrap(), 1), date(2029, 2, 28));
    assert_eq!((year(Int::MAX), add_months(0, Int::MAX), date(Int::MIN, 1, 1)), (Err(Error::TooLarge), Err(Error::TooLarge), Err(Error::TooLarge)));
}
