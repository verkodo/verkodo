// SPDX-License-Identifier: AGPL-3.0-or-later
//! Norms in a small form of their own, between `.vk` and Rust: what is written as Rust and as Lean alike. Only what
//! Rust computes exactly gets here – truth values, whole numbers, fractions, amounts of money, days, whole amounts of a
//! unit, enumerations, records and lists; a norm that needs more is left out, with the reason. Which numbers are whole
//! and which are fractions is decided as in the export to Lean (`verkodo_lean`), so that the proofs are about the same.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use verkodo_core::analysis::{DATE_PARTS, ROUNDING};
use verkodo_core::date::day_number;
use verkodo_core::eval::{Rat, literal};
use verkodo_core::types::Ty;
use verkodo_core::{Analysis, Loc, Sources, SymKind, Target};
use verkodo_lean::fractional;
use verkodo_syntax::ast::{Aggregate, BinOp, Element, Expr, ExprKind, Item, MemberKind, Path, RowKey, Table, UnOp};

/// An expression; `fallible` if computing it can fail, because a number does not fit or a division is by zero.
#[derive(Clone, Debug, PartialEq)]
pub struct Ex {
    pub kind: Kind,
    pub ty: Ty,
    pub fallible: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arith {
    Add,
    Sub,
    Mul,
    /// Of whole numbers, rounded down.
    Div,
    Mod,
    /// Of fractions, exactly.
    Ratio,
    RoundDown,
    RoundUp,
    Round,
}

impl Arith {
    /// Whether the second operand must not be zero.
    pub fn divides(self) -> bool {
        !matches!(self, Arith::Add | Arith::Sub | Arith::Mul)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// The element an aggregate is at.
    Var(String),
    /// An input of the norm.
    Input(usize),
    Field(Box<Ex>, usize),
    /// A whole number, an amount of a unit or a day.
    Number(i128),
    /// A fraction or an amount of money written out, and how Lean writes it.
    Fraction(Rat, String),
    /// A whole number, or the amount of a unit, where fractions are computed.
    Cast(Box<Ex>),
    /// A function on dates.
    Date(&'static str, Vec<Ex>),
    Bool(bool),
    /// A value of an enumeration.
    Value(usize),
    Not(Box<Ex>),
    And(Box<Ex>, Box<Ex>),
    Or(Box<Ex>, Box<Ex>),
    If(Box<Ex>, Box<Ex>, Box<Ex>),
    Compare(BinOp, Box<Ex>, Box<Ex>),
    Arith(Arith, Box<Ex>, Box<Ex>),
    Neg(Box<Ex>),
    Abs(Box<Ex>),
    Least(Box<Ex>, Box<Ex>),
    Greatest(Box<Ex>, Box<Ex>),
    /// A rule of the same norm for the same inputs.
    Rule(usize),
    Constant(usize),
    /// A rule of a norm for inputs of its own.
    Apply(usize, Vec<(usize, Ex)>),
    /// By the values of an enumeration, and the rest.
    Match(Box<Ex>, Vec<(usize, Ex)>, Option<Box<Ex>>),
    Any(Rows, Box<Ex>),
    All(Rows, Box<Ex>),
    Count(Rows, Option<Box<Ex>>),
    Sum(Rows, Option<Box<Ex>>, Box<Ex>),
    /// A record with its fields.
    Record(usize, Vec<(usize, Ex)>),
    List(Vec<Part>),
}

/// A part of a list: a value – once if `keep` holds, or `over` other elements for each of which it holds.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub value: Ex,
    pub over: Option<Rows>,
    pub keep: Option<Ex>,
}

/// The elements an aggregate goes through: those of `list`, only those whose fields equal a key, or only the first
/// element for each value of some fields.
#[derive(Clone, Debug, PartialEq)]
pub struct Rows {
    pub var: String,
    pub list: Box<Ex>,
    /// What the elements are of: a record, an enumeration or a unit.
    pub of: usize,
    /// By the field, each field once.
    pub key: Vec<Join>,
    /// The fields what is asked of an element depends on, if asking it once for each of their values is enough.
    pub distinct: Vec<usize>,
}

/// `var.field == value`, looked up instead of searched for.
#[derive(Clone, Debug, PartialEq)]
pub struct Join {
    pub field: usize,
    pub value: Box<Ex>,
    /// Written `value == var.field`.
    pub turned: bool,
}

#[derive(Clone, Debug)]
pub struct Rule {
    pub sym: usize,
    pub norm: usize,
    pub constant: bool,
    pub body: Ex,
}

/// The rules that can be written, each after those it uses, and why the others cannot.
#[derive(Debug, Default)]
pub struct Program {
    pub rules: Vec<Rule>,
    pub left_out: Vec<(usize, String)>,
}

impl Program {
    pub fn rule(&self, sym: usize) -> Option<&Rule> {
        self.rules.iter().find(|r| r.sym == sym)
    }

