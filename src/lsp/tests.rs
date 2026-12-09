//! Unit tests for the HR-Lang LSP server features.

use tower_lsp::lsp_types::{CompletionItemKind, Position, SymbolKind, Url};

use super::*;
use crate::lexer::token;

fn apply_edits_to_source(source: &str, edits: &[tower_lsp::lsp_types::TextEdit]) -> String {
    let mut sorted = edits.to_vec();
    sorted.sort_by(|a, b| {
        (b.range.start.line, b.range.start.character)
            .cmp(&(a.range.start.line, a.range.start.character))
    });

    let mut out = source.to_string();
    for edit in sorted {
        let start = pos_to_byte(&out, edit.range.start);
        let end = pos_to_byte(&out, edit.range.end);
        out.replace_range(start..end, &edit.new_text);
    }
    out
}

fn pos_to_byte(text: &str, pos: Position) -> usize {
    let mut offset = 0usize;
    for (idx, line) in text.split_inclusive('\n').enumerate() {
        if idx == pos.line as usize {
            let body = line.trim_end_matches(['\r', '\n']);
            let mut utf16 = 0usize;
            for (b_idx, ch) in body.char_indices() {
                if utf16 >= pos.character as usize {
                    return offset + b_idx;
                }
                utf16 += ch.len_utf16();
            }
            return offset + body.len();
        }
        offset += line.len();
    }
    text.len()
}

#[test]
fn test_span_to_range_converts_one_based_to_zero_based_and_utf16() {
    let span = crate::span::Span::new(3, 5, 20, 10);
    let range = span_to_range(span);
    assert_eq!(range.start.line, 2);
    assert_eq!(range.start.character, 4);
    assert_eq!(range.end.character, 14);

    // Line 0: `~//~ 🎉 café` -> `🎉` is 4 UTF-8 bytes / 2 UTF-16 units; `é` is 2 UTF-8 bytes / 1 UTF-16 unit.
    // Suppose line 0 is `fr $_$ x ~> {{🎉}} >_<`
    // Bytes before `>_<`: `fr $_$ x ~> {{` (14) + `🎉` (4) + `}} ` (3) = 21 bytes -> 1-based col = 22, len = 3.
    // UTF-16 units before `>_<`: 14 + 2 + 3 = 19 -> end = 22.
    let utf8_src = "fr $_$ x ~> {{🎉}} >_<\n";
    let term_span = crate::span::Span::new(1, 22, 21, 3);
    let utf16_range = span_to_range_in_source(term_span, utf8_src);
    assert_eq!(utf16_range.start.line, 0);
    assert_eq!(utf16_range.start.character, 19);
    assert_eq!(utf16_range.end.character, 22);
}

#[test]
fn test_word_at_position_extracts_identifier() {
    let source = "cook hello ||\n  cooked 42 >_<\n";
    let word = word_at_position(source, Position::new(0, 7));
    assert_eq!(word, "hello");
}

#[test]
fn test_word_at_position_empty_on_whitespace() {
    let source = "cook hello ||";
    let word = word_at_position(source, Position::new(0, 4));
    assert_eq!(word, "");
}

