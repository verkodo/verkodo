// SPDX-License-Identifier: AGPL-3.0-or-later
//! Evaluates the rules of a norm for given inputs, exactly – numbers and amounts are fractions, as in Lean – and
//! records how: for each rule its default, every exception tried and which one decided. What a debugger shows.

use std::collections::HashMap;
use std::fmt;

use std::collections::BTreeMap;

use verkodo_syntax::ast::{
    Aggregate, BinOp, Element, Expr, ExprKind, Item, MemberKind, Name, Path, RowKey, Table, UnOp,
};

use crate::analysis::{Analysis, DATE_PARTS, Loc, ROUNDING, SymKind, Target};
use crate::date::{self, day_number, from_day_number};
use crate::sources::Sources;
use crate::types::Ty;

/// An exact fraction `num / den`, `den > 0`, in lowest terms, neither of them `i128::MIN`. What does not fit is no
/// fraction (`None`), never a wrong one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rat {
    num: i128,
    den: i128,
}

fn gcd(a: i128, b: i128) -> i128 {
    if b == 0 { a.abs() } else { gcd(b, a % b) }
}

impl Rat {
    pub fn new(num: i128, den: i128) -> Option<Rat> {
        // `i128::MIN` has no counterpart above zero.
        if den == 0 || num == i128::MIN || den == i128::MIN {
            return None;
        }
        let g = gcd(num, den).max(1);
        let s = if den < 0 { -1 } else { 1 };
        Some(Rat { num: s * num / g, den: s * den / g })
    }

    pub fn int(n: i128) -> Rat {
        Rat { num: n, den: 1 }
    }

    /// The numerator, in lowest terms; it carries the sign.
    pub fn num(self) -> i128 {
        self.num
    }

    /// The denominator, in lowest terms and above zero.
    pub fn den(self) -> i128 {
        self.den
    }

    /// `12_345.67` (underscores allowed) exactly; `None` if it is not a number (see `is_number`) or too large.
    pub fn parse(s: &str) -> Option<Rat> {
        let s = s.replace('_', "");
        let (sign, s) = s.strip_prefix('-').map(|r| (-1, r)).unwrap_or((1, s.as_str()));
        let (int, frac) = s.split_once('.').unwrap_or((s, ""));
        if int.is_empty() && frac.is_empty() || !int.chars().chain(frac.chars()).all(|c| c.is_ascii_digit()) {
            return None;
        }
        let frac = frac.trim_end_matches('0');
        let den = 10i128.checked_pow(u32::try_from(frac.len()).ok()?)?;
        // The zero in front: `.0` has no other digit left.
        let num = format!("0{int}{frac}").parse::<i128>().ok()?;
        Rat::new(sign * num, den)
    }

    /// Whether a text is written as a number – one that `parse` does not read is too large.
    fn is_number(s: &str) -> bool {
        let s = s.strip_prefix('-').unwrap_or(s);
        s.contains(|c: char| c.is_ascii_digit())
            && s.chars().all(|c| c.is_ascii_digit() || matches!(c, '_' | '.'))
            && s.matches('.').count() <= 1
    }

    fn add(self, o: Rat) -> Option<Rat> {
        Rat::new(self.num.checked_mul(o.den)?.checked_add(o.num.checked_mul(self.den)?)?, self.den.checked_mul(o.den)?)
    }
    fn sub(self, o: Rat) -> Option<Rat> {
        self.add(Rat { num: -o.num, den: o.den })
    }
    fn mul(self, o: Rat) -> Option<Rat> {
        Rat::new(self.num.checked_mul(o.num)?, self.den.checked_mul(o.den)?)
    }
    fn div(self, o: Rat) -> Option<Rat> {
        Rat::new(self.num.checked_mul(o.den)?, self.den.checked_mul(o.num)?)
    }
    fn floor(self) -> i128 {
        self.num.div_euclid(self.den)
    }
    fn ceil(self) -> i128 {
        -(-self.num).div_euclid(self.den)
    }
    /// The whole number, if it is one and fits.
    fn whole(self) -> Option<i64> {
        if self.den == 1 { i64::try_from(self.num).ok() } else { None }
    }
}