    /// The norms that are written, in the order of the source.
    pub fn norms(&self) -> BTreeSet<usize> {
        self.rules.iter().map(|r| r.norm).collect()
    }

    /// The fields each record is looked up by, alone or together.
    pub fn indexes(&self) -> BTreeMap<usize, BTreeSet<Vec<usize>>> {
        let mut found: BTreeMap<usize, BTreeSet<Vec<usize>>> = BTreeMap::new();
        for r in &self.rules {
            r.body.visit(&mut |e| {
                let all: Vec<&Rows> = match &e.kind {
                    Kind::Any(r, _) | Kind::All(r, _) | Kind::Count(r, _) | Kind::Sum(r, ..) => vec![r],
                    Kind::List(parts) => parts.iter().filter_map(|p| p.over.as_ref()).collect(),
                    _ => vec![],
                };
                for rows in all.into_iter().filter(|r| !r.index().is_empty()) {
                    found.entry(rows.of).or_default().insert(rows.index());
                }
            });
        }
        found
    }
}

impl Rows {
    /// The elements of a list; what is `wanted` of them and can be looked up is taken out there.
    fn of(var: String, list: Ex, of: usize, wanted: &mut Vec<Ex>) -> Rows {
        let mut key: Vec<Join> = Vec::new();
        wanted.retain(|e| match join(e, &var) {
            Some(j) if key.iter().all(|k| k.field != j.field) => {
                key.push(j);
                false
            }
            _ => true,
        });
        key.sort_by_key(|k| k.field);
        Rows { var, list: Box::new(list), of, key, distinct: Vec::new() }
    }

    /// Asks once for each value of the fields that matter, where a sum or the like is asked for – what can fail.
    fn once(&mut self, asked: &Ex) {
        let mut fields = BTreeSet::new();
        if self.key.is_empty() && asked.fallible && depends(asked, &self.var, &mut fields) {
            self.distinct = fields.into_iter().collect();
        }
    }

    /// The fields of the index these elements are found by.
    pub fn index(&self) -> Vec<usize> {
        if self.key.is_empty() { self.distinct.clone() } else { self.key.iter().map(|k| k.field).collect() }
    }
}

impl Ex {
    fn new(kind: Kind, ty: Ty, fallible: bool) -> Ex {
        Ex { kind, ty, fallible }
    }

    pub fn children(&self) -> Vec<&Ex> {
        fn rows(r: &Rows) -> Vec<&Ex> {
            std::iter::once(r.list.as_ref()).chain(r.key.iter().map(|k| k.value.as_ref())).collect()
        }
        match &self.kind {
            Kind::Var(_)
            | Kind::Input(_)
            | Kind::Number(_)
            | Kind::Fraction(..)
            | Kind::Bool(_)
            | Kind::Value(_)
            | Kind::Rule(_)
            | Kind::Constant(_) => vec![],
            Kind::Field(x, _) | Kind::Not(x) | Kind::Neg(x) | Kind::Abs(x) | Kind::Cast(x) => vec![x],
            Kind::Date(_, xs) => xs.iter().collect(),
            Kind::And(x, y)
            | Kind::Or(x, y)
            | Kind::Compare(_, x, y)
            | Kind::Arith(_, x, y)
            | Kind::Least(x, y)
            | Kind::Greatest(x, y) => vec![x, y],
            Kind::If(c, x, y) => vec![c, x, y],
            Kind::Apply(_, args) | Kind::Record(_, args) => args.iter().map(|(_, x)| x).collect(),
            Kind::List(parts) => parts
                .iter()
                .flat_map(|p| p.over.iter().flat_map(rows).chain(&p.keep).chain([&p.value]).collect::<Vec<_>>())
                .collect(),
            Kind::Match(s, arms, rest) => {
                std::iter::once(s.as_ref()).chain(arms.iter().map(|(_, x)| x)).chain(rest.as_deref()).collect()
            }
            Kind::Any(r, x) | Kind::All(r, x) => [rows(r), vec![x]].concat(),
            Kind::Count(r, f) => rows(r).into_iter().chain(f.as_deref()).collect(),
            Kind::Sum(r, f, x) => rows(r).into_iter().chain(f.as_deref()).chain([x.as_ref()]).collect(),
        }
    }

    /// This expression and every one in it.
    pub fn visit(&self, f: &mut dyn FnMut(&Ex)) {
        f(self);
        for c in self.children() {
            c.visit(f);
        }
    }