#[test]
fn test_lsp_completions_keywords_types_and_eos_operators() {
    let source =
        "og d-_-b MAX_COUNT ~> 10 >_<\ncook compute |d-_-b n| ~> d-_-b {uwu}\n    \n{owo}\n";
    let tokens = crate::lexer::tokenize(source).expect("lex valid source");
    let prog = crate::parser::parse(tokens).expect("parse valid source");

    let all_items = complete_at(source, Some(&prog), Position::new(2, 4));

    assert!(
        all_items
            .iter()
            .any(|item| item.label == token::KW_DOOMSCROLL
                && item.kind == Some(CompletionItemKind::KEYWORD)),
        "Expected keyword 'doomscroll' in general completions"
    );
    assert!(
        all_items
            .iter()
            .any(|item| item.label == token::LIT_TYPE_INT
                && item.kind == Some(CompletionItemKind::TYPE_PARAMETER)),
        "Expected primitive type 'd-_-b' in general completions"
    );

    let eq_item = all_items
        .iter()
        .find(|item| item.label == "eq")
        .expect("Expected 'eq' operator snippet");
    assert_eq!(eq_item.kind, Some(CompletionItemKind::OPERATOR));
    assert_eq!(eq_item.insert_text.as_deref(), Some(token::LIT_EQUAL));

    let neq_item = all_items
        .iter()
        .find(|item| item.label == "neq")
        .expect("Expected 'neq' operator snippet");
    assert_eq!(neq_item.kind, Some(CompletionItemKind::OPERATOR));
    assert_eq!(neq_item.insert_text.as_deref(), Some(token::LIT_NOT_EQUAL));

    let fn_item = all_items
        .iter()
        .find(|item| item.label == "compute" && item.kind == Some(CompletionItemKind::FUNCTION))
        .expect("Expected function 'compute' in completions");
    assert!(
        fn_item
            .detail
            .as_deref()
            .is_some_and(|d| d.contains("cook compute")),
        "Expected signature detail on function completion, got: {:?}",
        fn_item.detail
    );

    assert!(
        all_items.iter().any(
            |item| item.label == "MAX_COUNT" && item.kind == Some(CompletionItemKind::CONSTANT)
        ),
        "Expected og constant 'MAX_COUNT' in completions"
    );
}

#[test]
fn test_lsp_completions_stdlib_and_struct_possessive_members() {
    let stdlib_src = "cook main || {uwu}\n    math's \n{owo}\n";
    let math_items = complete_at(stdlib_src, None, Position::new(1, 11));
    for expected_fn in ["abs", "min", "max", "sqrt", "pow", "floor", "ceil"] {
        assert!(
            math_items
                .iter()
                .any(|i| i.label == expected_fn && i.kind == Some(CompletionItemKind::FUNCTION)),
            "Expected math's completion '{expected_fn}', got: {math_items:?}"
        );
    }

    let rx_src = "cook main || {uwu}\n    rx' \n{owo}\n";
    let rx_items = complete_at(rx_src, None, Position::new(1, 8));
    assert!(
        rx_items.iter().any(|i| i.label == "vibes_with"),
        "Expected rx' completion 'vibes_with', got: {rx_items:?}"
    );

    let fax_src = "cook main || {uwu}\n    fax' \n{owo}\n";
    let fax_items = complete_at(fax_src, None, Position::new(1, 9));
    assert!(
        fax_items.iter().any(|i| i.label == "read_file"),
        "Expected fax' completion 'read_file', got: {fax_items:?}"
    );

    let struct_src = "\
drip Vec2 {uwu}
    d-_-b x >_<
    d-_-b y >_<
{owo}
mood Status {uwu}
    Ready >_<
    Busy(d-_-b) >_<
{owo}
lock_in Vec2 {uwu}
    cook norm_sq |&me| ~> d-_-b {uwu}
        cooked (my x *_* my x) +_+ (my y *_* my y) >_<
    {owo}
{owo}
cook demo || {uwu}
    fr Vec2 v ~> Vec2 {| x: 3, y: 4 |} >_<
    v's 
{owo}
";
    let member_items = complete_at(struct_src, None, Position::new(15, 8));
    assert!(
        member_items
            .iter()
            .any(|i| i.label == "x" && i.kind == Some(CompletionItemKind::FIELD)),
        "Expected struct field 'x' in v's completions, got: {member_items:?}"
    );
    assert!(
        member_items
            .iter()
            .any(|i| i.label == "y" && i.kind == Some(CompletionItemKind::FIELD)),
        "Expected struct field 'y' in v's completions, got: {member_items:?}"
    );
    assert!(
        member_items
            .iter()
            .any(|i| i.label == "norm_sq" && i.kind == Some(CompletionItemKind::METHOD)),
        "Expected lock_in method 'norm_sq' in v's completions, got: {member_items:?}"
    );

    let enum_src = "\
mood Status {uwu}
    Ready >_<
    Busy(d-_-b) >_<
{owo}
cook demo || {uwu}
    Status' 
{owo}
";
    let enum_items = complete_at(enum_src, None, Position::new(5, 12));
    assert!(
        enum_items
            .iter()
            .any(|i| i.label == "Ready" && i.kind == Some(CompletionItemKind::ENUM_MEMBER)),
        "Expected enum variant 'Ready' in Status' completions, got: {enum_items:?}"
    );
    assert!(
        enum_items
            .iter()
            .any(|i| i.label == "Busy" && i.kind == Some(CompletionItemKind::ENUM_MEMBER)),
        "Expected enum variant 'Busy' in Status' completions, got: {enum_items:?}"
    );
}

