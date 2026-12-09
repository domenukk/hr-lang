//! Logical Terms, Types, and Propositions for the Interactive Theorem Prover (ITP).

use alloc::{boxed::Box, string::String, vec::Vec};
use core::fmt;

/// Logical types supported by the ITP domain.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum LogicalType {
    Nat,
    Address,
    Permission,
    PageTable,
    Boolean,
    Custom(String),
}

impl fmt::Display for LogicalType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nat => write!(f, "Nat"),
            Self::Address => write!(f, "Addr"),
            Self::Permission => write!(f, "Perm"),
            Self::PageTable => write!(f, "Table"),
            Self::Boolean => write!(f, "Bool"),
            Self::Custom(name) => write!(f, "{name}"),
        }
    }
}

/// First-order terms for arithmetic, addresses, and functions.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Term {
    /// Variable identified by name (e.g. "ipa", "pa", "perm")
    Var(String),
    /// Constant literal value (64-bit integer / address)
    Const(u64),
    /// Named constant symbol (e.g. "L1_BASE", "L1_LIMIT", "L0_HYP_BASE")
    Symbol(String),
    /// Function application: f(t1, t2, ...)
    App(String, Vec<Self>),
    /// Arithmetic addition: t1 + t2
    Add(Box<Self>, Box<Self>),
    /// Arithmetic subtraction: t1 - t2
    Sub(Box<Self>, Box<Self>),
    /// Bitwise AND: t1 & t2
    BitAnd(Box<Self>, Box<Self>),
}

impl Term {
    /// Construct a variable term.
    pub fn var(name: impl Into<String>) -> Self {
        Self::Var(name.into())
    }

    /// Construct a constant value.
    pub const fn val(v: u64) -> Self {
        Self::Const(v)
    }

    /// Construct a symbolic constant.
    pub fn sym(name: impl Into<String>) -> Self {
        Self::Symbol(name.into())
    }

    /// Construct a function application term.
    pub fn app(fn_name: impl Into<String>, args: Vec<Self>) -> Self {
        Self::App(fn_name.into(), args)
    }

    /// Collects all variable names occurring in this term.
    pub fn free_vars(&self) -> crate::rustc_hash::FxHashSet<String> {
        let mut out = crate::rustc_hash::FxHashSet::default();
        self.collect_vars(&mut out);
        out
    }

    fn collect_vars(&self, out: &mut crate::rustc_hash::FxHashSet<String>) {
        match self {
            Self::Var(v) => {
                out.insert(v.clone());
            }
            Self::Const(_) | Self::Symbol(_) => {}
            Self::App(_, args) => {
                for a in args {
                    a.collect_vars(out);
                }
            }
            Self::Add(l, r) | Self::Sub(l, r) | Self::BitAnd(l, r) => {
                l.collect_vars(out);
                r.collect_vars(out);
            }
        }
    }

    /// Substitute all occurrences of `var_name` with `replacement`.
    pub fn substitute(&self, var_name: &str, replacement: &Self) -> Self {
        match self {
            Self::Var(v) if v == var_name => replacement.clone(),
            Self::Var(_) | Self::Const(_) | Self::Symbol(_) => self.clone(),
            Self::App(name, args) => Self::App(
                name.clone(),
                args.iter()
                    .map(|a| a.substitute(var_name, replacement))
                    .collect(),
            ),
            Self::Add(lhs, rhs) => Self::Add(
                Box::new(lhs.substitute(var_name, replacement)),
                Box::new(rhs.substitute(var_name, replacement)),
            ),
            Self::Sub(lhs, rhs) => Self::Sub(
                Box::new(lhs.substitute(var_name, replacement)),
                Box::new(rhs.substitute(var_name, replacement)),
            ),
            Self::BitAnd(lhs, rhs) => Self::BitAnd(
                Box::new(lhs.substitute(var_name, replacement)),
                Box::new(rhs.substitute(var_name, replacement)),
            ),
        }
    }
}

impl fmt::Display for Term {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Var(v) => write!(f, "{v}"),
            Self::Const(c) => write!(f, "{c:#x}"),
            Self::Symbol(s) => write!(f, "{s}"),
            Self::App(name, args) => {
                write!(f, "{name}(")?;
                for (i, arg) in args.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{arg}")?;
                }
                write!(f, ")")
            }
            Self::Add(lhs, rhs) => write!(f, "({lhs} + {rhs})"),
            Self::Sub(lhs, rhs) => write!(f, "({lhs} - {rhs})"),
            Self::BitAnd(lhs, rhs) => write!(f, "({lhs} & {rhs})"),
        }
    }
}

