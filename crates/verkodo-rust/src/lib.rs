// SPDX-License-Identifier: AGPL-3.0-or-later
//! Rust from the norms of verkodo. The norms are read into a small form of their own (`ir`); from it come the Rust
//! (`rust`), cases with the values verkodo's evaluator gives, to test the Rust with (`cases`), and Lean that says what
//! the Rust computes with the proof that this is what the norm says (`lean`).
//!
//! What the proof does not cover: that the Rust and the Lean written from the same form mean the same, and the few
//! functions every file brings along (`rt.rs`). The cases test both.
//!
//! This crate is under the AGPL, but what it writes is not: whatever of verkodo gets into a written file – `rt.rs`,
//! `rt.lean` and the frame around the rules, from the texts in these modules – is under the MIT licence there.

mod cases;
mod ir;
mod lean;
mod rust;

use std::io;
use std::path::Path;

use verkodo_core::{Analysis, Sources, SymKind};
use verkodo_syntax::Diagnostic;

/// How wide a whole number (`int`) is in Rust.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Width {
    I64,
    I128,
}

impl Width {
    pub fn name(self) -> &'static str {
        match self {
            Width::I64 => "i64",
            Width::I128 => "i128",
        }
    }

    pub fn parse(name: &str) -> Option<Width> {
        [Width::I64, Width::I128].into_iter().find(|w| w.name() == name)
    }

    fn holds(self, n: i128) -> bool {
        self == Width::I128 || i64::try_from(n).is_ok()
    }
}

/// What Rust holds for a unit that only names things, such as people or commits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    U64,
    U128,
    Bytes(usize),
}

impl Key {
    /// `u64`, `u128` or `[u8; 32]`, with at least 8 bytes.
    pub fn parse(name: &str) -> Option<Key> {
        match name.replace(' ', "").as_str() {
            "u64" => Some(Key::U64),
            "u128" => Some(Key::U128),
            bytes => {
                let n = bytes.strip_prefix("[u8;")?.strip_suffix(']')?.parse().ok()?;
                (8..=1024).contains(&n).then_some(Key::Bytes(n))
            }
        }
    }

    fn name(self) -> String {
        match self {
            Key::U64 => "u64".into(),
            Key::U128 => "u128".into(),
            Key::Bytes(n) => format!("[u8; {n}]"),
        }
    }

    /// The key a case has for a number, another one for each.
    fn literal(self, n: i64) -> String {
        match self {
            Key::U64 | Key::U128 => n.cast_unsigned().to_string(),
            Key::Bytes(len) => {
                let mut all = n.to_le_bytes().to_vec();
                all.resize(len, 0);
                format!("{all:?}")
            }
        }
    }
}

/// The Rust of the norms of some sources.
#[derive(Debug)]
pub struct Written {
    pub code: String,
    /// The tests, if cases were asked for.
    pub cases: Option<Cases>,
    /// The norms and rules left out, with the reason.
    pub diags: Vec<Diagnostic>,
    /// How many rules were written.
    pub rules: usize,
}

/// Cases with the values of the evaluator, as Rust tests.
#[derive(Debug)]
pub struct Cases {
    pub code: String,
    pub count: usize,
    /// Small changes to the rules – a condition dropped, a comparison moved by one – and how many of them the cases
    /// notice.
    pub changes: usize,
    pub noticed: usize,
    /// The changes no case notices, each with the rule it is in.
    pub unnoticed: Vec<String>,
}

/// How the Rust is wanted.
#[derive(Clone, Debug)]
pub struct Options {
    pub width: Width,
    /// Units that are keys: the unit's id, or its last part where that is clear, and the type.
    pub keys: Vec<(String, Key)>,
    /// The name of the file with the cases, next to the Rust; without it, no cases.
    pub cases: Option<String>,
}

/// Writes every norm of the sources that Rust can compute; an error if there is none.
pub fn write(ws: &Sources, a: &Analysis, options: &Options) -> Result<Written, String> {
    let program = ir::lower(ws, a);
    let mut diags = Vec::new();
    for (sym, why) in &program.left_out {
        let s = &a.symbols[*sym];
        diags.push(Diagnostic::warning(s.loc.file(), s.span, format!("`{}` is not written as Rust: {why}", s.id)));
    }
    if program.rules.is_empty() {
        let first = program.left_out.first().map(|(s, why)| format!(": `{}`: {why}", a.symbols[*s].id));
        return Err(format!("no norm that can be written as Rust{}", first.unwrap_or_default()));
    }
    for r in &program.rules {
        let mut wide = None;
        r.body.visit(&mut |e| {
            if let ir::Kind::Number(n) = e.kind
                && !options.width.holds(n)
            {
                wide = Some(n);
            }
        });
        if let Some(n) = wide {
            return Err(format!("`{}`: {n} does not fit into {}", a.symbols[r.sym].id, options.width.name()));
        }
    }
    let mut printer = rust::Printer::new(ws, a, &program, options.width);
    for (name, key) in &options.keys {
        let units: Vec<usize> = (0..a.symbols.len())
            .filter(|&s| a.symbols[s].kind == SymKind::Unit)
            .filter(|&s| a.symbols[s].id == *name || ir::short(a, s) == name)
            .collect();
        let [unit] = units[..] else {
            return Err(format!("{} units are called `{name}`", if units.is_empty() { "no" } else { "several" }));
        };
        if let Some((rule, why)) = ir::computed_with(&program, unit) {
            return Err(format!("`{name}` cannot be a key: `{}` {why}", a.symbols[rule].id));
        }
        printer.keys.insert(unit, *key);
    }
    let code = printer.file(options.cases.as_deref())?;
    let cases = options.cases.is_some().then(|| cases::write(ws, a, &program, &printer));
    Ok(Written { code, cases, diags, rules: program.rules.len() })
}