impl Ord for Rat {
    /// Exactly and without a product that may not fit: by the whole parts, then by what is left of each, turned over
    /// (`a/b < c/d` as `d/c < b/a`) – Euclid's algorithm on both at once.
    fn cmp(&self, o: &Rat) -> std::cmp::Ordering {
        use std::cmp::Ordering::*;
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

impl PartialOrd for Rat {
    fn partial_cmp(&self, o: &Rat) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

/// The value of a literal – a number, percentage, amount or date (its day number) – if the expression is one.
pub fn literal(e: &Expr) -> Option<Rat> {
    match &e.kind {
        ExprKind::Number(n) | ExprKind::Money(n, _) => Rat::parse(n),
        ExprKind::Percent(n) => Rat::parse(n)?.div(Rat::int(100)),
        ExprKind::Date(d) => day_number(d).map(|n| Rat::int(n.into())),
        ExprKind::Paren(x) => literal(x),
        ExprKind::Unary(UnOp::Neg, x) => Rat::int(0).sub(literal(x)?),
        _ => None,
    }
}

impl fmt::Display for Rat {
    /// Exactly where the fraction is a decimal; otherwise rounded to six places, marked with `≈`.
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let mut d = self.den;
        while d % 2 == 0 {
            d /= 2;
        }
        while d % 5 == 0 {
            d /= 5;
        }
        let exact = d == 1;
        let den = self.den.unsigned_abs();
        let (mut int, mut rest) = (self.num.unsigned_abs() / den, self.num.unsigned_abs() % den);
        // Digit by digit, as written division does. `rest * 10` may not fit, ten times `rest` one by one does: both are
        // below 2^127.
        let mut digits: Vec<u8> = Vec::new();
        while rest != 0 && (exact || digits.len() < 6) {
            let (mut digit, mut left) = (0, 0);
            for _ in 0..10 {
                left += rest;
                if left >= den {
                    left -= den;
                    digit += 1;
                }
            }
            digits.push(digit);
            rest = left;
        }
        if rest >= den - rest {
            // Rounded up: nines become zeros, the digit before them one more.
            let nines = digits.iter().rev().take_while(|&&d| d == 9).count();
            let keep = digits.len() - nines;
            digits[keep..].fill(0);
            match digits[..keep].last_mut() {
                Some(d) => *d += 1,
                None => int += 1,
            }
        }
        let approx = if exact { "" } else { "≈ " };
        let sign = if self.num < 0 && (int != 0 || digits.iter().any(|&d| d != 0)) { "-" } else { "" };
        write!(f, "{approx}{sign}{int}")?;
        if !digits.is_empty() {
            f.write_str(".")?;
        }
        digits.iter().try_for_each(|d| write!(f, "{d}"))
    }
}

/// A value of the legal profile.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    Num(Rat),
    /// A day number.
    Date(i64),
    /// A value of an enumeration: its symbol.
    Enum(usize),
    /// A record: its fields by name.
    Record(BTreeMap<String, Value>),
    List(Vec<Value>),
    /// Not known: an input left open, or what cannot be computed (a division by zero, a number too large) – with
    /// why.
    Unknown(String),
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Value::Bool(b) => write!(f, "{b}"),
            Value::Num(r) => write!(f, "{r}"),
            Value::Date(d) => write!(f, "{}", from_day_number(*d)),
            Value::Enum(s) => write!(f, "#{s}"),
            Value::Record(fields) => {
                let parts: Vec<String> = fields.iter().map(|(k, v)| format!("{k}: {v}")).collect();
                write!(f, "{{{}}}", parts.join(", "))
            }
            Value::List(xs) => {
                let parts: Vec<String> = xs.iter().map(|v| v.to_string()).collect();
                write!(f, "[{}]", parts.join(", "))
            }
            Value::Unknown(why) => write!(f, "? ({why})"),
        }
    }
}

impl Value {
    /// As a person reads it: values of enumerations by name.
    pub fn show(&self, a: &Analysis) -> String {
        match self {
            Value::Enum(s) => a.symbols[*s].id.rsplit('.').next().unwrap_or_default().to_string(),
            Value::Record(fields) => {
                let parts: Vec<String> = fields.iter().map(|(k, v)| format!("{k}: {}", v.show(a))).collect();
                format!("{{{}}}", parts.join(", "))
            }
            Value::List(xs) => format!("[{}]", xs.iter().map(|v| v.show(a)).collect::<Vec<_>>().join(", ")),
            other => other.to_string(),
        }
    }
}

/// How a rule came to its value.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    /// The member (input, constant, rule).
    pub sym: usize,
    pub value: Value,
    /// For a rule: its default and each exception tried, in order – (condition's value, whether it decided).
    pub default: Option<Value>,
    pub exceptions: Vec<(Value, bool)>,
}

/// Every member of a norm with its value, inputs first, then constants and rules in the order they are written.
pub fn evaluate(ws: &Sources, a: &Analysis, norm: usize, inputs: &HashMap<String, String>) -> Vec<Step> {
    steps(Eval::new(ws, a, Some(inputs), HashMap::new()), norm)
}

/// Like [`evaluate`], for inputs that are values already, by symbol.
pub fn evaluate_values(ws: &Sources, a: &Analysis, norm: usize, inputs: HashMap<usize, Value>) -> Vec<Step> {
    steps(Eval::new(ws, a, None, inputs), norm)
}

fn steps(mut ev: Eval, norm: usize) -> Vec<Step> {
    let a = ev.a;
    let members: Vec<usize> = (0..a.symbols.len()).filter(|&m| a.parent(m) == Some(norm)).collect();
    let mut steps: Vec<Step> = members
        .iter()
        .map(|&m| {
            let value = ev.member(m);
            let (default, exceptions) = ev.trace.get(&m).cloned().unwrap_or_default();
            Step { sym: m, value, default, exceptions }
        })
        .collect();
    let order = |s: &Step| match a.symbols[s.sym].kind {
        SymKind::Input | SymKind::Judgement => 0,
        SymKind::Constant => 1,
        _ => 2,
    };
    steps.sort_by_key(|s| (order(s), a.symbols[s.sym].span.start));
    steps
}

/// The value of one rule for given inputs, where the values of others are known already.
pub fn evaluate_rule(
    ws: &Sources,
    a: &Analysis,
    rule: usize,
    inputs: HashMap<usize, Value>,
    known: HashMap<usize, Value>,
) -> Value {
    let mut eval = Eval::new(ws, a, None, inputs);
    eval.memo = known;
    eval.member(rule)
}