    pub fn mentions(&self, var: &str) -> bool {
        let mut found = false;
        self.visit(&mut |e| found |= matches!(&e.kind, Kind::Var(v) if v == var));
        found
    }
}

/// Every rule and constant of the sources, as far as Rust can compute it.
pub fn lower(ws: &Sources, a: &Analysis) -> Program {
    let mut l = Lower { ws, a, file: 0, locals: Vec::new(), state: HashMap::new(), program: Program::default() };
    let members: Vec<usize> =
        (0..a.symbols.len()).filter(|&s| matches!(a.symbols[s].kind, SymKind::Rule | SymKind::Constant)).collect();
    for s in members {
        if let Err(why) = l.member(s)
            && !l.program.left_out.iter().any(|(x, _)| *x == s)
        {
            l.program.left_out.push((s, why));
        }
    }
    l.program
}

type Lowered<T> = Result<T, String>;

struct Lower<'a> {
    ws: &'a Sources,
    a: &'a Analysis,
    file: usize,
    /// The elements of the aggregates around the expression, with their types.
    locals: Vec<(String, Ty)>,
    /// Rules met: none while being read, then whether they can fail, or why they cannot be written.
    state: HashMap<usize, Option<Lowered<bool>>>,
    program: Program,
}

/// The last part of a symbol's id.
pub fn short(a: &Analysis, sym: usize) -> &str {
    a.symbols[sym].id.rsplit('.').next().unwrap_or_default()
}

impl Lower<'_> {
    /// Reads a rule or constant, after those it uses; whether it can fail.
    fn member(&mut self, sym: usize) -> Lowered<bool> {
        match self.state.get(&sym) {
            Some(Some(done)) => return done.clone(),
            Some(None) => return Err("rules refer to each other in a circle".into()),
            None => {}
        }
        self.state.insert(sym, None);
        let file = std::mem::replace(&mut self.file, self.a.symbols[sym].loc.file());
        let locals = std::mem::take(&mut self.locals);
        let body = self.body(sym);
        (self.file, self.locals) = (file, locals);
        let done = body.and_then(|body| {
            let norm = self.a.parent(sym).ok_or("not in a norm")?;
            let fallible = body.fallible;
            let constant = self.a.symbols[sym].kind == SymKind::Constant;
            self.program.rules.push(Rule { sym, norm, constant, body });
            Ok(fallible)
        });
        self.state.insert(sym, Some(done.clone()));
        done
    }

    fn body(&mut self, sym: usize) -> Lowered<Ex> {
        let Loc::Member { file, item, member } = self.a.symbols[sym].loc else { return Err("not a rule".into()) };
        let (ws, a) = (self.ws, self.a);
        let Item::Norm(n) = &ws.asts[file].items[item] else { return Err("not a rule".into()) };
        // The inputs are a structure in Rust, so all of them have to be written, not only those the rule uses.
        for i in (0..a.symbols.len()).filter(|&i| a.parent(i) == a.parent(sym)) {
            if matches!(a.symbols[i].kind, SymKind::Input | SymKind::Judgement) {
                self.writable(self.member_ty(i)).map_err(|why| format!("its input `{}` is {why}", short(a, i)))?;
            }
        }
        let ty = self.writable(self.member_ty(sym))?;
        let want = kind_of(ty);
        let mut body = match &n.members[member].kind {
            MemberKind::Constant(e) => self.conv(e, want)?,
            MemberKind::Rule { default, unless } => {
                let mut body = self.conv(default.as_ref().ok_or("it has no default")?, want)?;
                for u in unless.iter().rev() {
                    let (c, x) = (self.expr(&u.cond)?, self.conv(&u.value, want)?);
                    body = choose(c, x, body);
                }
                body
            }
            _ => return Err("not a rule".into()),
        };
        body = typed(body, ty);
        Ok(body)
    }

    fn member_ty(&self, sym: usize) -> Ty {
        self.a.member_types.get(&sym).copied().unwrap_or(Ty::Unknown)
    }

    /// A type Rust holds exactly, or what it is instead.
    fn writable(&self, t: Ty) -> Lowered<Ty> {
        match t {
            Ty::Num => Ok(Ty::Int),
            Ty::Bool | Ty::Int | Ty::Money | Ty::Decimal | Ty::Date | Ty::Enum(_) | Ty::Quantity(_) => Ok(t),
            Ty::Record(r) | Ty::List(r) => {
                for f in fields(self.a, r) {
                    match self.member_ty(f) {
                        Ty::Record(x) | Ty::List(x) if x == r => return Err("a record that holds itself".into()),
                        ft => self.writable(ft).map(|_| ())?,
                    }
                }
                Ok(t)
            }
            Ty::Nil => Ok(t),
            Ty::Unknown => Err("of unknown type".into()),
        }
    }

    fn ty(&self, e: &Expr) -> Lowered<Ty> {
        let t = self.a.expr_types.get(&(self.file, e.span)).copied().unwrap_or(Ty::Unknown);
        if t == Ty::Num && fractional(e) { Ok(Ty::Decimal) } else { self.writable(t) }
    }

