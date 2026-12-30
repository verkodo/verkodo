// SPDX-License-Identifier: AGPL-3.0-or-later
//! The same rules as Lean, twice: `rust.<rule>` says what the Rust computes, errors and early ends included, and a
//! theorem `rust.<rule>_is` says that this is what the norm says. Each kind of expression has one lemma (`rt.lean`);
//! the proof of a rule puts them together as the rule puts together its expressions.

use std::collections::BTreeSet;

use verkodo_core::Analysis;
use verkodo_core::types::Ty;
use verkodo_lean::{dotted, ident, local};
use verkodo_syntax::ast::BinOp;

use crate::Width;
use crate::ir::{Arith, Ex, Kind, Part, Program, Rows, Rule, is_fraction, short, values};

const RT: &str = include_str!("rt.lean");

/// What the rules stand on, for numbers of this width.
pub fn prelude(width: Width) -> String {
    RT.replace("BITS", if width == Width::I64 { "63" } else { "127" })
}

/// The rules a rule uses, and those they use.
pub fn reachable(program: &Program, from: impl IntoIterator<Item = usize>) -> BTreeSet<usize> {
    let mut found = BTreeSet::new();
    let mut open: Vec<usize> = from.into_iter().collect();
    while let Some(s) = open.pop() {
        if found.insert(s)
            && let Some(r) = program.rule(s)
        {
            open.extend(used(&r.body));
        }
    }
    found
}

fn used(e: &Ex) -> BTreeSet<usize> {
    let mut found = BTreeSet::new();
    e.visit(&mut |e| {
        if let Kind::Rule(s) | Kind::Constant(s) | Kind::Apply(s, _) = &e.kind {
            found.insert(*s);
        }
    });
    found
}

/// The name of the theorem about a rule.
pub fn theorem(a: &Analysis, rule: usize) -> String {
    let id = &a.symbols[rule].id;
    let (norm, name) = id.rsplit_once('.').unwrap_or_default();
    format!("{}.rust.{name}_is", dotted(norm))
}

/// A rule as the Rust computes it, and the proof that it is the norm's.
pub fn rule(a: &Analysis, program: &Program, r: &Rule) -> String {
    let p = Printer { a, program };
    let id = &a.symbols[r.sym].id;
    let (norm, name) = id.rsplit_once('.').unwrap_or_default();
    let (norm, spec) = (dotted(norm), dotted(id));
    let (binder, arg) = if r.constant { (String::new(), "") } else { (format!(" (i : {norm}.Inputs)"), " i") };
    let ty = p.ty(r.body.ty);
    let calls: String =
        used(&r.body).iter().filter(|&&s| !p.fails(s)).map(|&s| format!("{}, ", theorem(a, s))).collect();
    let same = format!("first | with_reducible rfl | simp only [{}]", calls.trim_end_matches(", "));
    let shape = p.pure(&r.body, false);
    // The norm's own order of conditions may differ: what is looked up comes first in the Rust.
    let norm_is = format!(
        "by\n    unfold {spec}\n    first\n    | with_reducible rfl\n    | (simp only [List.any_filter, List.all_filter, List.filter_filter, Bool.not_and, Bool.not_not, Bool.true_and, Bool.and_true,\n        Bool.and_assoc, Bool.and_comm, Bool.and_left_comm, Bool.or_assoc, Bool.or_comm, Bool.or_left_comm]; done)\n    | (split <;> simp_all)"
    );
    let rust = format!("{norm}.rust.{}", ident(name));
    let thm = theorem(a, r.sym);
    if r.body.fallible {
        format!(
            "/-- The Rust of `{id}`. -/\ndef {rust}{binder} : Option {ty} :=\n  {}\n\ntheorem {thm}{binder} : verkodo.rust.Is ({rust}{arg}) ({spec}{arg}) := by\n  have shape : {shape} = {spec}{arg} := {norm_is}\n  rw [← shape]\n  exact {}\n",
            p.option(&r.body),
            p.proof(&r.body, &same)
        )
    } else {
        format!(
            "/-- The Rust of `{id}`. -/\ndef {rust}{binder} : {ty} :=\n  {}\n\ntheorem {thm}{binder} : {rust}{arg} = {spec}{arg} := by\n  have shape : {shape} = {spec}{arg} := {norm_is}\n  rw [← shape]\n  unfold {rust}\n  {same}\n",
            p.pure(&r.body, true)
        )
    }
}

