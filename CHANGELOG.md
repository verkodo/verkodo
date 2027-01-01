<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
# Changelog

What changes from release to release, for those who use verkodo and those who build on its crates. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow [Semantic Versioning](https://semver.org) –
before 1.0, a minor version (0.7) may change the language, the crates and the API. Releases up to 0.6.1 are not listed
here; the commits between their tags say what changed.

## [Unreleased]

## [0.8.0] – 2027-01-01

Norms become Rust for other programs, with tests and a proof, and rules can say why they refuse.

### Added

- **Rust from norms**: `verkodo rust <files> -o rules.rs` writes the norms as one Rust file without dependencies, which
  looks things up in long lists by index and never computes with a number that does not fit. Next to it come tests with
  the values of verkodo's own evaluation, and `--prove` lets Lean check for every rule that what the Rust computes is what
  the norm says. Money, decimals and percentages are exact fractions there too, rounded only where the norm rounds, and
  a unit that only names things can hold UUIDs or hashes (`--key`). What is left out is named with the reason. What
  a written file holds of verkodo is under the MIT licence, so it can go into any program. See
  [Rust from norms](https://verkodo.dev/rust.html).
- **Rules that give records and lists**: `[reason.too_few where count(p in postings) < 2, …]`, `[p for p in postings where …]`
  and `posting(owner = …, amount = …)`, so that a check can say why it refuses. Lists may hold values of an enumeration and
  amounts of a unit now, not only records. In the evaluation, in Lean and in Rust alike. See
  [the language](https://verkodo.dev/language.html#enumerations-units-and-records).
- **For programs that build in the crates**: `verkodo-rust` is new; `verkodo-core` has `evaluate_values`, which takes values
  instead of text, `verkodo-lean` has `check` for a Lean file of one's own.

### Changed

- **A number with a decimal point is no `int`**, also in a computation: `n * 0.5` was taken for a whole number if `n` is
  one, so a rule could be an `int` and have a fraction as its value. It is a `decimal` now, and `int` for it an error.
- **For programs that build in the crates**: a `match` over `ExprKind` in `verkodo-syntax` needs the new `List`, one over
  `Ty` in `verkodo-core` the new `Nil`, the type of an empty list.
- The crates need the kit of kernoid 0.13.

### Fixed

- **A norm never computes with a wrong number because one is too large.** A number that did not fit was read as 0,
  rounding could give 0, and comparisons, dates and the way fractions are written could overflow – a wrong result in a
  release build, a panic otherwise. Comparing and writing now work at every size; everything else that does not fit is
  unknown, with the reason. Amounts of everyday size were not affected.
- **More names work in Lean**: a declaration, input or field called like a word that Lean or Mathlib reserves (`until`,
  `says`, `using` …) is now written so that Lean reads it as a name.
- **Fields of records are shown**: a site, a PDF and the hover in editors named only the record, so `owner.age >= owner.limit`
  read "Owner ≥ Owner". It is "Owner ▸ Age ≥ Owner ▸ Limit" now, each part a link. What was computed and proved was right.
- **Pages of a site no longer scroll sideways**: long names under "Builds on" and "Used in" are broken into lines, and so
  are addresses and names of Lean that are wider than a phone.
- **Only web addresses become links**: the `url` or `section` of a document that is not `https://…` or `http://…` is shown as
  text on pages, in a PDF and in the hover of editors. `check` warns about it as before, now also about an address with
  control characters in it, and no longer about `HTTPS://…`.
- **`(if c then 1 else 0.5)` works in Lean**: the whole number becomes a fraction like the other.

## [0.7.0] – 2026-12-28

The licences of everything others made come along with the program, the web editor and the extension, and falkOSS's own
code takes the place of more packages from outside.

### Added

- **The licences of what others made** are in all that verkodo gives out: `verkodo licenses` prints them, the web editor
  has them at `/licenses.txt` and links them in its settings, the extension for VS Code has them as `licenses.txt`, and a
  site by `verkodo render` that computes with verkodo's WebAssembly has them as `assets/licenses.txt`.

### Changed

- **The web editor is answered with an `ETag`** for all but its page, so a browser that has a file is told so (304); a
  file under `/assets/` that is not there is 404, no longer the page. Programs that build in `verkodo-web`: `wasm` returns
  `&'static [u8]` in place of `Vec<u8>`, and `licenses` is new.
- The crates need the kit of kernoid 0.12.

- **The command line reads its arguments with `kernoid-runtime`** instead of clap: the same commands, options, defaults
  and exit codes; help and error messages are worded and laid out differently. An argument that is not expected is
  counted in the error, not repeated.
- **The language server speaks its protocol with code of its own** instead of lsp-server. For editors nothing changes but:
  a message that is not valid JSON is answered with an error instead of ending the server, `exit` without `shutdown`
  ends it with exit code 1 (as the protocol asks), and `exit` no longer waits for a run of Lean. Programs that build in
  `verkodo-lsp`: `run` takes the crate's own `Connection`, made with `Connection::new(input, output)`.
- **The crate `verkodo-sdk` is now `verkodo-service`:** the same code under the name every falkOSS project uses for the
  layer of commands and queries. Programs that build it in change the dependency in `Cargo.toml` and `verkodo_sdk::` to
  `verkodo_service::`; nothing else changes – the command line, the language server and the API stay as they are.
- **Licences:** the documentation's text is under CC BY 4.0 and the API's description (`api/openapi.json`) under MIT, so
  that text can move and every client may generate code from it. The software stays under AGPL-3.0-or-later.