    fn kind(&self, e: &Expr) -> Lowered<Option<Num>> {
        self.ty(e).map(kind_of)
    }

    /// The kind of numbers for what is compared: fractions if one of them is.
    fn common(&self, es: &[&Expr]) -> Lowered<Option<Num>> {
        let kinds = es.iter().map(|e| self.kind(e)).collect::<Lowered<Vec<_>>>()?;
        Ok(kinds.into_iter().flatten().max())
    }

    /// An expression as a number of the kind `want`: whole numbers become fractions where fractions are computed.
    fn conv(&mut self, e: &Expr, want: Option<Num>) -> Lowered<Ex> {
        match (&e.kind, want) {
            (ExprKind::Paren(x), _) => return self.conv(x, want),
            (ExprKind::Number(n), Some(Num::Fraction)) => return self.fraction(e, n, Ty::Decimal),
            (ExprKind::Unary(UnOp::Neg, x), Some(_)) => return Ok(neg(self.conv(x, want)?)),
            _ => {}
        }
        let kind = self.kind(e)?;
        let x = self.expr(e)?;
        Ok(if kind == Some(Num::Whole) && want == Some(Num::Fraction) { cast(x) } else { x })
    }

    fn fraction(&self, e: &Expr, n: &str, ty: Ty) -> Lowered<Ex> {
        let value = literal(e).ok_or_else(|| format!("`{n}` is too large"))?;
        Ok(Ex::new(Kind::Fraction(value, format!("({} : ℚ)", n.replace('_', ""))), ty, false))
    }

    fn number(&self, n: &str) -> Lowered<i128> {
        let digits = n.replace('_', "");
        let whole = match digits.split_once('.') {
            Some((w, f)) if f.chars().all(|c| c == '0') => w.to_string(),
            Some(_) => return Err(format!("`{n}` is a fraction")),
            None => digits,
        };
        whole.parse().map_err(|_| format!("`{n}` is too large"))
    }

    fn expr(&mut self, e: &Expr) -> Lowered<Ex> {
        Ok(match &e.kind {
            ExprKind::Paren(x) => self.expr(x)?,
            ExprKind::Number(n) if n.contains('.') => self.fraction(e, n, Ty::Decimal)?,
            ExprKind::Error => return Err("it has an error".into()),
            ExprKind::Bool(x) => Ex::new(Kind::Bool(*x), Ty::Bool, false),
            ExprKind::Number(n) => Ex::new(Kind::Number(self.number(n)?), Ty::Int, false),
            ExprKind::Percent(n) => {
                let value = literal(e).ok_or_else(|| format!("`{n} %` is too large"))?;
                Ex::new(Kind::Fraction(value, format!("({} / 100 : ℚ)", n.replace('_', ""))), Ty::Decimal, false)
            }
            ExprKind::Money(n, _) => match self.ty(e)? {
                Ty::Money => self.fraction(e, n, Ty::Money)?,
                unit => Ex::new(Kind::Number(self.number(n)?), unit, false),
            },
            ExprKind::Date(d) => Ex::new(Kind::Number(day_number(d).ok_or("no such date")?.into()), Ty::Date, false),
            ExprKind::Ref(p) => self.reference(p)?,
            ExprKind::Unary(UnOp::Not, x) => not(self.expr(x)?),
            ExprKind::Unary(UnOp::Neg, x) => {
                let kind = self.kind(e)?;
                neg(self.conv(x, kind)?)
            }
            ExprKind::If(c, x, y) => {
                let kind = self.kind(e)?;
                choose(self.expr(c)?, self.conv(x, kind)?, self.conv(y, kind)?)
            }
            ExprKind::Binary(op, x, y) => self.binary(e, *op, x, y)?,
            ExprKind::Call(p, args) => self.call(e, &p.joined(), args)?,
            ExprKind::Aggregate(agg) => self.aggregate(e, agg)?,
            ExprKind::Apply(p, args) => {
                let target = self.target(p)?;
                let record = self.a.symbols[target].kind == SymKind::Record;
                let fallible = !record && self.uses(target)?;
                let ty = self.writable(if record { Ty::Record(target) } else { self.member_ty(target) })?;
                if self.a.symbols[target].kind == SymKind::Constant {
                    return Ok(Ex::new(Kind::Constant(target), ty, fallible));
                }
                let mut given = Vec::new();
                for (name, x) in args {
                    let Some(Target::Symbol(i)) = self.a.refs.get(&(self.file, name.span)) else {
                        return Err(format!("no input `{}`", name.text));
                    };
                    let ty = self.member_ty(*i);
                    given.push((*i, typed(self.conv(x, kind_of(ty))?, ty)));
                }
                let fallible = fallible || given.iter().any(|(_, x)| x.fallible);
                let kind = if record { Kind::Record(target, given) } else { Kind::Apply(target, given) };
                Ex::new(kind, ty, fallible)
            }
            ExprKind::List(elements) => self.list(e, elements)?,
            ExprKind::Table(t) => self.table(e, t)?,
        })
    }

