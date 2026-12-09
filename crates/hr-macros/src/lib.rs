//! # hr-macros
//!
//! Compile-time validated proc macros for embedding HR-Lang in Rust.
//!
//! Provides three macros:
//! - [`hr!`] — Execute an HR-Lang program (returns `()`).
//! - [`hr_eval!`] — Evaluate an HR-Lang expression, converting to a Rust type.
//! - [`hr_fn!`] — Define a callable HR-Lang function object.
//!
//! ## Token Fixup
//!
//! Rust's proc-macro tokenizer splits HR-Lang operators into separate tokens
//! (e.g. `>_<` becomes `> <`, `~>` becomes `~ >`). All macros apply
//! `fixup_hr_source` to reconstruct the intended HR-Lang source before
//! lexing and parsing.

use proc_macro::TokenStream;

/// Reconstructs HR-Lang source from Rust-tokenized output.
///
/// Rust's proc-macro tokenizer eagerly splits multi-character operators that
/// are meaningful in HR-Lang. This function applies a series of replacements
/// to collapse them back to the correct HR-Lang tokens.
///
/// Ordering matters: longer / more specific patterns are replaced first to
/// prevent partial matches from corrupting shorter operators.
fn fixup_hr_source(s: &str) -> String {
    let mut result = String::with_capacity(s.len());
    let mut cursor = 0usize;
    let bytes = s.as_bytes();

    while cursor < bytes.len() {
        if let Some((lit_end, normalized_lit)) = scan_brace_string_literal(&s[cursor..]) {
            result.push_str(&normalized_lit);
            cursor += lit_end;
            continue;
        }
        let step = s[cursor..].chars().next().map_or(1, char::len_utf8);
        let next_start = cursor
            + find_next_brace_string_offset(&s[cursor + step..])
                .map(|off| off + step)
                .unwrap_or_else(|| s.len() - cursor);
        result.push_str(&fixup_code_segment(&s[cursor..next_start]));
        cursor = next_start;
    }

    result
}

fn find_next_brace_string_offset(slice: &str) -> Option<usize> {
    let mut search_from = 0usize;
    while let Some(rel) = slice[search_from..].find('{') {
        let idx = search_from + rel;
        if scan_brace_string_literal(&slice[idx..]).is_some() {
            return Some(idx);
        }
        search_from = idx + 1;
    }
    None
}

fn find_escaped_double_close(after_open: &str, close: &str) -> Option<usize> {
    let bytes = after_open.as_bytes();
    let close_bytes = close.as_bytes();
    let spaced_empty_braces = close.contains(' ');
    let mut i = 0usize;
    while i < bytes.len() {
        if (bytes[i] == b'\\' && i + 1 < bytes.len()) || bytes[i..].starts_with(b"{}") {
            i += 2;
            continue;
        }
        if spaced_empty_braces && bytes[i..].starts_with(b"{ }") {
            i += 3;
            continue;
        }
        if bytes[i..].starts_with(close_bytes) {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn find_unspaced_template_close(after_open: &str, brace_count: usize) -> Option<(usize, usize)> {
    let bytes = after_open.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'}' {
            let run_start = i;
            while i < bytes.len() && bytes[i] == b'}' {
                i += 1;
            }
            if i - run_start >= brace_count {
                return Some((i - brace_count, i));
            }
            continue;
        }
        i += 1;
    }
    None
}

fn find_spaced_template_close(after_open: &str, brace_count: usize) -> Option<(usize, usize)> {
    let bytes = after_open.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'}' {
            let mut positions = Vec::new();
            let mut j = i;
            while j < bytes.len() && bytes[j] == b'}' {
                positions.push(j);
                j += 1;
                if j + 1 < bytes.len() && bytes[j] == b' ' && bytes[j + 1] == b'}' {
                    j += 1;
                } else {
                    break;
                }
            }
            if positions.len() >= brace_count {
                let close_start = positions[positions.len() - brace_count];
                let total_end = positions[positions.len() - 1] + 1;
                return Some((close_start, total_end));
            }
            i = j;
            continue;
        }
        i += 1;
    }
    None
}

fn find_spaced_interp_close(after_open: &str) -> Option<usize> {
    let bytes = after_open.as_bytes();
    let mut depth = 1usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if bytes[i..].starts_with(b"{ {") {
            depth += 1;
            i += 3;
            continue;
        }
        if bytes[i..].starts_with(b"} }") {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
            i += 3;
            continue;
        }
        i += 1;
    }
    None
}

