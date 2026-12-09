//! Zero-dependency regular expression engine for standalone `hr-runtime` builds.
//!
//! Supports `.`, `^`, `$`, `\d`, `\D`, `\w`, `\W`, `\s`, `\S`, character classes `[a-z0-9_]`
//! and `[^...]`, grouping `(...)`, alternation `|`, and quantifiers `*`, `+`, `?`, `{n,m}`.

use std::fmt;

use rustc_hash::{FxHashMap, FxHashSet};

/// Maximum nested group depth `( ... )` accepted by the standalone regex parser.
const MAX_PARSE_DEPTH: usize = 64;
/// Default backtracking / state-expansion step budget per `find_spans` call.
const MAX_EVAL_STEPS: usize = 250_000;
/// Hard ceiling on step budget even for very large inputs to prevent ReDoS freezes.
const MAX_EVAL_STEPS_HARD_CAP: usize = 4_000_000;
/// Step budget multiplier per input character for linear scans of large texts.
const EVAL_STEPS_PER_CHAR: usize = 16;
/// Maximum memoized `(node_id, pos)` entries retained per `find_spans` call.
const MAX_MEMO_ENTRIES: usize = 65_536;
/// Upper bound on initial pre-reserved repetition layer vector capacity.
const MAX_INITIAL_LAYER_CAP: usize = 64;

#[derive(Debug, Clone)]
pub struct RegexError(String);

impl fmt::Display for RegexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Debug, Clone)]
enum Node {
    Empty,
    AnchorStart,
    AnchorEnd,
    AnyChar,
    Literal(char),
    Digit(bool),
    Word(bool),
    Space(bool),
    CharClass {
        negated: bool,
        ranges: Vec<(char, char)>,
        classes: Vec<ClassKind>,
    },
    Seq(Vec<usize>),
    Alt(Vec<usize>),
    Repeat {
        inner: usize,
        min: usize,
        max: Option<usize>,
    },
}

#[derive(Debug, Clone, Copy)]
enum ClassKind {
    Digit(bool),
    Word(bool),
    Space(bool),
}

impl ClassKind {
    fn matches(self, c: char) -> bool {
        match self {
            ClassKind::Digit(pos) => (c.is_ascii_digit()) == pos,
            ClassKind::Word(pos) => (c.is_ascii_alphanumeric() || c == '_') == pos,
            ClassKind::Space(pos) => (c.is_ascii_whitespace()) == pos,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Regex {
    nodes: Vec<Node>,
    root: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct Match<'a> {
    text: &'a str,
}

impl<'a> Match<'a> {
    pub fn as_str(&self) -> &'a str {
        self.text
    }
}

struct Parser<'a> {
    chars: &'a [char],
    pos: usize,
    depth: usize,
    nodes: Vec<Node>,
}

impl<'a> Parser<'a> {
    fn new(chars: &'a [char]) -> Self {
        Self {
            chars,
            pos: 0,
            depth: 0,
            nodes: Vec::new(),
        }
    }