/// What Lean said about the Rust of the norms.
#[derive(Debug, Default)]
pub struct Proved {
    /// The rules Lean accepted the proof of.
    pub proved: Vec<usize>,
    /// The others, with what Lean said.
    pub failed: Vec<(usize, String)>,
}

/// What Lean may take for granted: its own three axioms, no `sorry`.
const AXIOMS: &[&str] = &["propext", "Classical.choice", "Quot.sound"];

/// Lets Lean check, in the Lean project `lean_dir`, that the Rust of every rule computes what the norm says.
pub fn prove(ws: &Sources, a: &Analysis, width: Width, lean_dir: &Path) -> io::Result<Proved> {
    let program = ir::lower(ws, a);
    let (generated, _) = verkodo_lean::export(ws, a);
    let mut out = Proved::default();
    for g in &generated {
        let own: Vec<usize> =
            program.rules.iter().filter(|r| a.symbols[r.sym].loc.file() == g.file).map(|r| r.sym).collect();
        if own.is_empty() {
            continue;
        }
        let needed = lean::reachable(&program, own.iter().copied());
        let mut code = format!("{}\n{}\n", g.code, lean::prelude(width));
        let mut places = Vec::new();
        for r in program.rules.iter().filter(|r| needed.contains(&r.sym)) {
            let start = code.matches('\n').count() + 1;
            code += &lean::rule(a, &program, r);
            places.push((r.sym, start..code.matches('\n').count() + 1));
            code += "\n";
        }
        for s in &own {
            code += &format!("#print axioms {}\n", lean::theorem(a, *s));
        }
        let (messages, said) = verkodo_lean::check(lean_dir, &format!("{}.rust", g.module), &code)?;
        let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
        for s in own {
            let place = places.iter().find(|(x, _)| *x == s).map(|(_, r)| r.clone()).unwrap_or_default();
            let error = messages.iter().find(|m| m.error && place.contains(&m.line)).map(|m| m.text.clone());
            let stands_on = axioms(&said, &lean::theorem(a, s));
            let error = error.or_else(|| match stands_on {
                None => Some(messages.iter().find(|m| m.error).map_or("Lean said nothing".into(), |m| m.text.clone())),
                Some(used) => {
                    let other = used.iter().find(|x| !AXIOMS.contains(&x.as_str()));
                    other.map(|x| format!("the proof stands on `{x}`"))
                }
            });
            match error {
                None => out.proved.push(s),
                Some(why) => out.failed.push((s, why)),
            }
        }
    }
    Ok(out)
}

/// What a theorem stands on, from what Lean says to `#print axioms`; none if it says nothing about it.
fn axioms(said: &str, theorem: &str) -> Option<Vec<String>> {
    let rest = said.split_once(&format!("'{theorem}' "))?.1;
    if rest.starts_with("does not depend on any axioms") {
        return Some(Vec::new());
    }
    let list = rest.strip_prefix("depends on axioms: [")?.split(']').next()?;
    Some(list.split(", ").map(str::to_string).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_a_theorem_stands_on() {
        let said = "'a.rust.x_is' depends on axioms: [propext, sorryAx] 'a.rust.y_is' does not depend on any axioms";
        assert_eq!(axioms(said, "a.rust.x_is"), Some(vec!["propext".into(), "sorryAx".into()]));
        assert_eq!(axioms(said, "a.rust.y_is"), Some(vec![]));
        assert_eq!(axioms(said, "a.rust.z_is"), None);
    }

    #[test]
    fn a_label_is_text_in_the_documentation() {
        let src = r#"module m original en
            norm n { label en "[N](b:c)" input x : int { label en "<b>x" } rule r : int = x { label en "`R`" } }"#;
        let ws = Sources::from_sources(vec![("m.vk".into(), src.into())]);
        let a = verkodo_core::analyze(&ws);
        let code = write(&ws, &a, &Options { width: Width::I64, keys: vec![], cases: None }).unwrap().code;
        assert!(code.contains(r"/// \[N\](b:c) (`m.n`)"), "{code}");
        assert!(!code.contains("/// <b>") && !code.contains("/// `R`"), "{code}");
    }
}