    fn target(&self, p: &Path) -> Lowered<usize> {
        match self.a.refs.get(&(self.file, p.span)) {
            Some(Target::Symbol(s)) => Ok(*s),
            _ => Err(format!("`{}` is not known", p.joined())),
        }
    }

    /// Reads a rule this one uses; whether it can fail.
    fn uses(&mut self, sym: usize) -> Lowered<bool> {
        let name = short(self.a, sym).to_string();
        self.member(sym).map_err(|why| format!("it uses `{name}`: {why}"))
    }

    fn reference(&mut self, p: &Path) -> Lowered<Ex> {
        let base = match self.a.refs.get(&(self.file, p.span)).cloned() {
            Some(Target::Local { name, .. }) => {
                let ty = self.locals.iter().rev().find(|(n, _)| *n == name).ok_or("no such element")?.1;
                Ex::new(Kind::Var(name), ty, false)
            }
            Some(Target::Symbol(s)) => {
                let ty = self.member_ty(s);
                match self.a.symbols[s].kind {
                    SymKind::Input | SymKind::Judgement => Ex::new(Kind::Input(s), self.writable(ty)?, false),
                    SymKind::Value => {
                        Ex::new(Kind::Value(s), Ty::Enum(self.a.parent(s).ok_or("a value of nothing")?), false)
                    }
                    SymKind::Rule => {
                        let fallible = self.uses(s)?;
                        Ex::new(Kind::Rule(s), self.writable(ty)?, fallible)
                    }
                    SymKind::Constant => {
                        let fallible = self.uses(s)?;
                        Ex::new(Kind::Constant(s), self.writable(ty)?, fallible)
                    }
                    _ => return Err(format!("`{}` cannot be computed", p.joined())),
                }
            }
            _ => return Err(format!("`{}` is not known", p.joined())),
        };
        let fields = self.a.fields.get(&(self.file, p.span)).cloned().unwrap_or_default();
        fields.into_iter().try_fold(base, |x, f| {
            let (ty, fallible) = (self.writable(self.member_ty(f))?, x.fallible);
            Ok(Ex::new(Kind::Field(Box::new(x), f), ty, fallible))
        })
    }