    fn push_node(&mut self, node: Node) -> usize {
        let id = self.nodes.len();
        self.nodes.push(node);
        id
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn next(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += 1;
        Some(ch)
    }

    fn parse_alt(&mut self, in_group: bool) -> Result<usize, RegexError> {
        let first = self.parse_seq(in_group)?;
        if self.peek() != Some('|') {
            return Ok(first);
        }
        let mut branches = vec![first];
        while self.peek() == Some('|') {
            self.next();
            branches.push(self.parse_seq(in_group)?);
        }
        Ok(self.push_node(Node::Alt(branches)))
    }

    fn parse_seq(&mut self, in_group: bool) -> Result<usize, RegexError> {
        let mut items = Vec::new();
        while let Some(ch) = self.peek() {
            if ch == '|' || (in_group && ch == ')') {
                break;
            }
            if !in_group && ch == ')' {
                return Err(RegexError("unmatched ')'".to_string()));
            }
            let atom = self.parse_atom()?;
            let quantified = self.parse_quantifier(atom)?;
            items.push(quantified);
        }
        match items.len() {
            0 => Ok(self.push_node(Node::Empty)),
            1 => Ok(items[0]),
            _ => Ok(self.push_node(Node::Seq(items))),
        }
    }

    fn parse_atom(&mut self) -> Result<usize, RegexError> {
        let ch = self
            .next()
            .ok_or_else(|| RegexError("unexpected end of pattern".to_string()))?;
        match ch {
            '^' => Ok(self.push_node(Node::AnchorStart)),
            '$' => Ok(self.push_node(Node::AnchorEnd)),
            '.' => Ok(self.push_node(Node::AnyChar)),
            '(' => {
                if self.depth >= MAX_PARSE_DEPTH {
                    return Err(RegexError(format!(
                        "regex group nesting exceeds maximum depth of {MAX_PARSE_DEPTH}"
                    )));
                }
                if self.peek() == Some('?') {
                    self.next();
                    if self.peek() == Some(':') {
                        self.next();
                    }
                }
                self.depth += 1;
                let inner_res = self.parse_alt(true);
                self.depth -= 1;
                let inner = inner_res?;
                if self.next() != Some(')') {
                    return Err(RegexError("unclosed '('".to_string()));
                }
                Ok(inner)
            }
            '[' => self.parse_char_class(),
            '\\' => {
                let esc = self
                    .next()
                    .ok_or_else(|| RegexError("trailing '\\'".to_string()))?;
                let node = match esc {
                    'd' => Node::Digit(true),
                    'D' => Node::Digit(false),
                    'w' => Node::Word(true),
                    'W' => Node::Word(false),
                    's' => Node::Space(true),
                    'S' => Node::Space(false),
                    'n' => Node::Literal('\n'),
                    'r' => Node::Literal('\r'),
                    't' => Node::Literal('\t'),
                    other => Node::Literal(other),
                };
                Ok(self.push_node(node))
            }
            '*' | '+' | '?' => Err(RegexError(format!("nothing to repeat before '{ch}'"))),
            other => Ok(self.push_node(Node::Literal(other))),
        }
    }

    fn parse_char_class(&mut self) -> Result<usize, RegexError> {
        let negated = if self.peek() == Some('^') {
            self.next();
            true
        } else {
            false
        };
        let mut ranges = Vec::new();
        let mut classes = Vec::new();
        let mut first = true;
        while let Some(ch) = self.next() {
            if ch == ']' && !first {
                return Ok(self.push_node(Node::CharClass {
                    negated,
                    ranges,
                    classes,
                }));
            }
            first = false;
            if ch == '\\' {
                let esc = self
                    .next()
                    .ok_or_else(|| RegexError("unclosed '[' after '\\'".to_string()))?;
                match esc {
                    'd' => classes.push(ClassKind::Digit(true)),
                    'D' => classes.push(ClassKind::Digit(false)),
                    'w' => classes.push(ClassKind::Word(true)),
                    'W' => classes.push(ClassKind::Word(false)),
                    's' => classes.push(ClassKind::Space(true)),
                    'S' => classes.push(ClassKind::Space(false)),
                    'n' => ranges.push(('\n', '\n')),
                    'r' => ranges.push(('\r', '\r')),
                    't' => ranges.push(('\t', '\t')),
                    other => ranges.push((other, other)),
                }
            } else if self.peek() == Some('-') && self.chars.get(self.pos + 1) != Some(&']') {
                self.next();
                let end = self
                    .next()
                    .ok_or_else(|| RegexError("unclosed character range".to_string()))?;
                ranges.push((ch, end));
            } else {
                ranges.push((ch, ch));
            }
        }
        Err(RegexError("unclosed '['".to_string()))
    }

    fn parse_quantifier(&mut self, inner: usize) -> Result<usize, RegexError> {
        match self.peek() {
            Some('*') => {
                self.next();
                Ok(self.push_node(Node::Repeat {
                    inner,
                    min: 0,
                    max: None,
                }))
            }
            Some('+') => {
                self.next();
                Ok(self.push_node(Node::Repeat {
                    inner,
                    min: 1,
                    max: None,
                }))
            }
            Some('?') => {
                self.next();
                Ok(self.push_node(Node::Repeat {
                    inner,
                    min: 0,
                    max: Some(1),
                }))
            }
            Some('{') => {
                let saved = self.pos;
                self.next();
                if let Some((min, max)) = self.try_parse_braces() {
                    Ok(self.push_node(Node::Repeat { inner, min, max }))
                } else {
                    self.pos = saved;
                    Ok(inner)
                }
            }
            _ => Ok(inner),
        }
    }

    fn parse_quantifier_bound(raw: &str) -> Option<usize> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        match trimmed.parse::<usize>() {
            Ok(n) => Some(n),
            Err(err) => {
                eprintln!("[HR-Runtime] regex quantifier bound overflow '{trimmed}': {err}");
                None
            }
        }
    }