/// Reads an input of a built-in type as typed in: `true`/`false` (also `ja`/`nein`), a number (`40000.99`, also
/// `40.000,99`), a date.
pub fn parse_input(ty: &str, text: &str) -> Value {
    let t = text.trim();
    if t.is_empty() {
        return Value::Unknown("not given".into());
    }
    match ty {
        "bool" => match t {
            "true" | "ja" | "wahr" | "yes" | "1" => Value::Bool(true),
            "false" | "nein" | "falsch" | "no" | "0" => Value::Bool(false),
            _ => Value::Unknown(format!("`{t}` is not true or false")),
        },
        "date" => day_number(t).map(Value::Date).unwrap_or_else(|| Value::Unknown(format!("`{t}` is not a date"))),
        _ => {
            let plain = t.trim_end_matches(['€', ' ', '%']);
            let plain = plain.split_once(' ').map(|(n, _)| n).unwrap_or(plain).trim_end_matches("EUR").trim();
            // A German number: dots group thousands, the comma is the decimal point.
            let normal = if plain.contains(',') { plain.replace('.', "").replace(',', ".") } else { plain.to_string() };
            let percent = t.ends_with('%');
            match Rat::parse(&normal) {
                Some(r) if percent => r.div(Rat::int(100)).map(Value::Num).unwrap_or_else(|| unknown("too large")),
                Some(r) => Value::Num(r),
                None if Rat::is_number(&normal) => {
                    Value::Unknown(format!("`{t}` is too large or has too many decimals"))
                }
                None => Value::Unknown(format!("`{t}` is not a number")),
            }
        }
    }
}

/// Reads an input of any type: built-in types as `parse_input`, a value of an enumeration by its name, records and
/// lists as JSON (`[{"amount": "100", "kind": "domestic"}]`).
pub fn parse_value(a: &Analysis, ty: Ty, text: &str) -> Value {
    let t = text.trim();
    if t.is_empty() {
        return Value::Unknown("not given".into());
    }
    match ty {
        Ty::Enum(_) | Ty::Record(_) | Ty::List(_) => {
            let json = serde_json::from_str(t).unwrap_or_else(|_| serde_json::Value::String(t.to_string()));
            from_json(a, ty, &json)
        }
        Ty::Quantity(_) | Ty::Money | Ty::Decimal | Ty::Int | Ty::Num => parse_input("decimal", t),
        other => parse_input(other.name(), t),
    }
}

fn from_json(a: &Analysis, ty: Ty, j: &serde_json::Value) -> Value {
    use serde_json::Value as J;
    match (ty, j) {
        (Ty::Enum(e), J::String(s)) => {
            let id = format!("{}.{}", a.symbols[e].id, s.trim());
            match a.by_id.get(&id) {
                Some(&v) if a.symbols[v].kind == SymKind::Value => Value::Enum(v),
                _ => Value::Unknown(format!("`{s}` is not a value of `{}`", a.ty_name(ty))),
            }
        }
        (Ty::Record(r), J::Object(o)) => {
            let fields =
                (0..a.symbols.len()).filter(|&f| a.symbols[f].kind == SymKind::Field && a.parent(f) == Some(r));
            Value::Record(
                fields
                    .map(|f| {
                        let name = a.symbols[f].id.rsplit('.').next().unwrap_or_default().to_string();
                        let ft = a.member_types.get(&f).copied().unwrap_or(Ty::Unknown);
                        let v = o.get(&name).map(|x| from_json(a, ft, x)).unwrap_or_else(|| unknown("not given"));
                        (name, v)
                    })
                    .collect(),
            )
        }
        (Ty::List(r), J::Array(xs)) => Value::List(xs.iter().map(|x| from_json(a, a.element(r), x)).collect()),
        (_, J::String(s)) => parse_value(a, ty, s),
        (_, J::Bool(b)) => parse_input("bool", &b.to_string()),
        (_, J::Number(n)) => parse_value(a, ty, &n.to_string()),
        _ => Value::Unknown(format!("not {}", a.ty_name(ty))),
    }
}

type Trace = (Option<Value>, Vec<(Value, bool)>);

struct Eval<'a> {
    ws: &'a Sources,
    a: &'a Analysis,
    /// Inputs as typed in, by name.
    text: Option<&'a HashMap<String, String>>,
    /// Inputs given as values, by symbol – when a norm is used by another.
    given: HashMap<usize, Value>,
    memo: HashMap<usize, Value>,
    trace: HashMap<usize, Trace>,
    /// The elements an aggregate goes through.
    locals: Vec<(String, Value)>,
    depth: usize,
}

fn unknown(why: &str) -> Value {
    Value::Unknown(why.into())
}

impl<'a> Eval<'a> {
    fn new(
        ws: &'a Sources,
        a: &'a Analysis,
        text: Option<&'a HashMap<String, String>>,
        given: HashMap<usize, Value>,
    ) -> Self {
        Eval { ws, a, text, given, memo: HashMap::new(), trace: HashMap::new(), locals: Vec::new(), depth: 0 }
    }

    fn member(&mut self, m: usize) -> Value {
        if let Some(v) = self.memo.get(&m) {
            return v.clone();
        }
        if self.depth > 64 {
            return unknown("rules refer to each other in a circle");
        }
        let Loc::Member { file, item, member } = self.a.symbols[m].loc else {
            return unknown("not a member of a norm");
        };
        let Item::Norm(n) = &self.ws.asts[file].items[item] else { return unknown("not a norm") };
        let mem = &n.members[member];
        self.depth += 1;
        let v = match &mem.kind {
            MemberKind::Input | MemberKind::Judgement { .. } => match self.given.get(&m) {
                Some(v) => v.clone(),
                None => {
                    let ty = self.a.member_types.get(&m).copied().unwrap_or(Ty::Unknown);
                    let text = self.text.and_then(|t| t.get(&mem.name.text)).map(String::as_str).unwrap_or("");
                    parse_value(self.a, ty, text)
                }
            },
            MemberKind::Constant(e) => self.expr(file, e),
            MemberKind::Rule { default, unless } => {
                let d = default.as_ref().map(|e| self.expr(file, e));
                let mut tried = Vec::new();
                let mut value = None;
                for u in unless {
                    let c = self.expr(file, &u.cond);
                    let decided = value.is_none() && c == Value::Bool(true);
                    if decided {
                        value = Some(self.expr(file, &u.value));
                    } else if value.is_none() && matches!(c, Value::Unknown(_)) {
                        // Whether this exception applies is not known – nor, then, the rule.
                        value = Some(unknown("an exception depends on what is not known"));
                    }
                    tried.push((c, decided));
                }
                self.trace.insert(m, (d.clone(), tried));
                value.or(d).unwrap_or_else(|| unknown("no default"))
            }
        };
        self.depth -= 1;
        self.memo.insert(m, v.clone());
        v
    }

