//! Context-free `LibAFL` Nautilus production rules for HR-Lang (`fuzz_hr_pipeline`),
//! constructed exclusively from canonical `hr_lang::lexer::token` constants (`=_=` / `!_=`,
//! sized integers, closures, generics, traits/borrows, and `vibe_check`).

use hr_lang::lexer::token;

/// Builds the complete HR-Lang context-free grammar using `token::*` constants.
pub fn build_hr_grammar_rules() -> Vec<(String, Vec<u8>)> {
    let mut rules: Vec<(String, String)> = Vec::with_capacity(96);
    push_program_and_decl_rules(&mut rules);
    push_statement_rules(&mut rules);
    push_expression_rules(&mut rules);
    push_adversarial_rules(&mut rules);
    rules
        .into_iter()
        .map(|(nt, rhs)| (nt, rhs.into_bytes()))
        .collect()
}

fn escape_nautilus_lit(lit: &str) -> String {
    lit.replace('{', "\\{").replace('}', "\\}")
}

fn push_program_and_decl_rules(rules: &mut Vec<(String, String)>) {
    let (cook, cooked, og, drip, aura, lock_in, slob) = (
        token::KW_COOK,
        token::KW_COOKED,
        token::KW_OG,
        token::KW_DRIP,
        token::KW_AURA,
        token::KW_LOCK_IN,
        token::KW_SLOB,
    );
    let (ty_int, ty_str, term, assign) = (
        token::LIT_TYPE_INT,
        token::LIT_TYPE_STR,
        token::LIT_TERMINATOR,
        token::LIT_ASSIGN,
    );
    let open = escape_nautilus_lit(token::LIT_BLOCK_OPEN);
    let close = escape_nautilus_lit(token::LIT_BLOCK_CLOSE);
    let s_open = escape_nautilus_lit(token::LIT_STRUCT_OPEN);
    let s_close = escape_nautilus_lit(token::LIT_STRUCT_CLOSE);
    let s_vibe = escape_nautilus_lit("{{{vibe}}}");
    let s_ok = escape_nautilus_lit("{{{_ok}}}");

    for _ in 0..3 {
        rules.push((String::from("PROGRAM"), String::from("{PURE_PROG}")));
    }
    rules.push((String::from("PROGRAM"), String::from("{STRUCT_ENUM_PROG}")));
    rules.push((String::from("PROGRAM"), String::from("{AURA_BORROW_PROG}")));
    rules.push((
        String::from("PROGRAM"),
        String::from("{CLOSURE_GENERIC_PROG}"),
    ));
    rules.push((String::from("PROGRAM"), String::from("{SIZED_INT_PROG}")));
    rules.push((String::from("PROGRAM"), String::from("{SLOB_STRING_PROG}")));
    rules.push((String::from("PROGRAM"), String::from("{ADVERSARIAL_PROG}")));

    rules.push((
        String::from("PURE_PROG"),
        format!(
            "{og} {ty_int} G_CONST {assign} {{SMALL_INT}} {term}\n\
             {cook} helper |{ty_int} p0, {ty_int} p1| {assign} {ty_int} {open}\n\
             jk {ty_int} acc {assign} p0 {term}\n\
             {{PURE_STMT_LIST}}\n\
             {cooked} acc {term}\n\
             {close}\n\
             {cook} main || {assign} {ty_int} {open}\n\
             jk {ty_int} acc {assign} (helper {{SMALL_INT}} / {{SMALL_INT}} //) {term}\n\
             {{MAIN_STMT}}\n\
             {cooked} acc {term}\n\
             {close}\n\
             {cooked} (main //) {term}\n"
        ),
    ));
    rules.push((
        String::from("STRUCT_ENUM_PROG"),
        format!(
            "{drip} Pair {open} out {ty_int} left {term} out {ty_int} right {term} {close}\n\
             {cook} sum_pair |{ty_int} x, {ty_int} y| {assign} {ty_int} {open}\n\
             fr Pair pr {assign} Pair {s_open} left: x, right: y {s_close} {term}\n\
             {cooked} (pr's left) +_+ (pr's right) {term}\n\
             {close}\n\
             {cook} main || {assign} {ty_int} {open}\n\
             jk {ty_int} acc {assign} (sum_pair {{SMALL_INT}} / {{SMALL_INT}} //) {term}\n\
             {{OPT_RES_STMT}}\n\
             {cooked} acc {term}\n\
             {close}\n\
             {cooked} (main //) {term}\n"
        ),
    ));
    rules.push((
        String::from("AURA_BORROW_PROG"),
        format!(
            "{drip} Counter {open} out {ty_int} count {term} {close}\n\
             {aura} Measurable {open} {cook} measure |&me| {assign} {ty_int} {term} {close}\n\
             {lock_in} Counter's Measurable {open}\n\
             {cook} measure |&me| {assign} {ty_int} {open} {cooked} my count {term} {close}\n\
             {close}\n\
             {cook} borrow_demo |{ty_int} seed| {assign} {ty_int} {open}\n\
             jk {ty_int} slot {assign} seed {term}\n\
             fr &jk {ty_int} mref {assign} &jk slot {term}\n\
             *mref {assign} *mref +_+ {{SMALL_INT}} {term}\n\
             fr &{ty_int} iref {assign} &slot {term}\n\
             fr Counter c {assign} Counter {s_open} count: *iref {s_close} {term}\n\
             {cooked} (c's measure //) {term}\n\
             {close}\n\
             {cooked} (borrow_demo {{SMALL_INT}} //) {term}\n"
        ),
    ));
    rules.push((
        String::from("SLOB_STRING_PROG"),
        format!(
            "{slob}({{SLOB_BUDGET}}) {cook} budgeted |{ty_int} n| {assign} {ty_int} {open}\n\
             fr {ty_str} greeting {assign} ({s_vibe} o_o {s_ok}) {term}\n\
             jk {ty_int} acc {assign} #greeting +_+ n {term}\n\
             {{PURE_STMT}}\n\
             {cooked} acc {term}\n\
             {close}\n\
             {cooked} (budgeted {{SMALL_INT}} //) {term}\n"
        ),
    ));
    let cl_open = escape_nautilus_lit(token::LIT_CLOSURE_OPEN);
    let cl_close = escape_nautilus_lit(token::LIT_CLOSURE_CLOSE);
    let (mood, vibe_check, arm_end, eq_tok, neq_tok) = (
        token::KW_MOOD,
        token::KW_VIBE_CHECK,
        token::LIT_MATCH_ARM_END,
        token::LIT_EQUAL,
        token::LIT_NOT_EQUAL,
    );
    rules.push((
        String::from("CLOSURE_GENERIC_PROG"),
        format!(
            "{drip} Boxed[T] {open} out T item {term} {close}\n\
             {lock_in}[T] Boxed[T] {open} {cook} get |&me| {assign} T {open} {cooked} my item {term} {close} {close}\n\
             {mood} Signal {open} Pulse({ty_int}), Quiet {close}\n\
             {cook} unbox_val[T] |Boxed[T] b| {assign} T {open} {cooked} b's item {term} {close}\n\
             {cook} apply_fn ||{ty_int}| {assign} {ty_int} f, {ty_int} v| {assign} {ty_int} {open} {cooked} (f v //) {term} {close}\n\
             {cook} main || {assign} {ty_int} {open}\n\
             fr Boxed[{ty_int}] bx {assign} Boxed {s_open} item: {{SMALL_INT}} {s_close} {term}\n\
             fr |{ty_int}| {assign} {ty_int} add_fn {assign} {cl_open} |{ty_int} z| => z +_+ {{SMALL_INT}} {cl_close} {term}\n\
             fr Signal sig {assign} Signal's Pulse({{SMALL_INT}}) {term}\n\
             jk {ty_int} acc {assign} (unbox_val bx //) +_+ (apply_fn add_fn / {{SMALL_INT}} //) {term}\n\
             {vibe_check} sig {open}\n\
             |> Signal's Pulse(pv) => acc {assign} acc +_+ pv {term} {arm_end}\n\
             |> Signal's Quiet => acc {assign} acc -_- 1 {term} {arm_end}\n\
             {close}\n\
             {{PURE_STMT}}\n\
             {cooked} acc {term}\n\
             {close}\n\
             {cooked} (main //) {term}\n"
        ),
    ));
    rules.push((
        String::from("SIZED_INT_PROG"),
        format!(
            "{cook} sized_calc |u8 a, i16 b, u32 c, i32 d| {assign} {ty_int} {open}\n\
             jk u8 lo {assign} a +_+ {{SMALL_INT}} {term}\n\
             fr u16 mid16 {assign} lo ~~~> u16 {term}\n\
             fr i32 sum32 {assign} d +_+ (mid16 ~~~> i32) {term}\n\
             fr u64 wide64 {assign} (c ~~~> u64) +_+ 3 {term}\n\
             fr usize idx_u {assign} wide64 ~~~> usize {term}\n\
             jk i8 tiny {assign} {{SMALL_INT}} {term}\n\
             jk {ty_int} acc {assign} (sum32 ~~~> {ty_int}) +_+ (b ~~~> {ty_int}) +_+ (tiny ~~~> {ty_int}) +_+ (idx_u ~~~> {ty_int}) {term}\n\
             vibe (lo {eq_tok} {{SMALL_INT}}) {open} acc {assign} acc +_+ 1 {term} {close} \
             hold (lo {neq_tok} 0) {open} acc {assign} acc -_- 1 {term} {close}\n\
             {vibe_check} (acc %_% 3) {open}\n\
             |> 0 => acc {assign} acc +_+ 2 {term} {arm_end}\n\
             |> 1 => acc {assign} acc *_* 2 {term} {arm_end}\n\
             |> _ => acc {assign} acc -_- 1 {term} {arm_end}\n\
             {close}\n\
             {cooked} acc {term}\n\
             {close}\n\
             {cooked} (sized_calc {{SMALL_INT}} / {{SMALL_INT}} / {{SMALL_INT}} / {{SMALL_INT}} //) {term}\n"
        ),
    ));
}