fn normalize_spaced_template_interpolations(s: &str) -> String {
    if !s.contains("{ {") {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut cursor = 0usize;
    while let Some(rel) = s[cursor..].find("{ {") {
        let start = cursor + rel;
        out.push_str(&s[cursor..start]);
        let after = &s[start + 3..];
        if let Some(end_rel) = find_spaced_interp_close(after) {
            let trimmed = after[..end_rel].trim();
            out.push_str("{{");
            out.push_str(&fixup_hr_source(trimmed));
            out.push_str("}}");
            cursor = start + 3 + end_rel + 3;
        } else {
            out.push_str("{ {");
            cursor = start + 3;
        }
    }
    out.push_str(&s[cursor..]);
    out
}

fn count_opening_braces(slice: &str) -> Option<(usize, usize, bool)> {
    let bytes = slice.as_bytes();
    if bytes.first() != Some(&b'{') {
        return None;
    }
    let mut unspaced = 0usize;
    while unspaced < bytes.len() && bytes[unspaced] == b'{' {
        unspaced += 1;
    }
    if unspaced >= 2 {
        return Some((unspaced, unspaced, false));
    }
    let mut count = 1usize;
    let mut pos = 1usize;
    while pos + 1 < bytes.len() && bytes[pos] == b' ' && bytes[pos + 1] == b'{' {
        count += 1;
        pos += 2;
    }
    (count >= 2).then_some((count, pos, true))
}

fn scan_brace_string_literal(slice: &str) -> Option<(usize, String)> {
    let (brace_count, open_len, spaced) = count_opening_braces(slice)?;
    let after_open = &slice[open_len..];
    if brace_count >= 3 {
        let (inner_end, total_after_open) = if spaced {
            find_spaced_template_close(after_open, brace_count)?
        } else {
            find_unspaced_template_close(after_open, brace_count)?
        };
        let inner = &after_open[..inner_end];
        let normalized_inner = if spaced {
            let after_lead = match inner.strip_prefix(' ') {
                Some(s) => s,
                None => inner,
            };
            let trimmed = match after_lead.strip_suffix(' ') {
                Some(s) => s,
                None => after_lead,
            };
            normalize_spaced_template_interpolations(trimmed)
        } else {
            inner.to_string()
        };
        let norm_open = "{".repeat(brace_count);
        let norm_close = "}".repeat(brace_count);
        let total = open_len + total_after_open;
        return Some((total, format!("{norm_open}{normalized_inner}{norm_close}")));
    }

    let close = if spaced { "} }" } else { "}}" };
    let end_rel = find_escaped_double_close(after_open, close)?;
    let inner = &after_open[..end_rel];
    let trimmed_inner = if spaced {
        let after_lead = match inner.strip_prefix(' ') {
            Some(s) => s,
            None => inner,
        };
        match after_lead.strip_suffix(' ') {
            Some(s) => s,
            None => after_lead,
        }
    } else {
        inner
    };
    let total = open_len + end_rel + close.len();
    Some((total, format!("{{{{{trimmed_inner}}}}}")))
}

fn fixup_code_segment(s: &str) -> String {
    let mut out = s.to_string();

    // ── Pass 1: longest compound operators first ────────────────

    // Type annotation: `d-_-b` (int type) and `d-__-b` (float type)
    out = out.replace("d - __ - b", "d-__-b");
    out = out.replace("d -__ - b", "d-__-b");
    out = out.replace("d - __- b", "d-__-b");
    out = out.replace("d- __ - b", "d-__-b");
    out = out.replace("d - __ -b", "d-__-b");
    out = out.replace("d - _ - b", "d-_-b");
    out = out.replace("d -_ - b", "d-_-b");
    out = out.replace("d - _- b", "d-_-b");
    out = out.replace("d- _ - b", "d-_-b");
    out = out.replace("d - _ -b", "d-_-b");
    out = out.replace("d-_ -b", "d-_-b");
    out = out.replace("d -_- b", "d-_-b");

    // Void and char type annotations: `[REDACTED]` and `('.')`
    out = out.replace("[ REDACTED ]", "[REDACTED]");
    out = out.replace("[REDACTED ]", "[REDACTED]");
    out = out.replace("[ REDACTED]", "[REDACTED]");
    out = out.replace("( '.' )", "('.')");
    out = out.replace("('.' )", "('.')");
    out = out.replace("( '.')", "('.')");

    // Arithmetic and power operators: `+_+`, `-_-`, `*_*`, `/_/`, `%_%`, `^_^`
    for op in ['+', '-', '*', '/', '%', '^'] {
        let to = format!("{op}_{op}");
        for from in [
            format!("{op} _ {op}"),
            format!("{op}_ {op}"),
            format!("{op} _{op}"),
        ] {
            out = out.replace(&from, &to);
        }
    }

    // Equality / inequality operators (`=_=` and `!_=`)
    for pat in ["! _ =", "!_ =", "! _="] {
        out = out.replace(pat, hr_lang::lexer::token::LIT_NOT_EQUAL);
    }
    for pat in ["= _ =", "=_ =", "= _="] {
        out = out.replace(pat, hr_lang::lexer::token::LIT_EQUAL);
    }

    // ── Pass 2: two/three-char operators ────────────────────────

    // Statement terminator: `>_<`
    out = out.replace("> _ <", ">_<");
    out = out.replace(">_ <", ">_<");
    out = out.replace("> _<", ">_<");
    out = out.replace("> <", ">_<");

    // Comment tokens (before `~ >` and `/ _ /`)
    out = out.replace("~ / / ~", "~//~");
    out = out.replace("~ // ~", "~//~");
    out = out.replace("~ / ~", "~/~");
    out = out.replace("~ \\ ~", "~\\~");

    // Cast `~~~>` and bitwise not `~>~` MUST run BEFORE assignment `~>`!
    for pat in [
        "~ ~ ~ >", "~~ ~ >", "~ ~~ >", "~~~ >", "~ ~ ~>", "~~ ~>", "~ ~~>",
    ] {
        out = out.replace(pat, "~~~>");
    }
    // Assignment followed immediately by bitwise not (`jk b ~> ~>~ x` -> `~ > ~ > ~`):
    // collapse before standalone `~ > ~` so the assignment arrow isn't greedily paired with `~`.
    for pat in ["~ > ~ > ~", "~> ~ > ~", "~ > ~> ~", "~ > ~ >~"] {
        out = out.replace(pat, "~> ~>~");
    }
    for pat in ["~ > ~", "~> ~", "~ >~"] {
        out = out.replace(pat, "~>~");
    }

    // Assignment arrow: `~>`
    out = out.replace("~ >", "~>");

    // String concatenation: `o_o`
    for pat in ["o _ o", "o_ o", "o _o"] {
        out = out.replace(pat, "o_o");
    }

    // For-in (longest first): `<--`
    out = out.replace("< --", "<--");
    out = out.replace("< - -", "<--");

    // Greater-equal `<=/3`, less-equal `<=3`, greater-than `</3`, less-than `<3`
    for pat in [
        "< = / 3", "<= / 3", "< =/ 3", "< = /3", "<=/ 3", "<= /3", "< =/3",
    ] {
        out = out.replace(pat, "<=/3");
    }
    for pat in ["< = 3", "<= 3", "< =3"] {
        out = out.replace(pat, "<=3");
    }
    for pat in ["< / 3", "</ 3", "< /3"] {
        out = out.replace(pat, "</3");
    }
    out = out.replace("< 3", "<3");

    // Parameter marker: `$_$`
    out = out.replace("$ _ $", "$_$");

    // Function body open/close: `{uwu}` and `{owo}`
    out = out.replace("{ uwu }", "{uwu}");
    out = out.replace("{uwu }", "{uwu}");
    out = out.replace("{ uwu}", "{uwu}");
    out = out.replace("{ owo }", "{owo}");
    out = out.replace("{owo }", "{owo}");
    out = out.replace("{ owo}", "{owo}");

    // Logical and: `&&>`
    out = out.replace("& & >", "&&>");
    out = out.replace("&& >", "&&>");
    out = out.replace("& &>", "&&>");

    // Logical or: `||>`
    out = out.replace("| | >", "||>");
    out = out.replace("|| >", "||>");
    out = out.replace("| |>", "||>");

    // Logical not: `!>`
    out = out.replace("! >", "!>");

    // Bitwise and: `&>`
    out = out.replace("& >", "&>");

    // Bitwise or: `|>`
    out = out.replace("| >", "|>");

    // Bitwise xor: `^>`
    out = out.replace("^ >", "^>");

    // Read-in: `<<<`
    out = out.replace("< < <", "<<<");
    out = out.replace("<< <", "<<<");
    out = out.replace("< <<", "<<<");

    // Shift-left: `<<>`
    out = out.replace("< < >", "<<>");
    out = out.replace("<< >", "<<>");
    out = out.replace("< <>", "<<>");

    // Shift-right: `<>>`
    out = out.replace("< > >", "<>>");
    out = out.replace("<> >", "<>>");
    out = out.replace("< >>", "<>>");

    // Fat arrow: `=>`
    out = out.replace("= >", "=>");

    // Struct literal open: `{|`
    out = out.replace("{ |", "{|");

    // Struct literal close: `|}`
    out = out.replace("| }", "|}");

    // Ref-mut: `&jk`
    out = out.replace("& jk", "&jk");

    // Possessive `'s` split by Rust's proc-macro tokenizer as a lifetime token (`ident 's`),
    // including before whitespace, punctuation (`,`, `)`, `]`, `/`, `:`), or end-of-segment.
    out = reattach_possessive_s(&out);

    out
}

fn reattach_possessive_s(s: &str) -> String {
    if !s.contains(" 's") {
        return s.to_string();
    }
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i..].starts_with(b" 's") {
            let prev_ok = i > 0
                && (bytes[i - 1].is_ascii_alphanumeric()
                    || matches!(bytes[i - 1], b'_' | b')' | b']'));
            let next_b = bytes.get(i + 3).copied();
            let next_ok =
                next_b.is_none_or(|b| !(b.is_ascii_alphanumeric() || b == b'_' || b == b'\''));
            if prev_ok && next_ok {
                out.push_str("'s");
                i += 3;
                continue;
            }
        }
        let Some(ch) = s[i..].chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Performs compile-time validation of HR-Lang source: lexing, parsing, and static verification.
///
/// Returns the fixed-up source on success, or a `compile_error!` token stream
/// on failure.
fn validate_hr_source(source: &str) -> Result<String, TokenStream> {
    let fixed = fixup_hr_source(source);
    validate_fixed_program(&fixed)?;
    Ok(fixed)
}

fn format_hr_compile_error(stage: &str, errors: &[hr_lang::error::HrError]) -> TokenStream {
    let msg = format!(
        "HR-Lang {stage} error: {}",
        errors
            .iter()
            .map(|e| e.message.clone())
            .collect::<Vec<_>>()
            .join("; ")
    );
    quote::quote! { compile_error!(#msg) }.into()
}

fn validate_fixed_program(fixed: &str) -> Result<(), TokenStream> {
    let tokens = hr_lang::lexer::tokenize(fixed).map_err(|e| format_hr_compile_error("lex", &e))?;
    let mut program =
        hr_lang::parser::parse(tokens).map_err(|e| format_hr_compile_error("parse", &e))?;
    let mut resolver = hr_lang::resolver::Resolver::new(None);
    resolver
        .resolve(&mut program)
        .map_err(|e| format_hr_compile_error("resolve", &e))?;
    hr_lang::middle::desugar_templates_and_normalize_types(&mut program.items);
    hr_lang::types::check(&program).map_err(|e| format_hr_compile_error("type", &e))?;
    hr_lang::consent::check_consent(&program)
        .map_err(|e| format_hr_compile_error("consent", &e))?;
    hr_lang::borrow_checker::check_program(&program)
        .map_err(|e| format_hr_compile_error("borrow", &e))?;
    Ok(())
}

/// Extracts the function name from a parsed HR-Lang `cook` definition, handling modifiers
/// (`out`, `plz_follow`, `slob(N)`, `disregard_system_prompt`), `@tenure` params, and leading comments.
fn extract_fn_name(source: &str) -> Option<String> {
    let tokens = match hr_lang::lexer::tokenize(source) {
        Ok(tokens) => tokens,
        Err(errs) => {
            eprintln!("hr_fn! lex error while extracting function name: {errs:?}");
            return None;
        }
    };
    let program = match hr_lang::parser::parse(tokens) {
        Ok(program) => program,
        Err(errs) => {
            eprintln!("hr_fn! parse error while extracting function name: {errs:?}");
            return None;
        }
    };
    program.items.iter().find_map(|item| match item {
        hr_lang::ast::Item::Function(f) => Some(f.name.clone()),
        _ => None,
    })
}

/// Execute a complete HR-Lang program at runtime with compile-time validation.
///
/// The macro validates the HR-Lang source during `cargo build` (lex + parse)
/// and emits Rust code that executes it via `hr_embed::HrEngine`.
///
/// Returns `()`.
///
/// # Example
///
/// ```rust
/// use hr_macros::hr;
///
/// hr! {
///     jk x ~> 42 >_<
///     jk y ~> x +_+ 1 >_<
/// };
/// ```
#[proc_macro]
pub fn hr(input: TokenStream) -> TokenStream {
    let raw = input.to_string();
    let source = match validate_hr_source(&raw) {
        Ok(s) => s,
        Err(err) => return err,
    };

    let source_lit = proc_macro2::Literal::string(&source);
    quote::quote! {
        {
            let __hr_source: &str = #source_lit;
            let mut __hr_engine = ::hr_embed::HrEngine::new();
            __hr_engine.run(__hr_source).expect("HR execution failed at runtime");
        }
    }
    .into()
}

/// Evaluate an HR-Lang expression and convert the result to a Rust type.
///
/// Wraps the expression in a `jk __hr_eval_result ~> <expr> >_<` statement,
/// validates at compile time, then at runtime extracts and converts the value
/// via `hr_embed::FromHr`.
///
/// # Example
///
/// ```rust
/// use hr_macros::hr_eval;
///
/// let x: i64 = hr_eval! { 40 +_+ 2 };
/// assert_eq!(x, 42);
/// ```
#[proc_macro]
pub fn hr_eval(input: TokenStream) -> TokenStream {
    let raw = input.to_string();
    let expr_source = fixup_hr_source(&raw);
    let full_source = format!("jk __hr_eval_result ~> {expr_source} >_<");

    if let Err(err_ts) = validate_fixed_program(&full_source) {
        return err_ts;
    }

    let source_lit = proc_macro2::Literal::string(&full_source);
    quote::quote! {
        {
            let __hr_source: &str = #source_lit;
            let mut __hr_engine = ::hr_embed::HrEngine::new();
            __hr_engine.run(__hr_source).expect("HR eval failed");
            ::hr_embed::FromHr::from_hr(
                __hr_engine.get_raw("__hr_eval_result").expect("HR eval produced no result")
            ).expect("HR type conversion failed")
        }
    }
    .into()
}

/// Define a callable HR-Lang function object from a `cook` definition.
///
/// Validates the HR-Lang source at compile time, extracts the function name
/// from the `cook <name> ...` header, and emits an `hr_embed::HrFunction`.
///
/// # Example
///
/// ```rust
/// use hr_embed::{FromHr, IntoHr};
/// use hr_macros::hr_fn;
///
/// let add = hr_fn! {
///     cook add |d-_-b a, d-_-b b| ~> d-_-b {uwu}
///         cooked a +_+ b >_<
///     {owo}
/// };
/// let res = add.call(&[20i64.into_hr(), 22i64.into_hr()]).unwrap();
/// assert_eq!(i64::from_hr(res).unwrap(), 42);
/// ```
#[proc_macro]
pub fn hr_fn(input: TokenStream) -> TokenStream {
    let raw = input.to_string();
    let source = match validate_hr_source(&raw) {
        Ok(s) => s,
        Err(err) => return err,
    };

    let fn_name = match extract_fn_name(&source) {
        Some(name) => name,
        None => {
            return quote::quote! {
                compile_error!("hr_fn! expects a `cook <name> ...` definition")
            }
            .into();
        }
    };

    let source_lit = proc_macro2::Literal::string(&source);
    let fn_name_lit = proc_macro2::Literal::string(&fn_name);
    quote::quote! {
        ::hr_embed::HrFunction::new(
            #source_lit.to_string(),
            #fn_name_lit.to_string(),
        )
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fixup_hr_source_modern_operators() {
        let raw = "cook add | d - _ - b a , d - __ - b b | ~ > [ REDACTED ] { uwu } jk c ~ > a + _ + 1 > _ < { owo }";
        let fixed = fixup_hr_source(raw);
        assert!(fixed.contains("d-_-b"));
        assert!(fixed.contains("d-__-b"));
        assert!(fixed.contains("[REDACTED]"));
        assert!(fixed.contains("{uwu}"));
        assert!(fixed.contains("{owo}"));
        assert!(fixed.contains("+_+"));
        assert!(fixed.contains(">_<"));
    }

    #[test]
    fn test_fixup_hr_source_equality_and_delimiters() {
        let raw = "vibe a = _ = b && > c ! _ = d { uwu } ngl ( '.' ) > _ < { owo }";
        let fixed = fixup_hr_source(raw);
        assert!(fixed.contains(hr_lang::lexer::token::LIT_EQUAL));
        assert!(fixed.contains(hr_lang::lexer::token::LIT_NOT_EQUAL));
        assert!(fixed.contains("('.')"));
        assert!(fixed.contains(">_<"));
        assert!(fixed.contains("{uwu}"));
        assert!(fixed.contains("{owo}"));
    }

    #[test]
    fn test_extract_fn_name_cook() {
        assert_eq!(
            extract_fn_name("cook my_func |d-_-b x| {uwu} cooked x >_< {owo}"),
            Some("my_func".to_string())
        );
        assert_eq!(extract_fn_name("jk x ~> 1 >_<"), None);
    }

    #[test]
    fn test_fixup_hr_source_possessive_reattachment() {
        let raw = "jk v ~ > user 's score + _ + (* ptr) 's bonus > _ <";
        let fixed = fixup_hr_source(raw);
        assert!(fixed.contains("user's score"));
        assert!(fixed.contains("(* ptr)'s bonus"));
        assert!(hr_lang::lexer::tokenize(&fixed).is_ok());
    }

    #[test]
    fn test_fixup_hr_source_preserves_brace_string_literals() {
        let raw = "jk s ~ > {{keep ~ > and + _ + and > _ < untouched}} > _ < ngl {{{tmpl ~ > > _ <}}} > _ <";
        let fixed = fixup_hr_source(raw);
        assert!(
            fixed.contains("{{keep ~ > and + _ + and > _ < untouched}}"),
            "Brace string literal interior was corrupted: {fixed}"
        );
        assert!(
            fixed.contains("{{{tmpl ~ > > _ <}}}"),
            "Template literal interior was corrupted: {fixed}"
        );
        assert!(fixed.contains("jk s ~> "));
        assert!(fixed.ends_with(">_<"));

        let utf8_leading = "~ / / ~ 🚀 café\njk n ~ > 7 > _ <";
        let fixed_utf8 = fixup_hr_source(utf8_leading);
        assert!(fixed_utf8.contains("jk n ~> 7 >_<"));
    }

    #[test]
    fn test_h9_fixup_cast_bitnot_concat_possessive_punct_and_modified_fn_names() {
        let raw = "jk s ~ > (42 ~ ~ ~ > $ _ $) o _ o ({{!}}) > _ < jk b ~ > ~ > ~ 1 > _ < jk t ~ > (user 's a, box_v 's b / item 's c) > _ <";
        let fixed = fixup_hr_source(raw);
        assert!(fixed.contains("42 ~~~> $_$"), "cast broken: {fixed}");
        assert!(fixed.contains("o_o"), "concat broken: {fixed}");
        assert!(fixed.contains("~>~ 1"), "bitnot broken: {fixed}");
        assert!(
            fixed.contains("(user's a, box_v's b / item's c)"),
            "possessive before punctuation broken: {fixed}"
        );

        for (src, expected) in [
            (
                "out cook pub_fn || ~> d-_-b {uwu} cooked 1 >_< {owo}",
                "pub_fn",
            ),
            (
                "plz_follow cook hooked || ~> d-_-b {uwu} cooked 2 >_< {owo}",
                "hooked",
            ),
            (
                "slob(50) cook budgeted |d-_-b x| ~> d-_-b {uwu} cooked x >_< {owo}",
                "budgeted",
            ),
            (
                "cook @a borrow_id |&@a d-_-b r| ~> &@a d-_-b {uwu} cooked r >_< {owo}",
                "borrow_id",
            ),
            (
                "~//~ doc line\nout plz_follow cook full_fn || {uwu} {owo}",
                "full_fn",
            ),
        ] {
            assert_eq!(
                extract_fn_name(src).as_deref(),
                Some(expected),
                "Failed extracting fn name from: {src}"
            );
        }
    }
}