    fn expr(&mut self, file: usize, e: &Expr) -> Value {
        use Value::*;
        match &e.kind {
            ExprKind::Number(_) | ExprKind::Money(..) | ExprKind::Percent(_) => {
                literal(e).map(Num).unwrap_or_else(|| unknown("a number too large or with too many decimals"))
            }
            ExprKind::Bool(b) => Bool(*b),
            ExprKind::Date(d) => day_number(d).map(Date).unwrap_or_else(|| unknown("no such date")),
            ExprKind::Paren(x) => self.expr(file, x),
            ExprKind::Error => unknown("an error in the source"),
            ExprKind::Ref(p) => self.reference(file, p),
            ExprKind::Unary(UnOp::Not, x) => match self.expr(file, x) {
                Bool(b) => Bool(!b),
                other => other,
            },
            ExprKind::Unary(UnOp::Neg, x) => match self.expr(file, x) {
                Num(r) => Rat::int(0).sub(r).map(Num).unwrap_or_else(|| unknown("too large")),
                other => other,
            },
            ExprKind::If(c, x, y) => match self.expr(file, c) {
                Bool(true) => self.expr(file, x),
                Bool(false) => self.expr(file, y),
                other => other,
            },
            ExprKind::Call(p, args) => {
                let vals: Vec<Value> = args.iter().map(|x| self.expr(file, x)).collect();
                if let Some(u) = vals.iter().find(|v| matches!(v, Unknown(_))) {
                    return u.clone();
                }
                call(&p.joined(), &vals)
            }
            ExprKind::Aggregate(agg) => self.aggregate(file, agg),
            ExprKind::Apply(p, args) => self.apply(file, p, args),
            ExprKind::List(elements) => self.list(file, elements),
            ExprKind::Table(t) => self.table(file, t),
            ExprKind::Binary(op, x, y) => {
                let l = self.expr(file, x);
                // Decided without the other side, which is then not computed – as `binary` would decide.
                if matches!((op, &l), (BinOp::And, Bool(false)) | (BinOp::Or, Bool(true))) {
                    return l;
                }
                let r = self.expr(file, y);
                binary(*op, l, r)
            }
        }
    }

    fn reference(&mut self, file: usize, p: &Path) -> Value {
        // Lists and records can be long: only what is asked for is copied, not all it is part of.
        if let Some(fields) = self.a.fields.get(&(file, p.span)) {
            let base = match self.a.refs.get(&(file, p.span)) {
                Some(Target::Local { name, .. }) => self.locals.iter().rev().find(|(n, _)| n == name).map(|(_, v)| v),
                Some(Target::Symbol(s)) => self.memo.get(s).or_else(|| self.given.get(s)),
                _ => None,
            };
            let found = base.and_then(|base| {
                fields.iter().try_fold(base, |v, &f| match v {
                    Value::Record(fs) => fs.get(self.a.symbols[f].id.rsplit('.').next().unwrap_or_default()),
                    _ => None,
                })
            });
            if let Some(v) = found {
                return v.clone();
            }
        }
        let base = match self.a.refs.get(&(file, p.span)) {
            Some(Target::Local { name, .. }) => match self.locals.iter().rev().find(|(n, _)| n == name) {
                Some((_, v)) => v.clone(),
                None => unknown("no such element"),
            },
            Some(Target::Symbol(s)) if self.a.symbols[*s].kind == SymKind::Value => Value::Enum(*s),
            Some(Target::Symbol(s)) if self.a.parent(*s).is_some() => self.member(*s),
            _ => unknown(&format!("`{}` cannot be computed here", p.joined())),
        };
        let Some(fields) = self.a.fields.get(&(file, p.span)) else { return base };
        fields.iter().fold(base, |v, &f| match v {
            Value::Record(mut fs) => {
                let name = self.a.symbols[f].id.rsplit('.').next().unwrap_or_default();
                fs.remove(name).unwrap_or_else(|| unknown("no such field"))
            }
            other @ Value::Unknown(_) => other,
            _ => unknown("not a record"),
        })
    }

