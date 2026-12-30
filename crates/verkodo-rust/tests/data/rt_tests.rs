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