fn push_statement_rules(rules: &mut Vec<(String, String)>) {
    let (vibe, hold, mid, doomscroll, grind, vibe_check) = (
        token::KW_VIBE,
        token::KW_HOLD,
        token::KW_MID,
        token::KW_DOOMSCROLL,
        token::KW_GRIND,
        token::KW_VIBE_CHECK,
    );
    let (term, assign, arm_end) = (
        token::LIT_TERMINATOR,
        token::LIT_ASSIGN,
        token::LIT_MATCH_ARM_END,
    );
    let open = escape_nautilus_lit(token::LIT_BLOCK_OPEN);
    let close = escape_nautilus_lit(token::LIT_BLOCK_CLOSE);
    rules.push((String::from("PURE_STMT_LIST"), String::from("{PURE_STMT}")));
    rules.push((
        String::from("PURE_STMT_LIST"),
        String::from("{PURE_STMT}\n{MAIN_STMT}"),
    ));
    rules.push((
        String::from("PURE_STMT"),
        format!("acc {assign} {{INT_EXPR}} {term}"),
    ));
    rules.push((
        String::from("PURE_STMT"),
        format!(
            "{vibe} {{BOOL_EXPR}} {open}\nacc {assign} acc +_+ {{SMALL_INT}} {term}\n{close} \
             {hold} {{BOOL_EXPR}} {open}\nacc {assign} acc -_- {{SMALL_INT}} {term}\n{close} \
             {mid} {open}\nacc {assign} acc ^> {{SMALL_INT}} {term}\n{close}"
        ),
    ));
    rules.push((
        String::from("PURE_STMT"),
        format!(
            "jk d-_-b step_i {assign} 0 {term}\n\
             {doomscroll} step_i <3 {{LOOP_BOUND}} {open}\n\
             acc {assign} acc +_+ step_i {term}\n\
             step_i {assign} step_i +_+ 1 {term}\n\
             {close}"
        ),
    ));
    rules.push((
        String::from("PURE_STMT"),
        format!(
            "{grind} idx <-- 0..{{LOOP_BOUND}} {open}\n\
             acc {assign} acc +_+ idx {term}\n\
             {close}"
        ),
    ));
    rules.push((
        String::from("PURE_STMT"),
        format!(
            "{vibe_check} (acc %_% 3) {open}\n\
             |> 0 => acc {assign} acc +_+ {{SMALL_INT}} {term} {arm_end}\n\
             |> 1 => acc {assign} acc *_* 2 {term} {arm_end}\n\
             |> _ => acc {assign} acc -_- 1 {term} {arm_end}\n\
             {close}"
        ),
    ));
    rules.push((
        String::from("MAIN_STMT"),
        format!("acc {assign} acc +_+ G_CONST {term}"),
    ));
    rules.push((
        String::from("MAIN_STMT"),
        format!("{grind} k <-- 1..={{LOOP_BOUND}} {open}\nacc {assign} acc +_+ k {term}\n{close}"),
    ));
    rules.push((String::from("MAIN_STMT"), String::from("{OPT_RES_STMT}")));
    rules.push((
        String::from("OPT_RES_STMT"),
        format!(
            "jk maybe_v {assign} bet(acc) {term}\n\
             {vibe_check} maybe_v {open}\n\
             |> bet(v) => acc {assign} v +_+ {{SMALL_INT}} {term} {arm_end}\n\
             |> nope => acc {assign} 0 {term} {arm_end}\n\
             {close}"
        ),
    ));
    let (nice, dang, ty_int) = (token::KW_NICE, token::KW_DANG, token::LIT_TYPE_INT);
    rules.push((
        String::from("OPT_RES_STMT"),
        format!(
            "jk Result[{ty_int}, {ty_int}] res_v {assign} {nice}(acc) {term}\n\
             {vibe_check} res_v {open}\n\
             |> {nice}(v) => acc {assign} v -_- {{SMALL_INT}} {term} {arm_end}\n\
             |> {dang}(e) => acc {assign} e {term} {arm_end}\n\
             {close}"
        ),
    ));
}