    fn aggregate(&mut self, file: usize, agg: &Aggregate) -> Value {
        let list = match self.expr(file, &agg.list) {
            Value::List(xs) => xs,
            u @ Value::Unknown(_) => return u,
            _ => return unknown("not a list"),
        };
        let func = agg.func.text.as_str();
        let mut sum = Rat::int(0);
        let mut count = 0i128;
        let mut truth = func == "all";
        let mut open: Option<Value> = None;
        for x in list {
            self.locals.push((agg.var.text.clone(), x));
            let keep = match &agg.filter {
                Some(f) => self.expr(file, f),
                None => Value::Bool(true),
            };
            let body = match (&keep, &agg.body) {
                (Value::Bool(true), Some(b)) => Some(self.expr(file, b)),
                _ => None,
            };
            self.locals.pop();
            match (keep, body) {
                (Value::Bool(false), _) => {}
                (u @ Value::Unknown(_), _) => open = open.or(Some(u)),
                (_, Some(Value::Num(r))) => match sum.add(r) {
                    Some(s) => sum = s,
                    None => return unknown("too large"),
                },
                (_, Some(Value::Bool(b))) => {
                    truth = if func == "all" { truth && b } else { truth || b };
                }
                (_, Some(u @ Value::Unknown(_))) => open = open.or(Some(u)),
                (_, None) => count += 1,
                _ => return unknown("not a number or truth value"),
            }
        }
        // `all` and `any` decide without what is not known where they can.
        match func {
            "all" if !truth => Value::Bool(false),
            "any" if truth => Value::Bool(true),
            _ if open.is_some() => open.unwrap_or_else(|| unknown("not known")),
            "sum" => Value::Num(sum),
            "count" => Value::Num(Rat::int(count)),
            _ => Value::Bool(truth),
        }
    }

    /// A list; not known if one of its elements, or whether it is one, is not.
    fn list(&mut self, file: usize, elements: &[Element]) -> Value {
        let mut out = Vec::new();
        for el in elements {
            let over = match &el.over {
                None => vec![None],
                Some((_, list)) => match self.expr(file, list) {
                    Value::List(xs) => xs.into_iter().map(Some).collect(),
                    u @ Value::Unknown(_) => return u,
                    _ => return unknown("not a list"),
                },
            };
            for x in over {
                let local = el.over.as_ref().zip(x).map(|((var, _), x)| (var.text.clone(), x));
                let depth = self.locals.len();
                self.locals.extend(local);
                let keep = el.filter.as_ref().map_or(Value::Bool(true), |f| self.expr(file, f));
                let value = match keep {
                    Value::Bool(true) => Some(self.expr(file, &el.value)),
                    Value::Bool(false) => None,
                    other => Some(other),
                };
                self.locals.truncate(depth);
                match value {
                    Some(u @ Value::Unknown(_)) => return u,
                    other => out.extend(other),
                }
            }
        }
        Value::List(out)
    }

    fn apply(&mut self, file: usize, p: &Path, args: &[(Name, Expr)]) -> Value {
        let Some(Target::Symbol(target)) = self.a.refs.get(&(file, p.span)).cloned() else {
            return unknown("no such rule");
        };
        if self.a.symbols[target].kind == SymKind::Record {
            let mut fields = BTreeMap::new();
            for (name, x) in args {
                match self.expr(file, x) {
                    u @ Value::Unknown(_) => return u,
                    v => fields.insert(name.text.clone(), v),
                };
            }
            return Value::Record(fields);
        }
        let mut given = HashMap::new();
        for (name, x) in args {
            let v = self.expr(file, x);
            if let Some(Target::Symbol(i)) = self.a.refs.get(&(file, name.span)) {
                given.insert(*i, v);
            }
        }
        let mut sub = Eval::new(self.ws, self.a, None, given);
        sub.depth = self.depth + 1;
        sub.member(target)
    }

    fn table(&mut self, file: usize, t: &Table) -> Value {
        let subject = self.expr(file, &t.subject);
        if let Value::Unknown(_) = subject {
            return subject;
        }
        for row in &t.rows {
            let hit = match (&row.key, &subject) {
                (RowKey::Value(key), Value::Enum(v)) => {
                    matches!(self.a.refs.get(&(file, key.span)), Some(Target::Symbol(k)) if k == v)
                }
                (RowKey::UpTo(bound), _) => match binary(BinOp::Le, subject.clone(), self.expr(file, bound)) {
                    Value::Bool(b) => b,
                    other => return other,
                },
                _ => false,
            };
            if hit {
                return self.expr(file, &row.value);
            }
        }
        match &t.otherwise {
            Some(o) => self.expr(file, o),
            None => unknown("no row applies"),
        }
    }
}

/// The days computed with, about 2.7 billion years around 1970 – far more than the law needs, and so few that nothing
/// in `date` overflows.
const DAYS: std::ops::RangeInclusive<i64> = -1_000_000_000_000..=1_000_000_000_000;

/// A date, if its day number is one of `DAYS`.
fn day(n: Option<i64>) -> Value {
    n.filter(|n| DAYS.contains(n)).map(Value::Date).unwrap_or_else(|| unknown("a date too large"))
}