#[test]
fn test_lsp_format_document_edits_and_idempotence() {
    let unformatted = "cook   add |d-_-b a,d-_-b b| ~> d-_-b {uwu}\nvibe a =_= b {uwu}\ncooked a +_+ b >_<\n{owo}\ncooked a -_- b >_<\n{owo}\n";
    let edits = format_document(unformatted).expect("unformatted document must return TextEdit");
    assert_eq!(edits.len(), 1);

    let formatted = apply_edits_to_source(unformatted, &edits);
    assert!(
        formatted.contains("cook add |d-_-b a, d-_-b b| ~> d-_-b {uwu}"),
        "Unexpected formatted output:\n{formatted}"
    );
    assert!(
        format_document(&formatted).is_none(),
        "Already-formatted document must return None (idempotent)"
    );
}

#[test]
fn test_lsp_document_symbols_hierarchy() {
    let source = "\
og d-_-b LIMIT ~> 99 >_<

drip Point {uwu}
    d-_-b x >_<
    d-_-b y >_<
{owo}

mood Outcome {uwu}
    Success(d-_-b) >_<
    Empty >_<
{owo}

aura Measurable {uwu}
    cook measure |&me| ~> d-_-b >_<
{owo}

lock_in Point's Measurable {uwu}
    cook measure |&me| ~> d-_-b {uwu}
        cooked my x +_+ my y >_<
    {owo}
{owo}

stan TraceAll for {{*}} {uwu}
    before {uwu}
        ngl {{trace}} >_<
    {owo}
{owo}

cook run_all || ~> d-_-b {uwu}
    cooked LIMIT >_<
{owo}
";
    let tokens = crate::lexer::tokenize(source).expect("lex");
    let program = crate::parser::parse(tokens).expect("parse");
    let symbols = document_symbols(&program);

    assert_eq!(
        symbols.len(),
        7,
        "Expected 7 top-level symbols, got: {symbols:?}"
    );

    assert_eq!(symbols[0].name, "LIMIT");
    assert_eq!(symbols[0].kind, SymbolKind::CONSTANT);

    assert_eq!(symbols[1].name, "Point");
    assert_eq!(symbols[1].kind, SymbolKind::STRUCT);
    let point_fields = symbols[1].children.as_ref().expect("Point field children");
    assert_eq!(point_fields.len(), 2);
    assert_eq!(point_fields[0].name, "x");
    assert_eq!(point_fields[0].kind, SymbolKind::FIELD);
    assert_eq!(point_fields[1].name, "y");

    assert_eq!(symbols[2].name, "Outcome");
    assert_eq!(symbols[2].kind, SymbolKind::ENUM);
    let variants = symbols[2]
        .children
        .as_ref()
        .expect("Outcome variant children");
    assert_eq!(variants.len(), 2);
    assert_eq!(variants[0].name, "Success");
    assert_eq!(variants[0].kind, SymbolKind::ENUM_MEMBER);
    assert_eq!(variants[1].name, "Empty");

    assert_eq!(symbols[3].name, "Measurable");
    assert_eq!(symbols[3].kind, SymbolKind::INTERFACE);
    let trait_methods = symbols[3].children.as_ref().expect("Trait method children");
    assert_eq!(trait_methods.len(), 1);
    assert_eq!(trait_methods[0].name, "measure");
    assert_eq!(trait_methods[0].kind, SymbolKind::METHOD);

    assert_eq!(symbols[4].name, "Point's Measurable");
    assert_eq!(symbols[4].kind, SymbolKind::CLASS);
    let impl_methods = symbols[4].children.as_ref().expect("Impl method children");
    assert_eq!(impl_methods.len(), 1);
    assert_eq!(impl_methods[0].name, "measure");
    assert_eq!(impl_methods[0].kind, SymbolKind::METHOD);

    assert_eq!(symbols[5].name, "TraceAll");
    assert_eq!(symbols[5].kind, SymbolKind::EVENT);

    assert_eq!(symbols[6].name, "run_all");
    assert_eq!(symbols[6].kind, SymbolKind::FUNCTION);
}