    fn try_parse_braces(&mut self) -> Option<(usize, Option<usize>)> {
        let mut s = String::new();
        while let Some(c) = self.peek() {
            self.next();
            if c == '}' {
                if let Some((a, b)) = s.split_once(',') {
                    let min = Self::parse_quantifier_bound(a)?;
                    let max = if b.trim().is_empty() {
                        None
                    } else {
                        Some(Self::parse_quantifier_bound(b)?)
                    };
                    return Some((min, max));
                }
                let exact = Self::parse_quantifier_bound(&s)?;
                return Some((exact, Some(exact)));
            }
            s.push(c);
        }
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct EvalKey {
    node_id: usize,
    pos: usize,
}

struct EvalCtx {
    memo: FxHashMap<EvalKey, Vec<usize>>,
    steps_left: usize,
}

impl EvalCtx {
    fn new(char_len: usize) -> Self {
        let budget = MAX_EVAL_STEPS
            .max(char_len.saturating_mul(EVAL_STEPS_PER_CHAR))
            .min(MAX_EVAL_STEPS_HARD_CAP);
        Self {
            memo: FxHashMap::default(),
            steps_left: budget,
        }
    }

    #[inline(always)]
    fn consume_step(&mut self) -> bool {
        if self.steps_left == 0 {
            return false;
        }
        self.steps_left -= 1;
        true
    }
}

fn eval_node(
    nodes: &[Node],
    node_id: usize,
    chars: &[char],
    idx: usize,
    ctx: &mut EvalCtx,
) -> Vec<usize> {
    if !ctx.consume_step() {
        return Vec::new();
    }
    match &nodes[node_id] {
        Node::Empty => return vec![idx],
        Node::AnchorStart => {
            return if idx == 0 { vec![idx] } else { Vec::new() };
        }
        Node::AnchorEnd => {
            return if idx == chars.len() {
                vec![idx]
            } else {
                Vec::new()
            };
        }
        Node::AnyChar => {
            if let Some(&c) = chars.get(idx) {
                if c != '\n' {
                    return vec![idx + 1];
                }
            }
            return Vec::new();
        }
        Node::Literal(expected) => {
            return if chars.get(idx) == Some(expected) {
                vec![idx + 1]
            } else {
                Vec::new()
            };
        }
        Node::Digit(pos) => {
            if let Some(&c) = chars.get(idx) {
                if c.is_ascii_digit() == *pos {
                    return vec![idx + 1];
                }
            }
            return Vec::new();
        }
        Node::Word(pos) => {
            if let Some(&c) = chars.get(idx) {
                if (c.is_ascii_alphanumeric() || c == '_') == *pos {
                    return vec![idx + 1];
                }
            }
            return Vec::new();
        }
        Node::Space(pos) => {
            if let Some(&c) = chars.get(idx) {
                if c.is_ascii_whitespace() == *pos {
                    return vec![idx + 1];
                }
            }
            return Vec::new();
        }
        Node::CharClass {
            negated,
            ranges,
            classes,
        } => {
            if let Some(&c) = chars.get(idx) {
                let in_range = ranges.iter().any(|&(lo, hi)| c >= lo && c <= hi);
                let in_class = classes.iter().any(|k| k.matches(c));
                if (in_range || in_class) != *negated {
                    return vec![idx + 1];
                }
            }
            return Vec::new();
        }
        Node::Seq(_) | Node::Alt(_) | Node::Repeat { .. } => {}
    }

    let key = EvalKey { node_id, pos: idx };
    if let Some(cached) = ctx.memo.get(&key) {
        return cached.clone();
    }

    let result = match &nodes[node_id] {
        Node::Seq(items) => {
            let mut positions = vec![idx];
            for &item_id in items {
                let mut next_positions = Vec::new();
                let mut seen = FxHashSet::default();
                for p in positions {
                    if !ctx.consume_step() {
                        return Vec::new();
                    }
                    for np in eval_node(nodes, item_id, chars, p, ctx) {
                        if seen.insert(np) {
                            next_positions.push(np);
                        }
                    }
                }
                positions = next_positions;
                if positions.is_empty() || ctx.steps_left == 0 {
                    break;
                }
            }
            positions
        }
        Node::Alt(branches) => {
            let mut out = Vec::new();
            let mut seen = FxHashSet::default();
            for &branch_id in branches {
                if !ctx.consume_step() {
                    return Vec::new();
                }
                for p in eval_node(nodes, branch_id, chars, idx, ctx) {
                    if seen.insert(p) {
                        out.push(p);
                    }
                }
            }
            out
        }
        Node::Repeat { inner, min, max } => {
            eval_repeat_iter(nodes, *inner, chars, idx, *min, *max, ctx)
        }
        _ => Vec::new(),
    };

    if ctx.steps_left > 0 && ctx.memo.len() < MAX_MEMO_ENTRIES {
        ctx.memo.insert(key, result.clone());
    }
    result
}

fn eval_repeat_iter(
    nodes: &[Node],
    inner: usize,
    chars: &[char],
    start_idx: usize,
    min: usize,
    max: Option<usize>,
    ctx: &mut EvalCtx,
) -> Vec<usize> {
    if let Some(m) = max {
        if m < min {
            return Vec::new();
        }
    }

    // Apply `min` mandatory repetitions iteratively.
    let mut frontier = vec![start_idx];
    for _ in 0..min {
        let mut next_frontier = Vec::new();
        let mut seen = FxHashSet::default();
        for p in frontier {
            if !ctx.consume_step() {
                return Vec::new();
            }
            for np in eval_node(nodes, inner, chars, p, ctx) {
                if seen.insert(np) {
                    next_frontier.push(np);
                }
            }
        }
        frontier = next_frontier;
        if frontier.is_empty() || ctx.steps_left == 0 {
            return Vec::new();
        }
    }

    if let Some(max_count) = max {
        let extra = max_count - min;
        let mut layers: Vec<Vec<usize>> = Vec::with_capacity(extra.min(MAX_INITIAL_LAYER_CAP) + 1);
        layers.push(frontier);
        for _ in 0..extra {
            let mut next_layer = Vec::new();
            let mut seen = FxHashSet::default();
            if let Some(prev) = layers.last() {
                for &p in prev {
                    if !ctx.consume_step() {
                        return Vec::new();
                    }
                    for np in eval_node(nodes, inner, chars, p, ctx) {
                        if np > p && seen.insert(np) {
                            next_layer.push(np);
                        }
                    }
                }
            }
            if next_layer.is_empty() || ctx.steps_left == 0 {
                break;
            }
            layers.push(next_layer);
        }
        let mut out = Vec::new();
        let mut dedup = FxHashSet::default();
        for layer in layers.into_iter().rev() {
            for p in layer {
                if dedup.insert(p) {
                    out.push(p);
                }
            }
        }
        return out;
    }

    // Unbounded repetition: DAG reachability over positions (`np > p`), each position visited once.
    let mut seen: FxHashSet<usize> = frontier.iter().copied().collect();
    let mut worklist = frontier;
    while let Some(p) = worklist.pop() {
        if !ctx.consume_step() {
            return Vec::new();
        }
        for np in eval_node(nodes, inner, chars, p, ctx) {
            if np > p && seen.insert(np) {
                worklist.push(np);
            }
        }
    }
    let mut out: Vec<usize> = seen.into_iter().collect();
    out.sort_unstable_by(|a, b| b.cmp(a));
    out
}

impl Regex {
    pub fn new(pattern: &str) -> Result<Self, RegexError> {
        let chars: Vec<char> = pattern.chars().collect();
        let mut parser = Parser::new(&chars);
        let root = parser.parse_alt(false)?;
        Ok(Self {
            nodes: parser.nodes,
            root,
        })
    }

    fn find_spans(&self, text: &str) -> Vec<(usize, usize)> {
        let chars: Vec<(usize, char)> = text.char_indices().collect();
        let only_chars: Vec<char> = chars.iter().map(|&(_, c)| c).collect();
        let byte_at = |char_idx: usize| -> usize {
            if char_idx >= chars.len() {
                text.len()
            } else {
                chars[char_idx].0
            }
        };
        let mut ctx = EvalCtx::new(only_chars.len());
        let mut spans = Vec::new();
        let mut start = 0;
        while start <= only_chars.len() && ctx.steps_left > 0 {
            let ends = eval_node(&self.nodes, self.root, &only_chars, start, &mut ctx);
            if let Some(&best_end) = ends.first() {
                spans.push((byte_at(start), byte_at(best_end)));
                if best_end > start {
                    start = best_end;
                } else {
                    start += 1;
                }
            } else {
                start += 1;
            }
        }
        spans
    }

    pub fn is_match(&self, text: &str) -> bool {
        !self.find_spans(text).is_empty()
    }

    pub fn find_iter<'a>(&self, text: &'a str) -> std::vec::IntoIter<Match<'a>> {
        self.find_spans(text)
            .into_iter()
            .map(|(s, e)| Match { text: &text[s..e] })
            .collect::<Vec<_>>()
            .into_iter()
    }