/// A built-in function on known values.
fn call(name: &str, vals: &[Value]) -> Value {
    use Value::*;
    let rats: Vec<Rat> = vals.iter().filter_map(|v| if let Num(r) = v { Some(*r) } else { None }).collect();
    let ints: Option<Vec<i64>> = vals
        .iter()
        .map(|v| match v {
            Num(r) => r.whole(),
            Date(d) => Some(*d),
            _ => None,
        })
        .collect();
    let int = |n: i64| Num(Rat::int(n.into()));
    if ROUNDING.contains(&name) {
        let [x, step] = rats[..] else { return unknown("rounding needs a value and a step") };
        if step.num == 0 {
            return unknown("a step of zero");
        }
        let Some(q) = x.div(step) else { return unknown("too large") };
        let n = match name {
            "round_down" => Some(q.floor()),
            "round_up" => Some(q.ceil()),
            // Halves away from zero.
            _ => {
                let half = Rat::new(1, 2).expect("½");
                if x.num >= 0 { q.add(half).map(Rat::floor) } else { q.sub(half).map(Rat::ceil) }
            }
        };
        return n.and_then(|n| Rat::int(n).mul(step)).map(Num).unwrap_or_else(|| unknown("too large"));
    }
    let pick = |better: std::cmp::Ordering| {
        let order = |a: &Value, b: &Value| match (a, b) {
            (Num(x), Num(y)) => x.cmp(y),
            (Date(x), Date(y)) => x.cmp(y),
            _ => std::cmp::Ordering::Equal,
        };
        vals.iter().cloned().reduce(|a, b| if order(&b, &a) == better { b } else { a })
    };
    match (name, ints.as_deref()) {
        ("min", _) => pick(std::cmp::Ordering::Less).unwrap_or_else(|| unknown("min of nothing")),
        ("max", _) => pick(std::cmp::Ordering::Greater).unwrap_or_else(|| unknown("max of nothing")),
        ("abs", _) => match rats[..] {
            [x] => Num(Rat { num: x.num.abs(), ..x }),
            _ => unknown("abs of nothing"),
        },
        ("div" | "mod", Some([_, 0])) => unknown("division by zero"),
        // `i64::MIN` by -1 is the one quotient that does not fit; its remainder is 0.
        ("div", Some([a, b])) => a.checked_div_euclid(*b).map(int).unwrap_or_else(|| unknown("too large")),
        ("mod", Some([a, b])) => int(a.wrapping_rem_euclid(*b)),
        (part, Some([d])) if DATE_PARTS.contains(&part) => {
            let (y, m, day) = date::civil(*d);
            int(match part {
                "year" => y,
                "quarter" => (m - 1) / 3 + 1,
                "month" => m,
                "day" => day,
                _ => date::weekday(*d),
            })
        }
        ("date" | "last_day" | "add_months" | "add_years", Some(ns)) if !ns.iter().all(|n| DAYS.contains(n)) => {
            day(None)
        }
        ("date", Some([y, m, d])) => day(Some(date::date(*y, *m, *d))),
        ("last_day", Some([y, m])) => day(Some(date::last_day(*y, *m))),
        ("add_months", Some([d, n])) => day(Some(date::add_months(*d, *n))),
        ("add_years", Some([d, n])) => day(Some(date::add_months(*d, 12 * n))),
        (_, None) => unknown("not whole numbers"),
        _ => unknown(&format!("unknown function `{name}`")),
    }
}