#[test]
fn test_lsp_rename_skips_comments_and_string_literals_and_updates_possessive() {
    let source = "\
~//~ counter should stay counter in this line comment
~/~ counter in block comment stays counter ~\\~
drip Holder {uwu}
    d-_-b val >_<
{owo}
cook main || ~> d-_-b {uwu}
    jk Holder counter ~> Holder {| val: 7 |} >_<
    fr $_$ label ~> {{counter is not renamed inside strings}} >_<
    fr $_$ tmpl ~> {{{counter is not renamed inside templates}}} >_<
    ngl label o_o tmpl >_<
    cooked counter's val >_<
{owo}
";
    // Line 6: `    jk Holder counter ~> ...` -> `counter` starts at column 14
    let prep = prepare_rename_at(source, Position::new(6, 16)).expect("prepare_rename on counter");
    assert_eq!(prep.1, "counter");

    // Comment position must not allow rename
    assert!(prepare_rename_at(source, Position::new(0, 8)).is_none());
    // String literal position must not allow rename
    assert!(prepare_rename_at(source, Position::new(7, 22)).is_none());
    // Renaming to a reserved keyword must fail cleanly
    assert!(rename_symbol_in_source(source, Position::new(6, 16), "doomscroll").is_none());

    // Rename `counter` -> `status` (ends in 's', so `counter's val` becomes `status' val`)
    let edits = rename_symbol_in_source(source, Position::new(6, 16), "status")
        .expect("rename counter -> status");
    assert_eq!(
        edits.len(),
        2,
        "Only the 2 real code tokens should be edited"
    );

    let renamed = apply_edits_to_source(source, &edits);
    assert!(renamed.contains("~//~ counter should stay counter in this line comment"));
    assert!(renamed.contains("~/~ counter in block comment stays counter ~\\~"));
    assert!(renamed.contains("{{counter is not renamed inside strings}}"));
    assert!(renamed.contains("{{{counter is not renamed inside templates}}}"));
    assert!(renamed.contains("jk Holder status ~> Holder {| val: 7 |} >_<"));
    assert!(renamed.contains("cooked status' val >_<"));
    assert!(
        generate_diagnostics(&renamed).is_empty(),
        "Renamed program must remain 100% lex/parse/type/consent-clean, got: {:?}",
        generate_diagnostics(&renamed)
    );
}