    pub fn replace(&self, text: &str, rep: &str) -> String {
        let spans = self.find_spans(text);
        if let Some(&(s, e)) = spans.first() {
            let mut out = String::with_capacity(text.len() + rep.len());
            out.push_str(&text[..s]);
            out.push_str(rep);
            out.push_str(&text[e..]);
            out
        } else {
            text.to_string()
        }
    }

    pub fn replace_all(&self, text: &str, rep: &str) -> String {
        let spans = self.find_spans(text);
        if spans.is_empty() {
            return text.to_string();
        }
        let mut out = String::with_capacity(text.len() + rep.len() * spans.len());
        let mut last = 0;
        for (s, e) in spans {
            out.push_str(&text[last..s]);
            out.push_str(rep);
            last = e;
        }
        out.push_str(&text[last..]);
        out
    }

    pub fn split<'a>(&self, text: &'a str) -> std::vec::IntoIter<&'a str> {
        let spans = self.find_spans(text);
        let mut parts = Vec::new();
        let mut last = 0;
        for (s, e) in spans {
            parts.push(&text[last..s]);
            last = e;
        }
        parts.push(&text[last..]);
        parts.into_iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_regex_rejects_excessive_nesting_depth() {
        let deep = format!(
            "{}a{}",
            "(".repeat(MAX_PARSE_DEPTH + 1),
            ")".repeat(MAX_PARSE_DEPTH + 1)
        );
        assert!(Regex::new(&deep).is_err());

        let ok_depth = format!(
            "{}a{}",
            "(".repeat(MAX_PARSE_DEPTH),
            ")".repeat(MAX_PARSE_DEPTH)
        );
        let re = Regex::new(&ok_depth).expect("nesting at MAX_PARSE_DEPTH should parse");
        assert!(re.is_match("a"));
    }

    #[test]
    fn test_regex_nested_quantifier_redos_terminates_fast() {
        let re = Regex::new("(a+)+b").expect("compile");
        let evil = format!("{}c", "a".repeat(40));
        assert!(!re.is_match(&evil));
        assert!(re.is_match(&format!("{}b", "a".repeat(25))));
    }

    #[test]
    fn test_regex_basic_features_and_large_alt() {
        let re = Regex::new(r"^\d{2,4}-[a-z]+$").expect("compile");
        assert!(re.is_match("2026-hr"));
        assert!(!re.is_match("1-hr"));

        let many_alts = format!(
            "^({})$",
            (0..500)
                .map(|i| format!("k{i}"))
                .collect::<Vec<_>>()
                .join("|")
        );
        let alt_re = Regex::new(&many_alts).expect("compile flat alt");
        assert!(alt_re.is_match("k499"));
        assert!(!alt_re.is_match("k999"));
    }
}
