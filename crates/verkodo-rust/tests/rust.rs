// SPDX-License-Identifier: AGPL-3.0-or-later
//! Writes Rust from norms, compiles it with rustc and runs the tests that come with it.

use std::path::{Path, PathBuf};
use std::process::Command;

use verkodo_core::{Analysis, Sources, analyze};
use verkodo_rust::{Key, Options, Width, Written, write};

fn read(sources: &[(&str, &str)]) -> (Sources, Analysis) {
    let ws = Sources::from_sources(sources.iter().map(|(n, s)| (n.to_string(), s.to_string())).collect());
    let a = analyze(&ws);
    assert!(ws.diags.is_empty() && a.diags.is_empty(), "{:?} {:?}", ws.diags, a.diags);
    (ws, a)
}

fn written(sources: &[(&str, &str)], width: Width) -> Written {
    let (ws, a) = read(sources);
    write(&ws, &a, &Options { width, keys: vec![], cases: Some("written_cases.rs".into()) }).unwrap()
}

fn run(command: &mut Command) -> (bool, String) {
    let out = command.output().unwrap();
    (out.status.success(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
}

/// Compiles the Rust with its cases, and `more` next to it, and runs all tests; no warning is allowed.
fn passes(name: &str, w: &Written, more: Option<&Path>) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    // Inside the written file, because the indexes are private to it.
    let more = more.map(|m| format!("#[cfg(test)]\n#[path = {m:?}]\nmod more;\n")).unwrap_or_default();
    let lib = "#![forbid(unsafe_code)]\n#![deny(warnings)]\npub mod written;\n";
    std::fs::write(dir.join("lib.rs"), lib).unwrap();
    std::fs::write(dir.join("written.rs"), format!("{}{more}", w.code)).unwrap();
    std::fs::write(dir.join("written_cases.rs"), &w.cases.as_ref().unwrap().code).unwrap();
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let compile = ["--edition", "2024", "--test", "lib.rs", "-o", "tests"];
    let (ok, said) = run(Command::new(rustc).args(compile).current_dir(&dir));
    assert!(ok, "{said}");
    let (ok, said) = run(&mut Command::new(dir.join("tests")));
    assert!(ok, "{said}");
}

const MERGE: (&str, &str) = ("merge.vk", include_str!("data/merge.vk"));
const BOOKING: (&str, &str) = ("booking.vk", include_str!("data/booking.vk"));
const TYPES: (&str, &str) = ("types.vk", include_str!("data/types.vk"));
const REASONS: (&str, &str) = ("reasons.vk", include_str!("data/reasons.vk"));
const MONEY: (&str, &str) = ("money.vk", include_str!("data/money.vk"));
const USES: (&str, &str) = ("uses.vk", include_str!("data/uses.vk"));

#[test]
fn a_rule_about_a_log() {
    let w = written(&[MERGE], Width::I64);
    let cases = w.cases.as_ref().unwrap();
    // Three changes show only in a merge with everything right but one thing: the search does not find it, Lean does.
    assert_eq!(cases.changes - cases.noticed, 3, "{:?}", cases.unnoticed);
    passes("merge", &w, None);
}

#[test]
fn sums_and_what_every_file_brings_along() {
    let more = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/rt_tests.rs");
    for width in [Width::I64, Width::I128] {
        let w = written(&[BOOKING], width);
        let cases = w.cases.as_ref().unwrap();
        assert_eq!(cases.noticed, cases.changes, "{:?}", cases.unnoticed);
        // What is verkodo's is marked, and nothing is said about the licence of the rules.
        let (rules, rt) = w.code.split_once("// SPDX-SnippetBegin\npub mod rt {").unwrap();
        assert!(!rules.contains("SPDX-") && !cases.code.contains("SPDX-"));
        assert!(
            rt.contains(concat!("SPDX-License", "-Identifier: MIT\n")) && rt.contains("Permission is hereby granted"),
            "{rt}"
        );
        assert!(rt.ends_with("}\n// SPDX-SnippetEnd\n"));
        assert!(!w.code.contains("AGPL"));
        // Each party and currency is added up once.
        assert!(w.code.contains(".distinct(|x| &x.by_owner_and_currency"), "{}", w.code);
        passes(&format!("booking-{}", width.name()), &w, Some(&more));
    }
}

#[test]
fn every_kind_of_expression_and_two_modules() {
    let w = written(&[TYPES, USES], Width::I64);
    passes("types", &w, None);
}

#[test]
fn fractions_money_rounding_and_dates() {
    for width in [Width::I64, Width::I128] {
        let w = written(&[MONEY], width);
        assert!(w.diags.is_empty(), "{:?}", w.diags);
        passes(&format!("money-{}", width.name()), &w, None);
    }
}

#[test]
fn records_and_lists_as_values() {
    for width in [Width::I64, Width::I128] {
        let w = written(&[REASONS], width);
        assert!(w.diags.is_empty(), "{:?}", w.diags);
        let cases = w.cases.as_ref().unwrap();
        assert_eq!(cases.noticed, cases.changes, "{:?}", cases.unnoticed);
        passes(&format!("reasons-{}", width.name()), &w, None);
    }
    let taken = "module m original en\n unit km { label en \"km\" }\n norm n { label en \"n\" input w : list km { label en \"w\" }
        rule a : list km { label en \"a\" default w } rule a_owned : int { label en \"b\" default 1 } }";
    let (ws, a) = read(&[("m.vk", taken)]);
    let why = write(&ws, &a, &Options { width: Width::I64, keys: vec![], cases: None }).unwrap_err();
    assert_eq!(why, "`m.n.a_owned` has a name that is needed for the value of `m.n.a`");
}

#[test]
fn units_that_only_name_things() {
    let (ws, a) = read(&[MERGE]);
    let keys = |k: &[(&str, &str)]| k.iter().map(|(n, t)| (n.to_string(), Key::parse(t).unwrap())).collect();
    let all = keys(&[("person", "u128"), ("forge.merge.key", "[u8; 32]"), ("commit", "[u8;32]")]);
    let w = write(&ws, &a, &Options { width: Width::I64, keys: all, cases: Some("written_cases.rs".into()) }).unwrap();
    assert!(w.code.contains("pub struct Commit(pub [u8; 32]);"), "{}", w.code);
    passes("keys", &w, None);

    // In the records and lists a rule gives, too.
    let (ws, a) = read(&[BOOKING]);
    let all = keys(&[("party", "u128"), ("currency", "[u8; 8]"), ("account", "u64")]);
    let w = write(&ws, &a, &Options { width: Width::I64, keys: all, cases: Some("written_cases.rs".into()) }).unwrap();
    passes("booking-keys", &w, None);

    let (ws, a) = read(&[TYPES]);
    let of = |name: &str| write(&ws, &a, &Options { width: Width::I64, keys: keys(&[(name, "u64")]), cases: None });
    assert_eq!(of("km").unwrap_err(), "`km` cannot be a key: `test.types.self.longest` writes one as a number");
    assert_eq!(of("mile").unwrap_err(), "no units are called `mile`");
    assert_eq!(["u8", "[u8; 4]", "String", "[u8; x]"].map(Key::parse), [None; 4]);
}

#[test]
fn the_same_sources_give_the_same_files() {
    let (one, two) = (written(&[BOOKING], Width::I64), written(&[BOOKING], Width::I64));
    assert_eq!(one.code, two.code);
    assert_eq!(one.cases.unwrap().code, two.cases.unwrap().code);
}

#[test]
fn says_what_it_leaves_out_and_why() {
    let norm = "module m original en
        norm whole { label en \"w\" input n : int { label en \"n\" } rule twice : int { label en \"t\" default n * 2 } }
        unit km { label en \"km\" }
        norm part { label en \"p\" input m : km { label en \"m\" } rule half : km { label en \"h\" default m / 2 } }
        norm user { label en \"u\" input n : int { label en \"n\" }
          rule big : bool { label en \"b\" default part.half(m = 3 km) > 1 km }
          rule small : bool { label en \"s\" default n < 1 } }";
    let (ws, a) = read(&[("m.vk", norm)]);
    let w = write(&ws, &a, &Options { width: Width::I64, keys: vec![], cases: None }).unwrap();
    assert_eq!(w.rules, 2);
    let said: Vec<&str> = w.diags.iter().map(|d| d.message.as_str()).collect();
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(
        said[0].starts_with("`m.part.half` is not written as Rust: it divides or rounds an amount of a unit"),
        "{said:?}"
    );
    assert!(said[1].contains("it uses `half`"), "{said:?}");
}

#[test]
fn a_number_too_wide_is_an_error() {
    let norm = "module m original en
        norm n { label en \"n\" input x : int { label en \"x\" }
          rule r : bool { label en \"r\" default x < 9_223_372_036_854_775_808 } }";
    let (ws, a) = read(&[("m.vk", norm)]);
    let with = |width| write(&ws, &a, &Options { width, keys: vec![], cases: None });
    assert_eq!(with(Width::I64).unwrap_err(), "`m.n.r`: 9223372036854775808 does not fit into i64");
    assert!(with(Width::I128).is_ok());
}