/// An operator on two values.
fn binary(op: BinOp, l: Value, r: Value) -> Value {
    use Value::*;
    // `and`/`or` decide without the unknown side where they can.
    match (op, &l, &r) {
        (BinOp::And, Bool(false), _) | (BinOp::And, _, Bool(false)) => return Bool(false),
        (BinOp::Or, Bool(true), _) | (BinOp::Or, _, Bool(true)) => return Bool(true),
        _ => {}
    }
    if let Unknown(_) = l {
        return l;
    }
    if let Unknown(_) = r {
        return r;
    }
    // Days after and before a date, and the days between two.
    let days = |r: Rat| r.whole();
    match (op, &l, &r) {
        (BinOp::Add, Date(d), Num(n)) | (BinOp::Add, Num(n), Date(d)) => {
            return days(*n).map(|n| day(d.checked_add(n))).unwrap_or_else(|| unknown("not whole days"));
        }
        (BinOp::Sub, Date(d), Num(n)) => {
            return days(*n).map(|n| day(d.checked_sub(n))).unwrap_or_else(|| unknown("not whole days"));
        }
        (BinOp::Sub, Date(a), Date(b)) => return Num(Rat::int((a - b).into())),
        _ => {}
    }
    let num = |v: &Value| if let Num(r) = v { Some(*r) } else { None };
    let order = |l: &Value, r: &Value| match (l, r) {
        (Num(a), Num(b)) => Some(a.cmp(b)),
        (Date(a), Date(b)) => Some(a.cmp(b)),
        (Bool(a), Bool(b)) => Some(a.cmp(b)),
        (Enum(a), Enum(b)) => Some(a.cmp(b)),
        _ => None,
    };
    use std::cmp::Ordering::*;
    let arith = |f: fn(Rat, Rat) -> Option<Rat>| match (num(&l), num(&r)) {
        (Some(a), Some(b)) => f(a, b).map(Num).unwrap_or_else(|| unknown("division by zero or too large")),
        _ => unknown("not numbers"),
    };
    match op {
        BinOp::And | BinOp::Or => match (&l, &r) {
            (Bool(a), Bool(b)) => Bool(if op == BinOp::And { *a && *b } else { *a || *b }),
            _ => unknown("not truth values"),
        },
        BinOp::Add => arith(Rat::add),
        BinOp::Sub => arith(Rat::sub),
        BinOp::Mul => arith(Rat::mul),
        BinOp::Div => arith(Rat::div),
        cmp => match order(&l, &r) {
            Some(o) => Bool(match cmp {
                BinOp::Lt => o == Less,
                BinOp::Le => o != Greater,
                BinOp::Gt => o == Greater,
                BinOp::Ge => o != Less,
                BinOp::Eq => o == Equal,
                _ => o != Equal,
            }),
            None => unknown("cannot compare"),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyze;

    fn run(src: &str, norm: &str, inputs: &[(&str, &str)]) -> HashMap<String, Step> {
        let ws = Sources::from_sources(vec![("m.vk".into(), src.into())]);
        let a = analyze(&ws);
        assert!(a.diags.is_empty(), "{:?}", a.diags);
        let inputs: HashMap<String, String> = inputs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        evaluate(&ws, &a, a.by_id[norm], &inputs)
            .into_iter()
            .map(|s| (a.symbols[s.sym].id.rsplit('.').next().unwrap().to_string(), s))
            .collect()
    }

    #[test]
    fn evaluates_exactly_and_shows_which_exception_decided() {
        let src = r#"module m
            norm n {
              input x : money
              input w : bool
              constant cap : money = 1_000.50 EUR
              rule third : money = round_down(x / 3, 0.01 EUR)
              rule ok : bool { default x <= cap unless w then false unless x > 2 * cap then true }
            }"#;
        let s = run(src, "m.n", &[("x", "1.000,50"), ("w", "nein")]);
        assert_eq!(s["x"].value.to_string(), "1000.5");
        assert_eq!(s["third"].value.to_string(), "333.5");
        assert_eq!(s["ok"].value, Value::Bool(true));
        assert_eq!(s["ok"].exceptions, [(Value::Bool(false), false), (Value::Bool(false), false)]);
        // The first exception that applies decides.
        let s = run(src, "m.n", &[("x", "5000"), ("w", "true")]);
        assert_eq!(s["ok"].value, Value::Bool(false));
        assert_eq!(s["ok"].exceptions, [(Value::Bool(true), true), (Value::Bool(true), false)]);
        // Unknown inputs make unknown results – unless `and` can decide anyway.
        let s = run(src, "m.n", &[("x", "5000")]);
        assert!(matches!(s["ok"].value, Value::Unknown(_)));
        assert_eq!(Rat::new(1, 3).unwrap().to_string(), "≈ 0.333333");
        assert_eq!(Rat::parse("-0.25").unwrap().to_string(), "-0.25");
    }

    #[test]
    fn evaluates_enumerations_records_lists_tables_dates_and_norms_using_norms() {
        let src = r#"module m
            enum residence { value domestic value eu value third }
            unit km
            record supply { field amount : money field kind : residence }
            norm total {
              input supplies : list supply
              rule domestic_sum : money = sum(s.amount for s in supplies where s.kind == residence.domestic)
              rule n : int = count(s in supplies)
              rule none_third : bool = all(s.kind != residence.third for s in supplies)
            }
            norm n {
              input where_ : residence
              input way : km
              input day : date
              input supplies : list supply
              rule rate : decimal { by where_ domestic: 19 % eu: 7 % otherwise: 0 % }
              rule zone : int { by way up to 10 km: 0 up to 30 km: 1 otherwise: 2 }
              rule deadline : date = last_day(year(day) + 2, 2)
              rule quarter_after : date = date(year(day), 3 * quarter(day) + 1, 1)
              rule month_end : date = add_months(day, 1)
              rule days_left : int = deadline - day
              rule weekday_of : int = weekday(day)
              rule t : money = total.domestic_sum(supplies = supplies)
              rule cents : int = mod(div(17, 5), 2) + abs(-3)
            }"#;
        let list = r#"[{"amount": "100", "kind": "domestic"}, {"amount": "50,5", "kind": "eu"}, {"amount": 20, "kind": "domestic"}]"#;
        let s = run(src, "m.n", &[("where_", "eu"), ("way", "10"), ("day", "2025-01-31"), ("supplies", list)]);
        assert_eq!(s["rate"].value.to_string(), "0.07");
        assert_eq!(s["zone"].value.to_string(), "0");
        assert_eq!(s["deadline"].value.to_string(), "2027-02-28");
        assert_eq!(s["quarter_after"].value.to_string(), "2025-04-01");
        assert_eq!(s["month_end"].value.to_string(), "2025-02-28");
        assert_eq!(s["days_left"].value.to_string(), "758");
        assert_eq!(s["weekday_of"].value.to_string(), "5");
        assert_eq!(s["t"].value.to_string(), "120");
        assert_eq!(s["cents"].value.to_string(), "4");
        let s = run(src, "m.n", &[("where_", "third"), ("way", "30.5"), ("day", "2025-12-15")]);
        assert_eq!(s["rate"].value.to_string(), "0");
        assert_eq!(s["zone"].value.to_string(), "2");
        assert_eq!(s["quarter_after"].value.to_string(), "2026-01-01");
        assert!(matches!(s["t"].value, Value::Unknown(_)));
        let s = run(src, "m.total", &[("supplies", list)]);
        assert_eq!(s["n"].value.to_string(), "3");
        assert_eq!(s["none_third"].value, Value::Bool(true));
    }

    #[test]
    fn gives_lists_and_records() {
        let src = r#"module m
            enum reason { value few value empty }
            record line { field amount : int }
            norm n {
              input lines : list line
              input limit : int
              rule reasons : list reason = [reason.few where count(l in lines) < 2, reason.empty where any(l.amount == 0 for l in lines)]
              rule more : list line = [line(amount = l.amount + 1) for l in lines where l.amount < limit, line(amount = 9)]
              rule over : list line { default [] unless limit > 5 then more }
            }"#;
        let s = run(src, "m.n", &[("lines", r#"[{"amount": 0}]"#), ("limit", "1")]);
        assert_eq!(s["more"].value.to_string(), "[{amount: 1}, {amount: 9}]");
        assert_eq!(s["over"].value, Value::List(vec![]));
        assert!(matches!(&s["reasons"].value, Value::List(all) if all.len() == 2));
        // Whether an element belongs to the list is not known: nor, then, the list.
        let s = run(src, "m.n", &[("lines", r#"[{"amount": 0}]"#)]);
        assert!(matches!(s["more"].value, Value::Unknown(_)));
        assert!(matches!(&s["reasons"].value, Value::List(all) if all.len() == 2));
        // An empty list has no such element.
        let s = run(src, "m.n", &[("lines", "[]")]);
        assert_eq!(s["more"].value.to_string(), "[{amount: 9}]");
    }

    /// A value is right or said to be unknown – never a wrong number, never a panic.
    fn too_large(v: &Value) -> bool {
        matches!(v, Value::Unknown(why) if why.contains("too large"))
    }

    #[test]
    fn a_number_too_large_is_not_zero() {
        let nines = "9".repeat(40);
        assert_eq!(Rat::parse(&nines), None);
        assert_eq!(Rat::parse(&format!("-{nines}")), None);
        assert_eq!(Rat::parse(&format!("0.{nines}")), None);
        assert!(too_large(&parse_input("decimal", &nines)));
        assert!(too_large(&parse_input("decimal", &format!("{nines} %"))));
        assert_eq!(parse_input("decimal", "many"), unknown("`many` is not a number"));
        // Zeros in front and at the end do not count.
        assert_eq!(Rat::parse(&"0".repeat(50)), Some(Rat::int(0)));
        assert_eq!(Rat::parse(&format!("{}7.5{}", "0".repeat(50), "0".repeat(50))), Rat::new(15, 2));
        // Written in a rule, too.
        let s = run(&format!("module m norm n {{ rule r : decimal = {nines} rule b : bool = r > 1 }}"), "m.n", &[]);
        assert!(too_large(&s["r"].value) && too_large(&s["b"].value), "{:?}", s["r"].value);
    }

    #[test]
    fn compares_exactly_whatever_the_size() {
        let large = Rat::parse(&format!("1{}", "0".repeat(21))).unwrap();
        let small = Rat::parse(&format!("0.{}1", "0".repeat(20))).unwrap();
        let minus = |r: Rat| Rat::int(0).sub(r).unwrap();
        assert!(large > small && small < large && minus(large) < minus(small) && minus(large) < small);
        let max = i128::MAX;
        let r = |n, d| Rat::new(n, d).unwrap();
        assert!(r(max, max - 1) < r(max - 1, max - 2), "1 + 1/(max-1) and 1 + 1/(max-2)");
        assert!(r(-max, max - 1) > r(1 - max, max - 2));
        assert_eq!(r(max, max - 1).cmp(&r(max, max - 1)), std::cmp::Ordering::Equal);
        // As cross-multiplication says where that fits.
        for (a, b) in (-12..=12).flat_map(|a| (1..=9).map(move |b| (a, b))) {
            for (c, d) in (-12..=12).flat_map(|c| (1..=9).map(move |d| (c, d))) {
                assert_eq!(r(a, b).cmp(&r(c, d)), (a * d).cmp(&(c * b)), "{a}/{b} and {c}/{d}");
            }
        }
        let src = "module m norm n { input x : decimal input y : decimal rule gt : bool = x > y rule m : decimal = max(x, y) }";
        let s = run(src, "m.n", &[("x", &large.to_string()), ("y", &small.to_string())]);
        assert_eq!(s["gt"].value, Value::Bool(true));
        assert_eq!(s["m"].value, Value::Num(large));
    }

    #[test]
    fn writes_every_fraction() {
        let r = |n, d| Rat::new(n, d).unwrap().to_string();
        assert_eq!(r(i128::MAX, 1), i128::MAX.to_string());
        assert_eq!(r(i128::MAX, 2), "85070591730234615865843651857942052863.5");
        assert_eq!(r(1, 1 << 126).len(), 2 + 126);
        assert_eq!(r(i128::MAX, 3), "≈ 56713727820156410577229101238628035242.333333");
        assert_eq!(r(-2, 3), "≈ -0.666667");
        assert_eq!(r(29_999_999, 3), "≈ 9999999.666667");
        assert_eq!(r(29_999_999, 30_000_000 - 3), "≈ 1.000000");
        assert_eq!(r(-1, 3_000_000_000), "≈ 0.000000");
    }

    #[test]
    fn rounding_and_dates_too_large_are_unknown() {
        let src = "module m norm n {
            input x : decimal input i : int input d : date
            rule halves : decimal = round(x, 0.01)
            rule down : decimal = round_down(x, 0.01)
            rule quotient : int = div(i, -1)
            rule rest : int = mod(i, -1)
            rule later : date = d + i
            rule earlier : date = d - i
            rule months : date = add_months(d, i)
            rule years : date = add_years(d, i)
            rule built : date = date(i, 1, 1)
            rule last : date = last_day(i, 2)
        }";
        let large = i128::MAX.to_string();
        for i in [i64::MAX, i64::MIN] {
            let s = run(src, "m.n", &[("x", &large), ("i", &i.to_string()), ("d", "2026-01-31")]);
            for rule in ["halves", "down", "later", "earlier", "months", "years", "built", "last"] {
                assert!(too_large(&s[rule].value), "{rule}: {:?}", s[rule].value);
            }
            assert_eq!(s["rest"].value, Value::Num(Rat::int(0)));
        }
        let s = run(src, "m.n", &[("i", &i64::MIN.to_string())]);
        assert!(too_large(&s["quotient"].value), "{:?}", s["quotient"].value);
        // What is far away but fits still counts.
        let s = run(src, "m.n", &[("i", "1000"), ("d", "2026-01-31")]);
        assert_eq!(s["years"].value.to_string(), "3026-01-31");
    }

    #[test]
    fn the_income_tax_example_as_lean_proved_it() {
        let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/estg/p32a.vk")).unwrap();
        let s = run(&src, "estg.p32a.income_tax", &[("taxable_income", "40000")]);
        assert_eq!(s["tax_exact"].value.to_string(), "7209.632598131");
        assert_eq!(s["tax"].value.to_string(), "7209");
        let s = run(&src, "estg.p32a.income_tax", &[("taxable_income", "12348.99")]);
        assert_eq!(s["tax"].value.to_string(), "0");
    }
}