/// Logical propositions in the interactive theorem proving engine.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Prop {
    /// True constant
    True,
    /// False / Contradiction constant
    False,
    /// Equality: t1 = t2
    Eq(Term, Term),
    /// Inequality: t1 != t2
    Ne(Term, Term),
    /// Less than or equal: t1 <= t2
    Le(Term, Term),
    /// Less than: t1 < t2
    Lt(Term, Term),
    /// Greater than or equal: t1 >= t2
    Ge(Term, Term),
    /// Greater than: t1 > t2
    Gt(Term, Term),
    /// Conjunction: P /\ Q
    And(Box<Self>, Box<Self>),
    /// Disjunction: P \/ Q
    Or(Box<Self>, Box<Self>),
    /// Negation: ~P
    Not(Box<Self>),
    /// Implication: P => Q
    Implies(Box<Self>, Box<Self>),
    /// Bi-implication: P <=> Q
    Iff(Box<Self>, Box<Self>),
    /// Universal quantification: forall (x : T), P
    Forall(String, LogicalType, Box<Self>),
    /// Existential quantification: exists (x : T), P
    Exists(String, LogicalType, Box<Self>),
    /// Named predicate over terms, e.g. InBounds(pa, base, limit)
    Predicate(String, Vec<Term>),
}

impl Prop {
    /// Create conjunction: P /\ Q
    pub fn and(self, other: Self) -> Self {
        Self::And(Box::new(self), Box::new(other))
    }

    /// Create disjunction: P \/ Q
    pub fn or(self, other: Self) -> Self {
        Self::Or(Box::new(self), Box::new(other))
    }

    /// Create implication: P => Q
    pub fn implies(self, other: Self) -> Self {
        Self::Implies(Box::new(self), Box::new(other))
    }

    /// Create equality proposition: lhs = rhs
    pub const fn eq(lhs: Term, rhs: Term) -> Self {
        Self::Eq(lhs, rhs)
    }

    /// Create predicate proposition: name(args...)
    pub fn predicate(name: impl Into<String>, args: Vec<Term>) -> Self {
        Self::Predicate(name.into(), args)
    }

    /// Collects all free (unbound) variable names occurring in this proposition.
    pub fn free_vars(&self) -> crate::rustc_hash::FxHashSet<String> {
        let mut out = crate::rustc_hash::FxHashSet::default();
        self.collect_free_vars(&mut out);
        out
    }

    fn collect_free_vars(&self, out: &mut crate::rustc_hash::FxHashSet<String>) {
        match self {
            Self::True | Self::False => {}
            Self::Eq(l, r)
            | Self::Ne(l, r)
            | Self::Le(l, r)
            | Self::Lt(l, r)
            | Self::Ge(l, r)
            | Self::Gt(l, r) => {
                l.collect_vars(out);
                r.collect_vars(out);
            }
            Self::And(l, r) | Self::Or(l, r) | Self::Implies(l, r) | Self::Iff(l, r) => {
                l.collect_free_vars(out);
                r.collect_free_vars(out);
            }
            Self::Not(inner) => inner.collect_free_vars(out),
            Self::Forall(param, _, body) | Self::Exists(param, _, body) => {
                let mut inner_fvs = body.free_vars();
                inner_fvs.remove(param);
                out.extend(inner_fvs);
            }
            Self::Predicate(_, args) => {
                for a in args {
                    a.collect_vars(out);
                }
            }
        }
    }

    fn fresh_bound_var(
        base: &str,
        avoid_a: &crate::rustc_hash::FxHashSet<String>,
        avoid_b: &crate::rustc_hash::FxHashSet<String>,
        avoid_name: &str,
    ) -> String {
        let mut idx: usize = 0;
        loop {
            let cand = alloc::format!("{base}_{idx}");
            if cand != avoid_name && !avoid_a.contains(&cand) && !avoid_b.contains(&cand) {
                return cand;
            }
            idx += 1;
        }
    }

