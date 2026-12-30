---
title: Rust from norms
nav_order: 5
---

# Rust from norms

A program that has to follow a rule – who may merge, when a booking balances – can take the rule from a `.vk` file
instead of writing it a second time by hand:

```sh
verkodo rust booking.vk -o src/booking.rs --int i128          # the Rust, and src/booking_cases.rs with tests
verkodo rust booking.vk -o src/booking.rs --int i128 --check  # in CI: fails if the files are not up to date
verkodo rust booking.vk -o src/booking.rs --int i128 --prove  # Lean checks that the Rust says what the norm says
```

`--prove` needs Lean and Mathlib like `verkodo prove`; `--lean` names the project. `--no-cases` leaves the tests out. The
file needs no other crate and has no unsafe code; add `mod booking;` and use it:

```rust
use booking::{ledger_booking as ledger, rt};

let postings: rt::List<ledger::Posting> = lines.into();   // from a Vec, or List::new() and push
let rules = ledger::booking::Inputs { postings: &postings }.rules();
if rules.valid()? { /* … */ }
```

A module becomes a module, a norm one inside it with the struct `Inputs`; every rule is a function of `Rules`. A unit
becomes a type of its own (`Party(7)`), so that a party is never taken for an account.

A unit that only names things – the rules ask whether two are the same, nothing else – can hold the program's own keys:
`--key party=u128` for a UUID, `--key commit='[u8; 32]'` for a hash (also `u64`, and any length from 8 bytes). A unit the
rules compute with, order or write as a number is refused.

## What it does with large numbers and long lists

- `money`, `decimal` and percentages are exact fractions of two `i128`, as in the norm: nothing is rounded but where the
  rule says `round`, `round_down` or `round_up`. `Money::cents(1250)` is 12.50 euros, and `as_cents` gives the cents back,
  or nothing if there are parts of a cent.
- A rule whose value is a record or a list is computed once and gives a reference (`&List<Reason>`); `<rule>_owned` computes
  it anew and gives the value itself.
- Whole numbers are `i64`, or `i128` with `--int i128`. A rule that adds, multiplies or divides returns a `Result`: a
  number that does not fit, also on the way to a sum, is `Error::TooLarge` – never a wrong number. A rule that only
  compares, looks up and counts returns the value itself.
- `x.field == value` in the condition of `any`, `all`, `count` or `sum` becomes a lookup, also for several fields at once.
  The index is made when it is first needed, stays with the list and grows with `push`; short lists are just read. So
  write such conditions as directly as you can – `r.of == m.proposal.at` instead of a rule that says the same.
- A rule that several others need is computed once per `Rules`.

## What is checked, and what is not

1. **Lean** (`--prove`) checks a proof for every rule: if the model of the Rust gives a value, it is the norm's value, for
   all inputs. For a rule that cannot fail the two are always equal. What is proved about the norm therefore holds for
   what the model computes. The proof may stand only on Lean's usual three axioms; anything else counts as no proof.
2. **The tests** compare the compiled Rust with verkodo's evaluator, an implementation of its own. The cases are chosen so
   that small changes to a rule – a condition dropped, `<` for `<=`, another number – would be noticed; `verkodo rust` names
   those no case notices. Each case runs with indexes and without.

With `--key` the proof is still about numbers: as the rules only ask whether two keys are the same, it holds for all keys
that could be numbered – this last step is an argument, not checked by Lean.

The proof is about a model in Lean, not about the text of the Rust. That the two mean the same is not proved: both are
written from one form of the rule. Nor are the few functions in the module `rt` of the file – checked arithmetic, fractions, rounding,
dates, lists, indexes. Both are covered by tests only. And one trusts Lean, the Rust compiler, and that the norm itself says what is
meant.

A rule never gives a wrong number for one that is too large, but it may give an error where the norm has a value: `i64`
is finite, the numbers of a norm are not.

## What is left out

Everything a rule can say is written but fractions of a unit (`way / 2` for a `km`; `way / 1 km` is a number and fine).
Such a rule is left out with a warning that names the reason, and so are the rules that use it.

## The licence of a written file

verkodo itself is under the AGPL, the files it writes are not. What they hold of verkodo – the module `rt` and the frame
around the rules – is under the MIT licence, so they can go into any program, also one that is not open. The licence asks
that its notice, which stands in `rt`, comes along with the program, as for any library.

The rules are a translation of the `.vk` file and stay under its licence: those of
[sciaro](https://github.com/verkodo/sciaro), for example, under CC BY 4.0, which asks to name the source.