fn push_expression_rules(rules: &mut Vec<(String, String)>) {
    let eq_tok = token::LIT_EQUAL;
    let neq_tok = token::LIT_NOT_EQUAL;

    rules.push((String::from("INT_EXPR"), String::from("{INT_TERM}")));
    rules.push((
        String::from("INT_EXPR"),
        String::from("({INT_EXPR} {SAFE_BINOP} {INT_TERM})"),
    ));
    rules.push((
        String::from("INT_EXPR"),
        String::from("({SMALL_BASE} ^_^ {POW_EXP})"),
    ));
    rules.push((
        String::from("INT_EXPR"),
        String::from("({INT_TERM} /_/ {NONZERO_DIV})"),
    ));
    rules.push((
        String::from("INT_EXPR"),
        String::from("({INT_TERM} %_% {NONZERO_DIV})"),
    ));
    rules.push((String::from("INT_EXPR"), String::from("(~>~ {INT_TERM})")));

    rules.push((String::from("INT_TERM"), String::from("acc")));
    rules.push((String::from("INT_TERM"), String::from("G_CONST")));
    rules.push((String::from("INT_TERM"), String::from("{SMALL_INT}")));

    for op in ["+_+ ", "-_- ", "*_* ", "&> ", "|> ", "^> "] {
        rules.push((String::from("SAFE_BINOP"), String::from(op.trim())));
    }

    rules.push((
        String::from("BOOL_EXPR"),
        String::from("({INT_TERM} {CMP_OP} {INT_TERM})"),
    ));
    rules.push((
        String::from("BOOL_EXPR"),
        String::from("({BOOL_EXPR} &&> {BOOL_EXPR})"),
    ));
    rules.push((
        String::from("BOOL_EXPR"),
        String::from("({BOOL_EXPR} ||> (!> {BOOL_EXPR}))"),
    ));
    rules.push((String::from("BOOL_EXPR"), String::from(token::KW_LOVE)));
    rules.push((String::from("BOOL_EXPR"), String::from(token::KW_NAH)));

    for cmp in [
        token::LIT_LESS_THAN,
        token::LIT_GREATER_THAN,
        token::LIT_LESS_EQUAL,
        token::LIT_GREATER_EQUAL,
        eq_tok,
        neq_tok,
    ] {
        rules.push((String::from("CMP_OP"), String::from(cmp)));
    }

    for n in ["0", "1", "2", "3", "5", "7", "11", "19"] {
        rules.push((String::from("SMALL_INT"), String::from(n)));
    }
    for d in ["2", "3", "5", "7"] {
        rules.push((String::from("NONZERO_DIV"), String::from(d)));
        rules.push((String::from("SMALL_BASE"), String::from(d)));
    }
    for e in ["0", "1", "2", "3"] {
        rules.push((String::from("POW_EXP"), String::from(e)));
    }
    for b in ["2", "3", "4", "6"] {
        rules.push((String::from("LOOP_BOUND"), String::from(b)));
    }
    for s in ["32", "64", "128"] {
        rules.push((String::from("SLOB_BUDGET"), String::from(s)));
    }
}