    fn binary(&mut self, e: &Expr, op: BinOp, x: &Expr, y: &Expr) -> Lowered<Ex> {
        let kind = match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul => self.kind(e)?,
            BinOp::Div => Some(Num::Fraction),
            BinOp::And | BinOp::Or => None,
            _ => self.common(&[x, y])?,
        };
        let (x, y) = (self.conv(x, kind)?, self.conv(y, kind)?);
        let fallible = x.fallible || y.fallible;
        let (tx, ty) = (x.ty, y.ty);
        let (bx, by) = (Box::new(x), Box::new(y));
        let arith = |op| computed(op, *bx.clone(), *by.clone(), self.ty(e)?);
        match op {
            BinOp::And => Ok(and(*bx, *by)),
            BinOp::Or => Ok(or(*bx, *by)),
            BinOp::Div => arith(Arith::Ratio),
            BinOp::Add => arith(Arith::Add),
            BinOp::Sub => arith(Arith::Sub),
            BinOp::Mul => arith(Arith::Mul),
            _ => {
                let equality = matches!(op, BinOp::Eq | BinOp::Ne);
                if tx != ty || matches!(tx, Ty::Record(_) | Ty::List(_)) {
                    return Err("it compares records, or values of two types".into());
                }
                if !equality && matches!(tx, Ty::Bool | Ty::Enum(_)) {
                    return Err("it orders truth values or values of an enumeration".into());
                }
                Ok(Ex::new(Kind::Compare(op, bx, by), Ty::Bool, fallible))
            }
        }
    }

    fn call(&mut self, e: &Expr, name: &str, args: &[Expr]) -> Lowered<Ex> {
        let kind = match name {
            "min" | "max" | "abs" => self.kind(e)?,
            _ if ROUNDING.contains(&name) => Some(Num::Fraction),
            _ => Some(Num::Whole),
        };
        let args = args.iter().map(|x| self.conv(x, kind)).collect::<Lowered<Vec<Ex>>>()?;
        let b = Box::new;
        Ok(match (name, &args[..]) {
            ("min" | "max", [_, ..]) => {
                let ty = args[0].ty;
                let mut rest = args.into_iter().rev();
                let last = rest.next().ok_or("min of nothing")?;
                rest.fold(last, |acc, x| {
                    let fallible = acc.fallible || x.fallible;
                    let kind = if name == "min" { Kind::Least(b(x), b(acc)) } else { Kind::Greatest(b(x), b(acc)) };
                    Ex::new(kind, ty, fallible)
                })
            }
            ("abs", [x]) => Ex::new(Kind::Abs(b(x.clone())), x.ty, true),
            ("div", [x, y]) => Ex::new(Kind::Arith(Arith::Div, b(x.clone()), b(y.clone())), Ty::Int, true),
            ("mod", [x, y]) => Ex::new(Kind::Arith(Arith::Mod, b(x.clone()), b(y.clone())), Ty::Int, true),
            ("round_down", [x, y]) => computed(Arith::RoundDown, x.clone(), y.clone(), self.ty(e)?)?,
            ("round_up", [x, y]) => computed(Arith::RoundUp, x.clone(), y.clone(), self.ty(e)?)?,
            ("round", [x, y]) => computed(Arith::Round, x.clone(), y.clone(), self.ty(e)?)?,
            _ => {
                let all = DATE_PARTS.iter().copied().chain(["date", "last_day", "add_months", "add_years"]);
                let known = all.into_iter().find(|n| *n == name);
                let name = known.ok_or_else(|| format!("`{name}` is not written as Rust yet"))?;
                Ex::new(Kind::Date(name, args), self.ty(e)?, true)
            }
        })
    }

    fn aggregate(&mut self, e: &Expr, agg: &Aggregate) -> Lowered<Ex> {
        let list = self.expr(&agg.list)?;
        let Ty::List(of) = list.ty else { return Err("it goes through something that is no list".into()) };
        let var = agg.var.text.clone();
        self.locals.push((var.clone(), self.a.element(of)));
        let filter = agg.filter.as_ref().map(|f| self.expr(f)).transpose();
        let body = match (self.kind(e), &agg.body) {
            (Ok(kind), Some(b)) => self.conv(b, kind).map(Some),
            (Err(why), _) => Err(why),
            _ => Ok(None),
        };
        self.locals.pop();
        let (filter, mut body) = (filter?, body?);
        let func = agg.func.text.as_str();
        // What has to hold for an element to count at all: the filter, and for `any` the body too.
        let mut wanted = Vec::new();
        if let Some(f) = filter {
            conjuncts(f, &mut wanted);
        }
        if func == "any" {
            conjuncts(body.take().ok_or("`any` of nothing")?, &mut wanted);
        }
        let mut rows = Rows::of(var, list, of, &mut wanted);
        let wanted = wanted.into_iter().reduce(and);
        let fallible = rows.list.fallible
            || wanted.as_ref().is_some_and(|w| w.fallible)
            || body.as_ref().is_some_and(|b| b.fallible);
        let b = Box::new;
        Ok(match (func, body) {
            ("any", _) => {
                let holds = wanted.unwrap_or(Ex::new(Kind::Bool(true), Ty::Bool, false));
                rows.once(&holds);
                Ex::new(Kind::Any(rows, b(holds)), Ty::Bool, fallible)
            }
            ("all", Some(x)) => {
                let holds = match wanted {
                    Some(w) => or(not(w), x),
                    None => x,
                };
                rows.once(&holds);
                Ex::new(Kind::All(rows, b(holds)), Ty::Bool, fallible)
            }
            ("count", None) => Ex::new(Kind::Count(rows, wanted.map(b)), Ty::Int, fallible),
            ("sum", Some(x)) => {
                let ty = x.ty;
                Ex::new(Kind::Sum(rows, wanted.map(b), b(x)), ty, true)
            }
            _ => return Err(format!("`{func}` is not written as Rust yet")),
        })
    }

    fn list(&mut self, e: &Expr, elements: &[Element]) -> Lowered<Ex> {
        let mut parts = Vec::new();
        for el in elements {
            let over = match &el.over {
                None => None,
                Some((var, list)) => {
                    let list = self.expr(list)?;
                    let Ty::List(of) = list.ty else { return Err("it goes through something that is no list".into()) };
                    self.locals.push((var.text.clone(), self.a.element(of)));
                    Some((var.text.clone(), list, of))
                }
            };
            let keep = el.filter.as_ref().map(|f| self.expr(f)).transpose();
            let value = self.kind(&el.value).and_then(|kind| self.conv(&el.value, kind));
            if over.is_some() {
                self.locals.pop();
            }
            let (value, mut keep) = (value?, keep?);
            let over = over.map(|(var, list, of)| {
                let mut wanted = Vec::new();
                if let Some(k) = keep.take() {
                    conjuncts(k, &mut wanted);
                }
                let rows = Rows::of(var, list, of, &mut wanted);
                keep = wanted.into_iter().reduce(and);
                rows
            });
            parts.push(Part { value, over, keep });
        }
        let ty = self.ty(e)?;
        let mut all = Ex::new(Kind::List(parts), ty, false);
        all.fallible = all.children().iter().any(|x| x.fallible);
        Ok(all)
    }

    fn table(&mut self, e: &Expr, t: &Table) -> Lowered<Ex> {
        let kind = self.kind(e)?;
        let mut all = vec![&t.subject];
        all.extend(t.rows.iter().filter_map(|r| if let RowKey::UpTo(b) = &r.key { Some(b) } else { None }));
        let of = self.common(&all)?;
        let subject = self.conv(&t.subject, of)?;
        let otherwise = t.otherwise.as_ref().map(|o| self.conv(o, kind)).transpose()?;
        if let Ty::Enum(en) = subject.ty {
            let mut arms = Vec::new();
            for row in &t.rows {
                let RowKey::Value(p) = &row.key else { return Err("a row without a value".into()) };
                arms.push((self.target(p)?, self.conv(&row.value, kind)?));
            }
            let all = arms.len() >= values(self.a, en).len();
            let otherwise = otherwise.filter(|_| !all);
            if !all && otherwise.is_none() {
                return Err("its table leaves values out".into());
            }
            let ty = arms.iter().map(|(_, x)| x.ty).reduce(common).ok_or("an empty table")?;
            let fallible = subject.fallible
                || arms.iter().any(|(_, x)| x.fallible)
                || otherwise.as_ref().is_some_and(|x| x.fallible);
            return Ok(Ex::new(Kind::Match(Box::new(subject), arms, otherwise.map(Box::new)), ty, fallible));
        }
        let mut body = otherwise.ok_or("its table has no `otherwise`")?;
        for row in t.rows.iter().rev() {
            let RowKey::UpTo(bound) = &row.key else { return Err("a row without a bound".into()) };
            let bound = self.conv(bound, of)?;
            let fallible = subject.fallible || bound.fallible;
            let hit = Ex::new(Kind::Compare(BinOp::Le, Box::new(subject.clone()), Box::new(bound)), Ty::Bool, fallible);
            body = choose(hit, self.conv(&row.value, kind)?, body);
        }
        Ok(body)
    }
}