/// Whether a list is written `[a, b]`.
fn plain(parts: &[Part]) -> bool {
    parts.iter().all(|p| p.over.is_none() && p.keep.is_none())
}

struct Printer<'a> {
    a: &'a Analysis,
    program: &'a Program,
}

impl Printer<'_> {
    fn fails(&self, rule: usize) -> bool {
        self.program.rule(rule).is_some_and(|r| r.body.fallible)
    }

    fn ty(&self, t: Ty) -> String {
        match t {
            Ty::Bool => "Bool".into(),
            Ty::Quantity(_) | Ty::Money | Ty::Decimal => "ℚ".into(),
            Ty::Enum(s) | Ty::Record(s) => dotted(&self.a.symbols[s].id),
            Ty::List(s) => format!("(List {})", self.ty(self.a.element(s))),
            _ => "ℤ".into(),
        }
    }

    /// A rule or constant: the Rust's or the norm's.
    fn called(&self, rule: usize, rust: bool) -> String {
        let id = &self.a.symbols[rule].id;
        let (norm, name) = id.rsplit_once('.').unwrap_or_default();
        if rust { format!("{}.rust.{}", dotted(norm), ident(name)) } else { dotted(id) }
    }

    fn compare(op: BinOp, x: &str, y: &str) -> String {
        match op {
            BinOp::Lt => format!("(decide ({x} < {y}))"),
            BinOp::Le => format!("(decide ({x} ≤ {y}))"),
            BinOp::Gt => format!("(decide ({x} > {y}))"),
            BinOp::Ge => format!("(decide ({x} ≥ {y}))"),
            BinOp::Ne => format!("({x} != {y})"),
            _ => format!("({x} == {y})"),
        }
    }

    fn arith(op: Arith, x: &str, y: &str) -> String {
        let sign = match op {
            Arith::Add => "+",
            Arith::Sub => "-",
            Arith::Mul => "*",
            Arith::Div | Arith::Ratio => "/",
            Arith::Mod => "%",
            Arith::RoundDown => return format!("(verkodo.round_down {x} {y})"),
            Arith::RoundUp => return format!("(verkodo.round_up {x} {y})"),
            Arith::Round => return format!("(verkodo.round {x} {y})"),
        };
        format!("({x} {sign} {y})")
    }

    /// A function on dates, as the export to Lean names it.
    fn date(name: &str) -> String {
        format!("verkodo.{}", if name == "day" { "dom" } else { name })
    }

    /// An operand of a computation with result `t`: a plain number times an amount becomes a fraction in Lean.
    fn cast(&self, x: &Ex, t: Ty, text: String) -> String {
        if !matches!(t, Ty::Quantity(_)) || matches!(x.ty, Ty::Quantity(_)) {
            return text;
        }
        if let Kind::Number(n) = x.kind
            && text.starts_with('(')
        {
            if n < 0 { format!("(-({} : ℚ))", n.unsigned_abs()) } else { format!("({n} : ℚ)") }
        } else {
            format!("(↑{text} : ℚ)")
        }
    }

    fn list(&self, r: &Rows, rust: bool) -> String {
        self.looked_up(self.pure(&r.list, rust), r, rust)
    }

    /// Those elements of `list` that are looked up.
    fn looked_up(&self, list: String, r: &Rows, rust: bool) -> String {
        let v = local(&r.var);
        if r.key.is_empty() {
            return list;
        }
        let equal: Vec<String> = r
            .key
            .iter()
            .map(|k| {
                let (field, value) = (format!("{v}.{}", ident(short(self.a, k.field))), self.pure(&k.value, rust));
                if k.turned { format!("({value} == {field})") } else { format!("({field} == {value})") }
            })
            .collect();
        let equal = equal.into_iter().reduce(|x, y| format!("({x} && {y})")).unwrap_or_default();
        format!("({list}.filter (fun {v} => {equal}))")
    }

    /// What the Rust makes of the elements it goes through – perhaps only the first for each key. If the list itself
    /// can fail, it is computed first.
    fn walk(&self, r: &Rows, of: impl Fn(String) -> String) -> String {
        let of = |list: String| {
            let list = self.looked_up(list, r, true);
            of(if r.distinct.is_empty() { list } else { format!("(verkodo.rust.distinct {} {list})", self.key(r)) })
        };
        if r.list.fallible {
            format!("({}.bind fun xs => {})", self.option(&r.list), of("xs".into()))
        } else {
            of(self.pure(&r.list, true))
        }
    }

    /// The step of a proof about what is computed first.
    fn first(&self, x: &Ex, same: &str) -> String {
        format!("refine verkodo.rust.Is.bind (a := {}) {} ?_; ", self.pure(x, false), self.proof(x, same))
    }

    /// The proof for that, from the proof for a list that is known.
    fn walk_is(&self, r: &Rows, same: &str, proof: String) -> String {
        if r.list.fallible { format!("(by {}exact {proof})", self.first(&r.list, same)) } else { proof }
    }

    fn key(&self, r: &Rows) -> String {
        let v = local(&r.var);
        let fields: Vec<String> = r.distinct.iter().map(|&f| format!("{v}.{}", ident(short(self.a, f)))).collect();
        format!("(fun {v} : {} => ({}))", dotted(&self.a.symbols[r.of].id), fields.join(", "))
    }

    /// The proof for an `any` or `all`, which says that once for each key is enough where that is what the Rust does.
    fn quantifier(&self, which: &str, r: &Rows, x: &Ex, same: &str) -> String {
        let (v, p) = (local(&r.var), self.proof(x, same));
        if r.distinct.is_empty() {
            return format!("(verkodo.rust.Is.{which} (by {same}) (fun {v} => {p}))");
        }
        format!(
            "(verkodo.rust.Is.{which}_distinct (key := {}) (by {same}) (fun {v} => {p}) (by intro x y h; (try simp only [Prod.mk.injEq] at h); simp only [h]))",
            self.key(r)
        )
    }

    fn filtered(&self, r: &Rows, keep: Option<&Ex>, rust: bool) -> String {
        let list = self.list(r, rust);
        match keep {
            Some(k) => format!("({list}.filter (fun {} => {}))", local(&r.var), self.pure(k, rust)),
            None => list,
        }
    }

    /// An expression without the checks: with the rules of the Rust (`rust`) if it cannot fail, or with those of the
    /// norm.
    fn pure(&self, e: &Ex, rust: bool) -> String {
        let p = |x: &Ex| self.pure(x, rust);
        match &e.kind {
            Kind::Var(v) => local(v),
            Kind::Input(i) => format!("i.{}", ident(short(self.a, *i))),
            Kind::Field(x, f) => format!("{}.{}", p(x), ident(short(self.a, *f))),
            Kind::Number(n) => {
                let t = if matches!(e.ty, Ty::Quantity(_)) { "ℚ" } else { "ℤ" };
                if *n < 0 { format!("(-({} : {t}))", n.unsigned_abs()) } else { format!("({n} : {t})") }
            }
            Kind::Fraction(_, text) => text.clone(),
            Kind::Cast(x) if matches!(x.ty, Ty::Quantity(_)) => p(x),
            Kind::Cast(x) => format!("(↑{} : ℚ)", p(x)),
            Kind::Date(name, args) => {
                format!("({} {})", Self::date(name), args.iter().map(p).collect::<Vec<_>>().join(" "))
            }
            Kind::Bool(b) => b.to_string(),
            Kind::Value(s) => dotted(&self.a.symbols[*s].id),
            Kind::Not(x) => format!("(!{})", p(x)),
            Kind::And(x, y) => format!("({} && {})", p(x), p(y)),
            Kind::Or(x, y) => format!("({} || {})", p(x), p(y)),
            Kind::If(c, x, y) => format!("(bif {} then {} else {})", p(c), p(x), p(y)),
            Kind::Compare(op, x, y) => Self::compare(*op, &p(x), &p(y)),
            Kind::Arith(op, x, y) => Self::arith(*op, &self.cast(x, e.ty, p(x)), &self.cast(y, e.ty, p(y))),
            Kind::Neg(x) => format!("(-{})", p(x)),
            Kind::Abs(x) => format!("|{}|", p(x)),
            Kind::Least(x, y) => format!("(min {} {})", p(x), p(y)),
            Kind::Greatest(x, y) => format!("(max {} {})", p(x), p(y)),
            Kind::Rule(s) => format!("({} i)", self.called(*s, rust)),
            Kind::Constant(s) => self.called(*s, rust),
            Kind::Apply(s, args) => {
                let given: Vec<String> =
                    args.iter().map(|(i, x)| format!("{} := {}", ident(short(self.a, *i)), p(x))).collect();
                format!("({} {{ {} }})", self.called(*s, rust), given.join(", "))
            }
            Kind::Match(s, arms, rest) => {
                let mut rows: Vec<String> =
                    arms.iter().map(|(v, x)| format!("| {} => {}", dotted(&self.a.symbols[*v].id), p(x))).collect();
                rows.extend(rest.as_ref().map(|x| format!("| _ => {}", p(x))));
                format!("(match {} with {})", p(s), rows.join(" "))
            }
            Kind::Any(r, x) => format!("({}.any (fun {} => {}))", self.list(r, rust), local(&r.var), p(x)),
            Kind::All(r, x) => format!("({}.all (fun {} => {}))", self.list(r, rust), local(&r.var), p(x)),
            Kind::Count(r, keep) => format!("({}.length : ℤ)", self.filtered(r, keep.as_deref(), rust)),
            Kind::Sum(r, keep, x) => {
                format!("({}.map (fun {} => {})).sum", self.filtered(r, keep.as_deref(), rust), local(&r.var), p(x))
            }
            Kind::Record(s, given) => self.record(*s, given.iter().map(|(f, x)| (*f, p(x)))),
            Kind::List(parts) if plain(parts) => {
                format!("[{}]", parts.iter().map(|x| p(&x.value)).collect::<Vec<_>>().join(", "))
            }
            Kind::List(parts) => {
                let parts: Vec<String> = parts.iter().map(|x| self.part(x, rust)).collect();
                format!("({})", parts.join(" ++ "))
            }
        }
    }

    fn record(&self, of: usize, given: impl Iterator<Item = (usize, String)>) -> String {
        let given: Vec<String> = given.map(|(f, x)| format!("{} := {x}", ident(short(self.a, f)))).collect();
        format!("({{ {} }} : {})", given.join(", "), dotted(&self.a.symbols[of].id))
    }

    /// A part of a list, as a list of its own.
    fn part(&self, part: &Part, rust: bool) -> String {
        let value = self.pure(&part.value, rust);
        match (&part.over, &part.keep) {
            (None, None) => format!("[{value}]"),
            (None, Some(k)) => format!("(bif {} then [{value}] else [])", self.pure(k, rust)),
            (Some(r), keep) => {
                format!("({}.map (fun {} => {value}))", self.filtered(r, keep.as_ref(), rust), local(&r.var))
            }
        }
    }

    fn fit(e: &Ex) -> &'static str {
        match e.ty {
            Ty::Quantity(_) => "verkodo.rust.fitsQ",
            t if is_fraction(t) => "verkodo.rust.fitsF",
            _ => "verkodo.rust.fits",
        }
    }

    /// What the Rust gives for an expression: its value or an error.
    fn option(&self, e: &Ex) -> String {
        if !e.fallible {
            return format!("(some {})", self.pure(e, true));
        }
        let o = |x: &Ex| self.option(x);
        let f = |name: &str| format!("verkodo.rust.{name}");
        match &e.kind {
            Kind::Not(x) => format!("({} (fun a => !a) {})", f("map"), o(x)),
            Kind::And(x, y) => format!("({} {} {})", f("and"), o(x), o(y)),
            Kind::Or(x, y) => format!("({} {} {})", f("or"), o(x), o(y)),
            Kind::If(c, x, y) => format!("({} {} {} {})", f("choose"), o(c), o(x), o(y)),
            Kind::Compare(..) | Kind::Least(..) | Kind::Greatest(..) => {
                let (fun, x, y) = self.fun2(e);
                format!("({} {fun} {} {})", f("map2"), o(x), o(y))
            }
            Kind::Arith(op, x, y) if op.divides() => {
                format!("({} {} {} {} {})", f("quotient"), Self::fit(e), self.fun2(e).0, o(x), o(y))
            }
            Kind::Cast(x) if matches!(x.ty, Ty::Quantity(_)) => o(x),
            Kind::Cast(x) => format!("({} (fun (a : ℤ) => (↑a : ℚ)) {})", f("map"), o(x)),
            Kind::Date(name, args) => {
                let args_: Vec<String> = args.iter().map(o).collect();
                format!(
                    "({} {} {} {})",
                    f(&format!("fit{}", args.len())),
                    Self::fit(e),
                    Self::date(name),
                    args_.join(" ")
                )
            }
            Kind::Arith(_, x, y) => format!("({} {} {} {} {})", f("fit2"), Self::fit(e), self.fun2(e).0, o(x), o(y)),
            Kind::Neg(x) => format!("({} {} (fun a => -a) {})", f("fit1"), Self::fit(e), o(x)),
            Kind::Abs(x) => format!("({} {} (fun a => |a|) {})", f("fit1"), Self::fit(e), o(x)),
            Kind::Rule(_) | Kind::Constant(_) => self.pure(e, true),
            Kind::Apply(s, args) => {
                // Inputs that can fail are computed first, in the order they are written.
                let (mut head, mut tail, mut given) = (String::new(), String::new(), Vec::new());
                for (n, (i, x)) in args.iter().enumerate() {
                    let value = if x.fallible {
                        head += &format!("({}).bind fun a{n} => ", o(x));
                        format!("a{n}")
                    } else {
                        self.pure(x, true)
                    };
                    given.push(format!("{} := {value}", ident(short(self.a, *i))));
                }
                let call = format!("{} {{ {} }}", self.called(*s, true), given.join(", "));
                let call = if self.fails(*s) { call } else { format!("some ({call})") };
                tail += ")";
                format!("({head}{call}{tail}")
            }
            Kind::Match(s, arms, rest) => {
                let mut rows: Vec<String> =
                    arms.iter().map(|(v, x)| format!("| {} => {}", dotted(&self.a.symbols[*v].id), o(x))).collect();
                rows.extend(rest.as_ref().map(|x| format!("| _ => {}", o(x))));
                format!("({}.bind fun a => match a with {})", o(s), rows.join(" "))
            }
            Kind::Any(r, x) => {
                self.walk(r, |list| format!("({} (fun {} => {}) {list})", f("any"), local(&r.var), o(x)))
            }
            Kind::All(r, x) => {
                self.walk(r, |list| format!("({} (fun {} => {}) {list})", f("all"), local(&r.var), o(x)))
            }
            Kind::Field(x, name) => {
                format!("({} (fun a => a.{}) {})", f("map"), ident(short(self.a, *name)), o(x))
            }
            Kind::Count(r, keep) => self.walk(r, |list| {
                let keep = keep.as_ref().map_or("some true".into(), |k| o(k));
                format!("({} (fun {} => {keep}) {list} 0)", f("countFrom"), local(&r.var))
            }),
            Kind::Sum(r, keep, x) => self.walk(r, |list| {
                let (v, keep) = (local(&r.var), keep.as_ref().map_or("some true".into(), |k| o(k)));
                format!("({} {} (fun {v} => {keep}) (fun {v} => {}) {list} 0)", f("sumFrom"), Self::fit(e), o(x))
            }),
            Kind::Record(s, given) => {
                // As for the inputs of a norm: what can fail comes first.
                let (mut head, mut fields) = (String::new(), Vec::new());
                for (n, (f, x)) in given.iter().enumerate() {
                    if x.fallible {
                        head += &format!("({}).bind fun a{n} => ", o(x));
                    }
                    fields.push((*f, if x.fallible { format!("a{n}") } else { self.pure(x, true) }));
                }
                format!("({head}some {})", self.record(*s, fields.into_iter()))
            }
            Kind::List(parts) if plain(parts) => parts.iter().rev().fold("(some [])".into(), |rest, x| {
                format!("({} (fun a l => a :: l) {} {rest})", f("map2"), o(&x.value))
            }),
            Kind::List(parts) => {
                let one = |x: &Part| match (&x.over, &x.keep) {
                    (None, None) => format!("({} (fun a => [a]) {})", f("map"), o(&x.value)),
                    (None, Some(k)) => {
                        format!("({} {} ({} (fun a => [a]) {}) (some []))", f("choose"), o(k), f("map"), o(&x.value))
                    }
                    (Some(r), keep) => self.walk(r, |list| {
                        let (v, keep) = (local(&r.var), keep.as_ref().map_or("some true".into(), o));
                        format!("({} (fun {v} => {keep}) (fun {v} => {}) {list})", f("collect"), o(&x.value))
                    }),
                };
                let all = parts.iter().map(one);
                all.reduce(|x, y| format!("({} (fun a b => a ++ b) {x} {y})", f("map2"))).unwrap_or_default()
            }
            _ => unreachable!("cannot fail"),
        }
    }

    /// A computation of two operands as a function, with its operands.
    fn fun2<'e>(&self, e: &'e Ex) -> (String, &'e Ex, &'e Ex) {
        let (x, y, body) = match &e.kind {
            Kind::Compare(op, x, y) => (x, y, Self::compare(*op, "a", "b")),
            Kind::Least(x, y) => (x, y, "min a b".into()),
            Kind::Greatest(x, y) => (x, y, "max a b".into()),
            Kind::Arith(op, x, y) => {
                let (a, b) = (self.cast(x, e.ty, "a".into()), self.cast(y, e.ty, "b".into()));
                (x, y, Self::arith(*op, &a, &b))
            }
            _ => unreachable!("of two operands"),
        };
        (format!("(fun (a : {}) (b : {}) => {body})", self.ty(x.ty), self.ty(y.ty)), x, y)
    }

    /// The proof that `option(e)` is `pure(e)` of the norm.
    fn proof(&self, e: &Ex, same: &str) -> String {
        if !e.fallible {
            return format!("(verkodo.rust.Is.pure (by {same}))");
        }
        let p = |x: &Ex| self.proof(x, same);
        let fits = format!("{}_is", Self::fit(e));
        let is = |name: &str| format!("verkodo.rust.Is.{name}");
        match &e.kind {
            Kind::Not(x) => format!("({} (f := fun a => !a) {})", is("map"), p(x)),
            Kind::And(x, y) => format!("({} {} {})", is("and"), p(x), p(y)),
            Kind::Or(x, y) => format!("({} {} {})", is("or"), p(x), p(y)),
            Kind::If(c, x, y) => format!("({} {} {} {})", is("choose"), p(c), p(x), p(y)),
            Kind::Compare(..) | Kind::Least(..) | Kind::Greatest(..) => {
                let (fun, x, y) = self.fun2(e);
                format!("({} (f := {fun}) {} {})", is("map2"), p(x), p(y))
            }
            Kind::Arith(op, x, y) if op.divides() => {
                format!("({} {fits} (f := {}) {} {})", is("quotient"), self.fun2(e).0, p(x), p(y))
            }
            Kind::Cast(x) if matches!(x.ty, Ty::Quantity(_)) => p(x),
            Kind::Cast(x) => format!("({} (f := fun (a : ℤ) => (↑a : ℚ)) {})", is("map"), p(x)),
            Kind::Date(name, args) => {
                let args_: Vec<String> = args.iter().map(p).collect();
                format!(
                    "({} {fits} (f := {}) {})",
                    is(&format!("fit{}", args.len())),
                    Self::date(name),
                    args_.join(" ")
                )
            }
            Kind::Arith(_, x, y) => {
                format!("({} {fits} (f := {}) {} {})", is("fit2"), self.fun2(e).0, p(x), p(y))
            }
            Kind::Neg(x) => format!("({} {fits} (f := fun a => -a) {})", is("fit1"), p(x)),
            Kind::Abs(x) => format!("({} {fits} (f := fun a => |a|) {})", is("fit1"), p(x)),
            Kind::Rule(s) => format!("({} i)", theorem(self.a, *s)),
            Kind::Constant(s) => theorem(self.a, *s),
            Kind::Apply(s, args) => {
                let binds: String = args.iter().filter(|(_, x)| x.fallible).map(|(_, x)| self.first(x, same)).collect();
                let last = if self.fails(*s) {
                    format!("(have h := {} _; {same}; exact h)", theorem(self.a, *s))
                } else {
                    format!("exact verkodo.rust.Is.pure ({} _)", theorem(self.a, *s))
                };
                let direct = if self.fails(*s) { format!("exact {} _", theorem(self.a, *s)) } else { last.clone() };
                // Inputs that are rules themselves are the norm's only after rewriting.
                format!("(by {binds}first | {direct} | (simp only [{}]; {direct}))", self.simp_calls(e))
            }
            Kind::Match(s, arms, rest) => {
                let Ty::Enum(en) = s.ty else { unreachable!("a table by an enumeration") };
                let cases: Vec<String> = values(self.a, en)
                    .into_iter()
                    .filter_map(|v| arms.iter().find(|(x, _)| *x == v).map(|(_, x)| x).or(rest.as_deref()))
                    .map(|x| format!("exact {}", p(x)))
                    .collect();
                let subject = self.pure(s, false);
                format!("(by {}generalize {subject} = t; cases t; {})", self.first(s, same), cases.join("; "))
            }
            Kind::Any(r, x) => self.walk_is(r, same, self.quantifier("any", r, x, same)),
            Kind::All(r, x) => self.walk_is(r, same, self.quantifier("all", r, x, same)),
            Kind::Field(x, name) => {
                let of = self.ty(x.ty);
                format!("({} (f := fun a : {of} => a.{}) {})", is("map"), ident(short(self.a, *name)), p(x))
            }
            Kind::Count(r, Some(k)) => {
                let known = format!("({} (by {same}) (fun {} => {}))", is("count"), local(&r.var), p(k));
                self.walk_is(r, same, known)
            }
            Kind::Count(r, None) => self.walk_is(r, same, format!("({} (by {same}))", is("count_all"))),
            Kind::Sum(r, Some(k), x) => {
                let v = local(&r.var);
                let known = format!("({} {fits} (by {same}) (fun {v} => {}) (fun {v} => {}))", is("sum"), p(k), p(x));
                self.walk_is(r, same, known)
            }
            Kind::Sum(r, None, x) => {
                let known = format!("({} {fits} (by {same}) (fun {} => {}))", is("sum_all"), local(&r.var), p(x));
                self.walk_is(r, same, known)
            }
            Kind::Record(_, given) => {
                let binds: String =
                    given.iter().filter(|(_, x)| x.fallible).map(|(_, x)| self.first(x, same)).collect();
                format!("(by {binds}exact verkodo.rust.Is.pure (by {same}))")
            }
            Kind::List(parts) if plain(parts) => {
                parts.iter().rev().fold("(verkodo.rust.Is.pure rfl)".into(), |rest, x| {
                    format!("({} (f := fun a l => a :: l) {} {rest})", is("map2"), p(&x.value))
                })
            }
            Kind::List(parts) => {
                let one = |x: &Part| match (&x.over, &x.keep) {
                    (None, None) => format!("({} (f := fun a => [a]) {})", is("map"), p(&x.value)),
                    (None, Some(k)) => format!(
                        "({} {} ({} (f := fun a => [a]) {}) (verkodo.rust.Is.pure rfl))",
                        is("choose"),
                        p(k),
                        is("map"),
                        p(&x.value)
                    ),
                    (Some(r), Some(k)) => {
                        let (v, value) = (local(&r.var), p(&x.value));
                        let known =
                            format!("({} (by {same}) (fun {v} => {}) (fun {v} => {value}))", is("collect"), p(k));
                        self.walk_is(r, same, known)
                    }
                    (Some(r), None) => {
                        let value = p(&x.value);
                        let known = format!("({} (by {same}) (fun {} => {value}))", is("collect_all"), local(&r.var));
                        self.walk_is(r, same, known)
                    }
                };
                let all = parts.iter().map(one);
                all.reduce(|x, y| format!("({} (f := fun a b => a ++ b) {x} {y})", is("map2"))).unwrap_or_default()
            }
            _ => unreachable!("cannot fail"),
        }
    }

    fn simp_calls(&self, e: &Ex) -> String {
        used(e).iter().filter(|&&s| !self.fails(s)).map(|&s| theorem(self.a, s)).collect::<Vec<_>>().join(", ")
    }
}