fn push_adversarial_rules(rules: &mut Vec<(String, String)>) {
    let (term, assign) = (token::LIT_TERMINATOR, token::LIT_ASSIGN);
    let open = escape_nautilus_lit(token::LIT_BLOCK_OPEN);
    let close = escape_nautilus_lit(token::LIT_BLOCK_CLOSE);
    let s_left = escape_nautilus_lit("{{{left}}}");
    let s_right = escape_nautilus_lit("{{{right}}}");
    let s_tgt = escape_nautilus_lit("{{{target_fn}}}");
    let s_enter = escape_nautilus_lit("{{{enter}}}");

    rules.push((
        String::from("ADVERSARIAL_PROG"),
        format!(
            "cook bad_mut || ~> d-_-b {open}\n\
             fr d-_-b locked {assign} {{SMALL_INT}} {term}\n\
             locked {assign} 99 {term}\n\
             cooked locked {term}\n\
             {close}\n"
        ),
    ));
    rules.push((
        String::from("ADVERSARIAL_PROG"),
        format!(
            "cook bad_types || ~> d-_-b {open}\n\
             fr $_$ txt {assign} ({s_left} o_o {s_right}) {term}\n\
             cooked txt +_+ {{SMALL_INT}} {term}\n\
             {close}\n"
        ),
    ));
    rules.push((
        String::from("ADVERSARIAL_PROG"),
        format!(
            "cook bad_alias || ~> d-_-b {open}\n\
             jk d-_-b x {assign} {{SMALL_INT}} {term}\n\
             fr &jk d-_-b r1 {assign} &jk x {term}\n\
             fr &d-_-b r2 {assign} &x {term}\n\
             *r1 {assign} *r2 +_+ 1 {term}\n\
             cooked x {term}\n\
             {close}\n"
        ),
    ));
    rules.push((
        String::from("ADVERSARIAL_PROG"),
        format!(
            "stan SpyAspect for {s_tgt} {open}\n\
             before {open} ngl {s_enter} {term} {close}\n\
             {close}\n\
             cook target_fn || ~> d-_-b {open} cooked {{SMALL_INT}} {term} {close}\n"
        ),
    ));
    rules.push((
        String::from("ADVERSARIAL_PROG"),
        format!("cook broken |d-_-b x| ~> {open} vibe x <3 {open} cooked {term}\n"),
    ));
    let s_open_pair = escape_nautilus_lit(token::LIT_STRUCT_OPEN);
    let s_close_pair = escape_nautilus_lit(token::LIT_STRUCT_CLOSE);
    rules.push((
        String::from("ADVERSARIAL_PROG"),
        format!(
            "drip Counter {open} d-_-b n {close}\n\
             lock_in Counter {open} cook bump |&jk me| {open} my n {assign} (my n) +_+ 1 {term} {close} {close}\n\
             cook bad_immut_method || ~> d-_-b {open}\n\
             fr Counter c {assign} Counter {s_open_pair} n: {{SMALL_INT}} {s_close_pair} {term}\n\
             fr &Counter sr {assign} &c {term}\n\
             c's bump // {term}\n\
             cooked (*sr)'s n {term}\n\
             {close}\n"
        ),
    ));
    rules.push((
        String::from("ADVERSARIAL_PROG"),
        format!(
            "cook bad_ref_cast || ~> d-_-b {open}\n\
             jk d-_-b x {assign} {{SMALL_INT}} {term}\n\
             fr &jk $_$ bad {assign} (&jk x) ~~~> &jk $_$ {term}\n\
             cooked #(*bad) {term}\n\
             {close}\n"
        ),
    ));
    rules.push((
        String::from("ADVERSARIAL_PROG"),
        format!(
            "cook @a @b bad_tenure |&@a d-_-b x, &@b d-_-b y| ~> &@a d-_-b {open}\n\
             cooked y {term}\n\
             {close}\n"
        ),
    ));
    rules.push((
        String::from("ADVERSARIAL_PROG"),
        format!(
            "cook bad_sized_overflow || ~> u8 {open}\n\
             fr u8 oob {assign} 300 {term}\n\
             cooked oob {term}\n\
             {close}\n"
        ),
    ));
    rules.push((
        String::from("ADVERSARIAL_PROG"),
        format!(
            "cook bad_unsigned_neg |u16 n| ~> u16 {open}\n\
             fr u16 flipped {assign} -_- n {term}\n\
             cooked flipped {term}\n\
             {close}\n"
        ),
    ));
    rules.push((
        String::from("ADVERSARIAL_PROG"),
        format!(
            "cook bad_sized_mix |u8 a, i32 b| ~> i32 {open}\n\
             cooked a +_+ b {term}\n\
             {close}\n"
        ),
    ));
}