/// The two kinds of numbers: Lean's ℤ and ℚ.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Num {
    Whole,
    Fraction,
}

fn kind_of(t: Ty) -> Option<Num> {
    match t {
        Ty::Int | Ty::Date => Some(Num::Whole),
        Ty::Money | Ty::Decimal | Ty::Quantity(_) => Some(Num::Fraction),
        _ => None,
    }
}

/// Whether Rust computes a value of this type as a fraction; amounts of a unit are whole there.
pub fn is_fraction(t: Ty) -> bool {
    matches!(t, Ty::Money | Ty::Decimal)
}

fn neg(x: Ex) -> Ex {
    let ty = x.ty;
    match x.kind {
        Kind::Number(n) => Ex::new(Kind::Number(-n), ty, false),
        Kind::Fraction(n, text) if n.num() != i128::MIN && Rat::new(-n.num(), n.den()).is_some() => {
            let minus = Rat::new(-n.num(), n.den()).unwrap_or(n);
            Ex::new(Kind::Fraction(minus, format!("(-{text})")), ty, false)
        }
        _ => Ex::new(Kind::Neg(Box::new(x)), ty, true),
    }
}

fn cast(x: Ex) -> Ex {
    let fallible = x.fallible;
    Ex::new(Kind::Cast(Box::new(x)), Ty::Decimal, fallible)
}

/// A computation with a result of type `ty`, its operands as Rust computes them: whole for amounts of a unit, although
/// Lean has fractions there too.
fn computed(op: Arith, x: Ex, y: Ex, ty: Ty) -> Lowered<Ex> {
    let operand = |x: Ex| match (ty, x.ty, x.kind) {
        (Ty::Quantity(_), Ty::Decimal, Kind::Cast(x)) => Ok(*x),
        (Ty::Quantity(_), Ty::Decimal, Kind::Fraction(n, _)) if n.den() == 1 => {
            Ok(Ex::new(Kind::Number(n.num()), Ty::Int, false))
        }
        (Ty::Quantity(_), Ty::Decimal, _) => Err("it computes a fraction of a unit".to_string()),
        (Ty::Money | Ty::Decimal, Ty::Quantity(q), kind) => Ok(cast(Ex::new(kind, Ty::Quantity(q), x.fallible))),
        (_, t, kind) => Ok(Ex::new(kind, t, x.fallible)),
    };
    if matches!(ty, Ty::Quantity(_)) && !matches!(op, Arith::Add | Arith::Sub | Arith::Mul) {
        return Err("it divides or rounds an amount of a unit, which may give a fraction".into());
    }
    let (x, y) = (operand(x)?, operand(y)?);
    Ok(Ex::new(Kind::Arith(op, Box::new(x), Box::new(y)), ty, true))
}

/// The value of a rule or input of type `ty`.
fn typed(mut x: Ex, ty: Ty) -> Ex {
    x.ty = ty;
    x
}