#[test]
fn test_lsp_cross_module_tax_diagnostics_and_goto_definition() {
    let dir = tempfile::tempdir().expect("create tempdir");
    let helper_path = dir.path().join("math_helpers.hr");
    let inc_path = dir.path().join("constants_inc.hr");
    let main_path = dir.path().join("main.hr");

    std::fs::write(
        &helper_path,
        "out cook triple |d-_-b x| ~> d-_-b {uwu}\n    cooked x *_* 3 >_<\n{owo}\n",
    )
    .expect("write math_helpers.hr");
    std::fs::write(&inc_path, "og d-_-b BASE_BONUS ~> 5 >_<\n").expect("write constants_inc.hr");

    let valid_main = "\
~//~ @include constants_inc.hr
tax math_helpers >_<

cook main || ~> d-_-b {uwu}
    fr d-_-b res ~> (triple 10 //) +_+ BASE_BONUS >_<
    cooked res >_<
{owo}
";
    std::fs::write(&main_path, valid_main).expect("write main.hr");
    let main_uri = Url::from_file_path(&main_path).expect("main file Url");

    // Without URI, `triple` and `BASE_BONUS` are unresolved; with URI, 0 diagnostics!
    assert!(
        !generate_diagnostics(valid_main).is_empty(),
        "Expected unresolved symbol error without file URI"
    );
    let diags = generate_diagnostics_with_uri(Some(&main_uri), valid_main);
    assert!(
        diags.is_empty(),
        "Expected 0 diagnostics when tax and @include resolve cleanly, got: {diags:?}"
    );

    // Cross-file goto_definition on `triple` (line 4, col 22) -> jumps to `math_helpers.hr` line 0
    let def_loc = goto_definition_location(&main_uri, valid_main, None, Position::new(4, 22))
        .expect("goto_definition for imported function 'triple'");
    let target_file = def_loc.uri.to_file_path().expect("target file path");
    assert_eq!(
        std::fs::canonicalize(&target_file).expect("canonical target"),
        std::fs::canonicalize(&helper_path).expect("canonical helper")
    );
    assert_eq!(def_loc.range.start.line, 0);

    // Cross-file goto_definition on `BASE_BONUS` (line 4, col 41) -> jumps to `constants_inc.hr`
    let inc_loc = goto_definition_location(&main_uri, valid_main, None, Position::new(4, 41))
        .expect("goto_definition for @include constant 'BASE_BONUS'");
    let inc_target = inc_loc.uri.to_file_path().expect("inc file path");
    assert_eq!(
        std::fs::canonicalize(&inc_target).expect("canonical inc target"),
        std::fs::canonicalize(&inc_path).expect("canonical inc")
    );

    // Type mismatch against imported `triple` signature must report diagnostic on open file line 4
    let bad_call_main = "\
tax math_helpers >_<

cook main || ~> d-_-b {uwu}
    cooked (triple {{not_an_int}} //) >_<
{owo}
";
    let bad_diags = generate_diagnostics_with_uri(Some(&main_uri), bad_call_main);
    assert!(
        !bad_diags.is_empty(),
        "Expected type error when passing string to imported d-_-b function"
    );
    assert_eq!(bad_diags[0].range.start.line, 3);
}

#[test]
fn test_lsp_backend_protocol_roundtrip_and_capabilities() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("build tokio runtime");

    rt.block_on(async {
        let (service, _socket) = LspService::new(HrLangBackend::new);
        let backend = service.inner();

        let init = backend
            .initialize(InitializeParams::default())
            .await
            .expect("initialize ok");
        assert!(init.capabilities.completion_provider.is_some());
        assert!(init.capabilities.signature_help_provider.is_some());
        assert!(init.capabilities.references_provider.is_some());
        assert!(init.capabilities.code_action_provider.is_some());
        assert!(init.capabilities.document_formatting_provider.is_some());
        assert!(init.capabilities.document_symbol_provider.is_some());
        assert!(matches!(
            init.capabilities.rename_provider,
            Some(OneOf::Right(RenameOptions {
                prepare_provider: Some(true),
                ..
            }))
        ));

        let uri = Url::parse("file:///tmp/hr_lsp_backend_roundtrip.hr").expect("parse uri");
        let src = "cook   square |d-_-b val| ~> d-_-b {uwu}\n    cooked val *_* val >_<\n{owo}\n";
        backend
            .did_open(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: uri.clone(),
                    language_id: "hr".to_string(),
                    version: 1,
                    text: src.to_string(),
                },
            })
            .await;

        let fmt_edits = backend
            .formatting(DocumentFormattingParams {
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                options: FormattingOptions::default(),
                work_done_progress_params: WorkDoneProgressParams::default(),
            })
            .await
            .expect("formatting rpc")
            .expect("some edits");
        assert_eq!(fmt_edits.len(), 1);
        assert!(fmt_edits[0].new_text.contains("cook square |d-_-b val|"));

        let syms = backend
            .document_symbol(DocumentSymbolParams {
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                work_done_progress_params: WorkDoneProgressParams::default(),
                partial_result_params: PartialResultParams::default(),
            })
            .await
            .expect("document_symbol rpc");
        assert!(matches!(syms, Some(DocumentSymbolResponse::Nested(v)) if v.len() == 1));

        let ws_edit = backend
            .rename(RenameParams {
                text_document_position: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri: uri.clone() },
                    position: Position::new(0, 10),
                },
                new_name: "compute_sq".to_string(),
                work_done_progress_params: WorkDoneProgressParams::default(),
            })
            .await
            .expect("rename rpc")
            .expect("workspace edit");
        assert!(ws_edit
            .changes
            .as_ref()
            .is_some_and(|m| m.contains_key(&uri)));

        backend.shutdown().await.expect("shutdown ok");
    });
}