    /// Capture-avoiding substitution of free variable `var_name` with `replacement`.
    pub fn substitute(&self, var_name: &str, replacement: &Term) -> Self {
        match self {
            Self::True => Self::True,
            Self::False => Self::False,
            Self::Eq(lhs, rhs) => Self::Eq(
                lhs.substitute(var_name, replacement),
                rhs.substitute(var_name, replacement),
            ),
            Self::Ne(lhs, rhs) => Self::Ne(
                lhs.substitute(var_name, replacement),
                rhs.substitute(var_name, replacement),
            ),
            Self::Le(lhs, rhs) => Self::Le(
                lhs.substitute(var_name, replacement),
                rhs.substitute(var_name, replacement),
            ),
            Self::Lt(lhs, rhs) => Self::Lt(
                lhs.substitute(var_name, replacement),
                rhs.substitute(var_name, replacement),
            ),
            Self::Ge(lhs, rhs) => Self::Ge(
                lhs.substitute(var_name, replacement),
                rhs.substitute(var_name, replacement),
            ),
            Self::Gt(lhs, rhs) => Self::Gt(
                lhs.substitute(var_name, replacement),
                rhs.substitute(var_name, replacement),
            ),
            Self::And(lhs, rhs) => Self::And(
                Box::new(lhs.substitute(var_name, replacement)),
                Box::new(rhs.substitute(var_name, replacement)),
            ),
            Self::Or(lhs, rhs) => Self::Or(
                Box::new(lhs.substitute(var_name, replacement)),
                Box::new(rhs.substitute(var_name, replacement)),
            ),
            Self::Not(inner) => Self::Not(Box::new(inner.substitute(var_name, replacement))),
            Self::Implies(lhs, rhs) => Self::Implies(
                Box::new(lhs.substitute(var_name, replacement)),
                Box::new(rhs.substitute(var_name, replacement)),
            ),
            Self::Iff(lhs, rhs) => Self::Iff(
                Box::new(lhs.substitute(var_name, replacement)),
                Box::new(rhs.substitute(var_name, replacement)),
            ),
            Self::Forall(param, ty, body) => {
                if param == var_name {
                    self.clone()
                } else {
                    let repl_fvs = replacement.free_vars();
                    let body_fvs = body.free_vars();
                    if repl_fvs.contains(param) && body_fvs.contains(var_name) {
                        let fresh = Self::fresh_bound_var(param, &body_fvs, &repl_fvs, var_name);
                        let renamed = body.substitute(param, &Term::var(&fresh));
                        Self::Forall(
                            fresh,
                            ty.clone(),
                            Box::new(renamed.substitute(var_name, replacement)),
                        )
                    } else {
                        Self::Forall(
                            param.clone(),
                            ty.clone(),
                            Box::new(body.substitute(var_name, replacement)),
                        )
                    }
                }
            }
            Self::Exists(param, ty, body) => {
                if param == var_name {
                    self.clone()
                } else {
                    let repl_fvs = replacement.free_vars();
                    let body_fvs = body.free_vars();
                    if repl_fvs.contains(param) && body_fvs.contains(var_name) {
                        let fresh = Self::fresh_bound_var(param, &body_fvs, &repl_fvs, var_name);
                        let renamed = body.substitute(param, &Term::var(&fresh));
                        Self::Exists(
                            fresh,
                            ty.clone(),
                            Box::new(renamed.substitute(var_name, replacement)),
                        )
                    } else {
                        Self::Exists(
                            param.clone(),
                            ty.clone(),
                            Box::new(body.substitute(var_name, replacement)),
                        )
                    }
                }
            }
            Self::Predicate(name, args) => Self::Predicate(
                name.clone(),
                args.iter()
                    .map(|a| a.substitute(var_name, replacement))
                    .collect(),
            ),
        }
    }
}

impl fmt::Display for Prop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::True => write!(f, "True"),
            Self::False => write!(f, "False"),
            Self::Eq(lhs, rhs) => write!(f, "({lhs} = {rhs})"),
            Self::Ne(lhs, rhs) => write!(f, "({lhs} != {rhs})"),
            Self::Le(lhs, rhs) => write!(f, "({lhs} <= {rhs})"),
            Self::Lt(lhs, rhs) => write!(f, "({lhs} < {rhs})"),
            Self::Ge(lhs, rhs) => write!(f, "({lhs} >= {rhs})"),
            Self::Gt(lhs, rhs) => write!(f, "({lhs} > {rhs})"),
            Self::And(lhs, rhs) => write!(f, "({lhs} /\\ {rhs})"),
            Self::Or(lhs, rhs) => write!(f, "({lhs} \\/ {rhs})"),
            Self::Not(inner) => write!(f, "~{inner}"),
            Self::Implies(lhs, rhs) => write!(f, "({lhs} => {rhs})"),
            Self::Iff(lhs, rhs) => write!(f, "({lhs} <=> {rhs})"),
            Self::Forall(v, ty, body) => write!(f, "(forall {v} : {ty}, {body})"),
            Self::Exists(v, ty, body) => write!(f, "(exists {v} : {ty}, {body})"),
            Self::Predicate(name, args) => {
                write!(f, "{name}(")?;
                for (i, arg) in args.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{arg}")?;
                }
                write!(f, ")")
            }
        }
    }
}