/// Why amounts of a unit are more than names that are the same or not; none if the rules only compare them so.
pub fn computed_with(program: &Program, unit: usize) -> Option<(usize, &'static str)> {
    let is = |e: &Ex| e.ty == Ty::Quantity(unit);
    program.rules.iter().find_map(|r| {
        let mut why = None;
        r.body.visit(&mut |e| {
            let found = match &e.kind {
                Kind::Number(_) if is(e) => Some("writes one as a number"),
                Kind::Arith(..) | Kind::Neg(_) | Kind::Abs(_) | Kind::Sum(..) if is(e) => Some("computes with them"),
                Kind::Arith(_, x, y) if is(x) || is(y) => Some("computes with them"),
                Kind::Cast(x) if is(x) => Some("computes with them"),
                Kind::Least(..) | Kind::Greatest(..) if is(e) => Some("orders them"),
                Kind::Compare(op, x, _) if is(x) && !matches!(op, BinOp::Eq | BinOp::Ne) => Some("orders them"),
                _ => None,
            };
            why = why.or(found);
        });
        why.map(|w| (r.sym, w))
    })
}

/// The fields of a record, in order.
pub fn fields(a: &Analysis, record: usize) -> Vec<usize> {
    (0..a.symbols.len()).filter(|&f| a.symbols[f].kind == SymKind::Field && a.parent(f) == Some(record)).collect()
}

/// The values of an enumeration, in order.
pub fn values(a: &Analysis, en: usize) -> Vec<usize> {
    (0..a.symbols.len()).filter(|&v| a.symbols[v].kind == SymKind::Value && a.parent(v) == Some(en)).collect()
}

fn not(x: Ex) -> Ex {
    let f = x.fallible;
    Ex::new(Kind::Not(Box::new(x)), Ty::Bool, f)
}

fn and(x: Ex, y: Ex) -> Ex {
    let f = x.fallible || y.fallible;
    Ex::new(Kind::And(Box::new(x), Box::new(y)), Ty::Bool, f)
}

fn or(x: Ex, y: Ex) -> Ex {
    let f = x.fallible || y.fallible;
    Ex::new(Kind::Or(Box::new(x), Box::new(y)), Ty::Bool, f)
}

/// The type of what is one or the other, where one may be the empty list.
fn common(x: Ty, y: Ty) -> Ty {
    if x == Ty::Nil { y } else { x }
}

/// Whether a value of this type is held by what it is part of, rather than copied.
pub fn is_large(t: Ty) -> bool {
    matches!(t, Ty::Record(_) | Ty::List(_) | Ty::Nil)
}

fn choose(c: Ex, x: Ex, y: Ex) -> Ex {
    let (f, ty) = (c.fallible || x.fallible || y.fallible, common(x.ty, y.ty));
    Ex::new(Kind::If(Box::new(c), Box::new(x), Box::new(y)), ty, f)
}

fn conjuncts(e: Ex, out: &mut Vec<Ex>) {
    match e.kind {
        Kind::And(x, y) => {
            conjuncts(*x, out);
            conjuncts(*y, out);
        }
        _ => out.push(e),
    }
}

/// The fields of `var` an expression depends on; false if it depends on more than fields that are plain values.
fn depends(e: &Ex, var: &str, fields: &mut BTreeSet<usize>) -> bool {
    match &e.kind {
        Kind::Var(v) => v != var,
        Kind::Field(x, f) if matches!(&x.kind, Kind::Var(v) if v == var) => {
            fields.insert(*f);
            !is_large(e.ty)
        }
        Kind::List(parts) if parts.iter().any(|p| p.over.as_ref().is_some_and(|r| r.var == var)) => false,
        // An aggregate inside with a variable of the same name: not worth telling apart.
        Kind::Any(r, _) | Kind::All(r, _) | Kind::Count(r, _) | Kind::Sum(r, ..) if r.var == var => false,
        _ => e.children().into_iter().all(|c| depends(c, var, fields)),
    }
}

/// `var.field == value` where the value is the same for every element and cannot fail.
fn join(e: &Ex, var: &str) -> Option<Join> {
    let Kind::Compare(BinOp::Eq, x, y) = &e.kind else { return None };
    let field = |e: &Ex| match &e.kind {
        Kind::Field(base, f) if matches!(&base.kind, Kind::Var(v) if v == var) => Some(*f),
        _ => None,
    };
    // Of truth values and enumerations there are too few for an index to help.
    if matches!(x.ty, Ty::Bool | Ty::Enum(_)) {
        return None;
    }
    let fixed = |e: &Ex| !e.fallible && !e.mentions(var);
    match (field(x), field(y)) {
        (Some(field), _) if fixed(y) => Some(Join { field, value: y.clone(), turned: false }),
        (_, Some(field)) if fixed(x) => Some(Join { field, value: x.clone(), turned: true }),
        _ => None,
    }
}