#[test]
fn test_lsp_signature_help_slash_args_and_nested_calls() {
    let source = "\
cook clamp |d-_-b val, d-_-b lo, d-_-b hi| ~> d-_-b {uwu}
    cooked val >_<
{owo}
cook add_pair |d-_-b a, d-_-b b| ~> d-_-b {uwu}
    cooked a +_+ b >_<
{owo}
cook main || {uwu}
    clamp (add_pair 1 / 2 //) / 0 / 
{owo}
";
    // Cursor right after `clamp ` (line 7, col 10) -> param 0 (uses line-recovery AST)
    let sig0 = signature_help_at(source, None, Position::new(7, 10)).expect("sig0");
    assert_eq!(sig0.active_parameter, Some(0));
    assert!(sig0.signatures[0].label.contains("cook clamp"));

    // Cursor inside `(add_pair 1 / 2` right after `/ ` (line 7, col 24) -> add_pair param 1
    let sig_inner = signature_help_at(source, None, Position::new(7, 24)).expect("sig_inner");
    assert_eq!(sig_inner.active_parameter, Some(1));
    assert!(sig_inner.signatures[0].label.contains("cook add_pair"));

    // Cursor after `(add_pair 1 / 2 //) / 0 / ` (line 7, col 36) -> clamp param 2
    let sig2 = signature_help_at(source, None, Position::new(7, 36)).expect("sig2");
    assert_eq!(sig2.active_parameter, Some(2));
    assert!(sig2.signatures[0].label.contains("cook clamp"));

    // Stdlib possessive signature help (`math's pow 2 / `)
    let std_src = "cook main || {uwu}\n    math's pow 2 / \n{owo}\n";
    let std_sig = signature_help_at(std_src, None, Position::new(1, 19)).expect("math's pow sig");
    assert_eq!(std_sig.active_parameter, Some(1));
    assert!(std_sig.signatures[0].label.contains("math's pow"));
}

#[test]
fn test_lsp_references_and_code_actions_and_rich_hover() {
    let uri = Url::parse("file:///tmp/hr_lsp_features.hr").expect("uri");
    let source = "\
drip Counter {uwu}
    out d-_-b count >_<
{owo}
cook bump |d-_-b step| ~> d-_-b {uwu}
    fr d-_-b total ~> step >_<
    ~//~ total in comment ignored
    fr $_$ msg ~> {{total in string ignored}} >_<
    ngl msg >_<
    cooked total +_+ step >_<
{owo}
";
    let tokens = crate::lexer::tokenize(source).expect("lex");
    let prog = crate::parser::parse(tokens).expect("parse");

    // 1. References on `total` (line 4, col 15): 2 with declaration, 1 without declaration.
    let refs_with_decl =
        find_references_at(&uri, source, Position::new(4, 15), true).expect("refs");
    assert_eq!(refs_with_decl.len(), 2);
    let refs_no_decl = find_references_at(&uri, source, Position::new(4, 15), false).expect("refs");
    assert_eq!(refs_no_decl.len(), 1);
    assert_eq!(refs_no_decl[0].range.start.line, 8);

    // 2. Richer hover: parameter `step`, local `fr` binding `total`, and struct field `count`.
    let param_hover = hover_at(source, Some(&prog), None, Position::new(8, 22)).expect("param");
    let HoverContents::Markup(param_md) = param_hover.contents else {
        panic!("expected markup hover");
    };
    assert!(
        param_md.value.contains("d-_-b step")
            && param_md.value.contains("Parameter of `cook bump`"),
        "Unexpected param hover: {}",
        param_md.value
    );

    let local_hover = hover_at(source, Some(&prog), None, Position::new(8, 12)).expect("local");
    let HoverContents::Markup(local_md) = local_hover.contents else {
        panic!("expected markup hover");
    };
    assert!(
        local_md.value.contains("fr d-_-b total")
            && local_md.value.contains("Immutable local binding"),
        "Unexpected local hover: {}",
        local_md.value
    );

    let field_hover = hover_at(source, Some(&prog), None, Position::new(1, 15)).expect("field");
    let HoverContents::Markup(field_md) = field_hover.contents else {
        panic!("expected markup hover");
    };
    assert!(
        field_md.value.contains("out d-_-b count") && field_md.value.contains("Counter's count"),
        "Unexpected field hover: {}",
        field_md.value
    );

    // 3. CodeAction quick-fix: `fr` -> `jk` on line 4
    let fr_actions = code_actions_at(
        &uri,
        source,
        tower_lsp::lsp_types::Range::new(Position::new(4, 4), Position::new(4, 6)),
        &[],
    );
    assert!(
        fr_actions.iter().any(|a| matches!(a, tower_lsp::lsp_types::CodeActionOrCommand::CodeAction(ca) if ca.title.contains("jk"))),
        "Expected fr -> jk quick-fix, got: {fr_actions:?}"
    );

    // 4. CodeAction quick-fix: `"hello"` -> `{{hello}}`
    let bad_quote_src = "cook main || {uwu}\n    ngl \"hello world\" >_<\n{owo}\n";
    let diags = generate_diagnostics(bad_quote_src);
    let quote_actions = code_actions_at(
        &uri,
        bad_quote_src,
        tower_lsp::lsp_types::Range::new(Position::new(1, 8), Position::new(1, 21)),
        &diags,
    );
    let Some(tower_lsp::lsp_types::CodeActionOrCommand::CodeAction(ca)) = quote_actions.first()
    else {
        panic!("Expected double-quote quick-fix action, got: {quote_actions:?}");
    };
    let edits = ca
        .edit
        .as_ref()
        .and_then(|e| e.changes.as_ref())
        .and_then(|m| m.get(&uri))
        .expect("quick-fix workspace edits");
    let fixed_src = apply_edits_to_source(bad_quote_src, edits);
    assert!(fixed_src.contains("ngl {{hello world}} >_<"));
    assert!(generate_diagnostics(&fixed_src).is_empty());
}

#[test]
fn test_r1_lsp_signature_help_fallback_offset_and_field_safe_rename() {
    // Line 0 has a lex error ("bad"), forcing `tokenize_prefix_for_call` onto line 1 fallback.
    // Cursor at end of `clamp` (no trailing space yet) must NOT trigger signature help,
    // whereas cursor after `clamp ` MUST trigger signature help.
    let broken_prefix_src = "cook main || {uwu}\n    ngl \"unclosed\n    math's pow\n{owo}\n";
    assert!(
        signature_help_at(broken_prefix_src, None, Position::new(2, 14)).is_none(),
        "Cursor directly at end of callee identifier without space must not open signature help"
    );
    let broken_with_space = "cook main || {uwu}\n    ngl \"unclosed\n    math's pow \n{owo}\n";
    let sig = signature_help_at(broken_with_space, None, Position::new(2, 15))
        .expect("Cursor after space following callee on fallback line must open signature help");
    assert_eq!(sig.active_parameter, Some(0));

    // Renaming local variable `score` must NOT rename struct field decl, struct literal key, or `'s score`.
    let rename_src = "\
drip Player {uwu}
    d-_-b score >_<
{owo}
cook check_it || ~> d-_-b {uwu}
    jk d-_-b score ~> 10 >_<
    fr Player p ~> Player {| score: score |} >_<
    cooked p's score +_+ score >_<
{owo}
";
    let edits = rename_symbol_in_source(rename_src, Position::new(4, 15), "points")
        .expect("rename local score");
    let updated = apply_edits_to_source(rename_src, &edits);
    assert!(
        updated.contains("    d-_-b score >_<"),
        "Struct field declaration must not be renamed:\n{updated}"
    );
    assert!(
        updated.contains("Player {| score: points |}"),
        "Struct literal key must stay `score` while value becomes `points`:\n{updated}"
    );
    assert!(
        updated.contains("cooked p's score +_+ points >_<"),
        "Member access `p's score` must stay `score` while local becomes `points`:\n{updated}"
    );
}
