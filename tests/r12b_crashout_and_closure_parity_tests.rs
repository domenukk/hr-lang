//! Round-12B 5-tier parity and static soundness tests for:
//! - `[HIGH-1]`: `Crashout` destructor parity across `Stmt::Match`, `Expr::MatchExpr`, and `sep` (`TryPropagate`)
//!   on `Option[Guard]`, `Result[Guard, $_$]`, `mood` enums wrapping `Guard`, and tuples wrapping `Guard`.
//! - `[HIGH-2]`: Standalone closure (`\~/ ... /~\`) body type-checking, return-type inference, and calling
//!   local closure / `HrType::Function` variables & inline callees across all 5 execution tiers.

#[cfg(feature = "codegen")]
mod common;

#[cfg(feature = "codegen")]
use hr_lang::{borrow_checker, consent};
use hr_lang::{lexer::tokenize, parser::parse, types};

#[cfg(feature = "codegen")]
fn check_static_pipeline(src: &str) -> Result<(), String> {
    let tokens = tokenize(src).map_err(|e| format!("lex error: {e:?}"))?;
    let mut prog = parse(tokens).map_err(|e| format!("parse error: {e:?}"))?;
    hr_lang::middle::desugar_templates_and_normalize_types(&mut prog.items);
    types::check(&prog).map_err(|e| format!("type error: {e:?}"))?;
    consent::check_consent(&prog).map_err(|e| format!("consent error: {e:?}"))?;
    borrow_checker::check_program(&prog).map_err(|e| format!("borrow error: {e:?}"))?;
    Ok(())
}

#[cfg(feature = "codegen")]
fn assert_r12b_five_tier_parity(src: &str, expected: &[&str]) {
    if let Err(err) = check_static_pipeline(src) {
        panic!("static pipeline rejected valid R12B program: {err}\nsrc:\n{src}");
    }

    let tmp = tempfile::tempdir().expect("tempdir");
    let src_file = tmp.path().join("r12b_case.hr");
    std::fs::write(&src_file, src).expect("write r12b source");
    let llvm_bin = tmp.path().join("r12b_llvm_bin");
    let gcc_bin = tmp.path().join("r12b_gcc_bin");
    let hr_bin = common::hr_binary();

    let check_out = std::process::Command::new(&hr_bin)
        .args(["check", src_file.to_str().unwrap()])
        .output()
        .expect("hr-lang check");
    assert!(
        check_out.status.success(),
        "hr-lang check failed: stderr={}",
        String::from_utf8_lossy(&check_out.stderr)
    );

    let prog = parse(tokenize(src).expect("lex")).expect("parse");
    hr_lang::codegen::compile(
        &prog,
        llvm_bin.to_str().unwrap(),
        hr_lang::codegen::OptLevel::O2,
    )
    .expect("LLVM AOT compile");

    let has_gccjit = match hr_lang::gcc::ffi::LibGccJit::get() {
        Ok(_) => true,
        Err(err) => {
            assert!(
                std::env::var_os("HR_REQUIRE_GCCJIT").is_none(),
                "HR_REQUIRE_GCCJIT is set but libgccjit failed to load: {err:?}"
            );
            false
        }
    };
    if has_gccjit {
        hr_lang::gcc::compile(
            &prog,
            gcc_bin.to_str().unwrap(),
            hr_lang::gcc::GccOptLevel::O2,
        )
        .expect("GCC AOT compile");
    }

    let s_arg = src_file.to_str().unwrap();
    let run_cli = |args: &[&str]| {
        std::process::Command::new(&hr_bin)
            .args(args)
            .output()
            .expect("hr-lang cli")
    };
    let llvm_out = std::process::Command::new(&llvm_bin)
        .output()
        .expect("run llvm_bin");

    for (tier, out) in [
        ("interpreter (run)", run_cli(&["run", s_arg])),
        (
            "adaptive JIT (run --jit)",
            run_cli(&["run", "--jit", s_arg]),
        ),
        ("LLVM MCJIT (jit)", run_cli(&["jit", s_arg])),
        ("LLVM AOT (-O2)", llvm_out),
    ] {
        assert!(
            out.status.success(),
            "{tier} failed (status {:?}): stderr={}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
        let lines: Vec<&str> = std::str::from_utf8(&out.stdout)
            .unwrap()
            .lines()
            .map(str::trim_end)
            .collect();
        assert_eq!(lines, expected, "{tier} parity mismatch");
    }

    if has_gccjit {
        let g_out = std::process::Command::new(&gcc_bin)
            .output()
            .expect("run gcc_bin");
        assert!(
            g_out.status.success(),
            "GCC AOT (-O2) failed (status {:?}): stderr={}",
            g_out.status,
            String::from_utf8_lossy(&g_out.stderr)
        );
        let gcc_lines: Vec<&str> = std::str::from_utf8(&g_out.stdout)
            .unwrap()
            .lines()
            .map(str::trim_end)
            .collect();
        assert_eq!(gcc_lines, expected, "GCC AOT (-O2) parity mismatch");
    }
}

// ── Task 1: [HIGH-1] 5-Tier Crashout Destructor Parity ─────────────────────

#[cfg(feature = "codegen")]
#[test]
fn test_r12b_high1_stmt_match_option_result_enum_and_tuple_crashout_parity() {
    let src = r#"
        aura Crashout {uwu}
            cook on_crashout |me| >_<
        {owo}

        drip Guard {uwu}
            d-_-b id >_<
        {owo}

        lock_in Guard's Crashout {uwu}
            cook on_crashout |me| {uwu}
                ngl ({{drop:}} o_o (my id ~~~> $_$)) >_<
            {owo}
        {owo}

        mood Holder {uwu}
            Wrapped(Guard) >_<
            Empty >_<
        {owo}

        cook make_opt_guard |vibes present, d-_-b id| ~> Option[Guard] {uwu}
            vibe present {uwu}
                cooked bet(Guard {| id: id |}) >_<
            {owo}
            cooked nope >_<
        {owo}

        cook make_res_guard |vibes ok_flag, d-_-b id| ~> Result[Guard, $_$] {uwu}
            vibe ok_flag {uwu}
                cooked nice(Guard {| id: id |}) >_<
            {owo}
            cooked dang({{err}}) >_<
        {owo}

        cook main || {uwu}
            vibe_check make_opt_guard love / 502 // {uwu}
                |> bet(v) => ngl (v's id) >_< xD
                |> nope => ngl 0 >_< xD
            {owo}
            ngl {{after_stmt_match}} >_<

            vibe_check make_res_guard love / 503 // {uwu}
                |> nice(v) => ngl (v's id) >_< xD
                |> dang(e) => ngl e >_< xD
            {owo}
            ngl {{after_res_match}} >_<

            fr Holder h ~> Holder's Wrapped Guard {| id: 504 |} // >_<
            vibe_check h {uwu}
                |> Holder's Wrapped(v) => ngl (v's id) >_< xD
                |> Holder's Empty => ngl 0 >_< xD
            {owo}
            ngl {{after_enum_match}} >_<

            fr (Guard, d-_-b) pair ~> (Guard {| id: 505 |}, 9) >_<
            vibe_check pair {uwu}
                |> (g, n) => ngl ((g's id) +_+ n) >_< xD
            {owo}
            ngl {{after_tuple_match}} >_<
        {owo}

        main // >_<
    "#;

    assert_r12b_five_tier_parity(
        src,
        &[
            "502",
            "drop:502",
            "after_stmt_match",
            "503",
            "drop:503",
            "after_res_match",
            "504",
            "drop:504",
            "after_enum_match",
            "514",
            "drop:505",
            "after_tuple_match",
        ],
    );
}

#[cfg(feature = "codegen")]
#[test]
fn test_r12b_high1_match_expr_inspect_vs_move_and_unwrap_or_crashout_parity() {
    let src = r#"
        aura Crashout {uwu}
            cook on_crashout |me| >_<
        {owo}

        drip Guard {uwu}
            d-_-b id >_<
        {owo}

        lock_in Guard's Crashout {uwu}
            cook on_crashout |me| {uwu}
                ngl ({{drop:}} o_o (my id ~~~> $_$)) >_<
            {owo}
        {owo}

        mood Holder {uwu}
            Wrapped(Guard) >_<
            Empty >_<
        {owo}

        cook make_opt |vibes present, d-_-b id| ~> Option[Guard] {uwu}
            vibe present {uwu}
                cooked bet(Guard {| id: id |}) >_<
            {owo}
            cooked nope >_<
        {owo}

        cook unwrap_or[T] |Option[T] opt, T fallback| ~> T {uwu}
            cooked vibe_check opt {uwu}
                |> bet(v) => v >_< xD
                |> nope => fallback >_< xD
            {owo} >_<
        {owo}

        cook main || {uwu}
            fr d-_-b inspected ~> vibe_check make_opt love / 501 // {uwu}
                |> bet(v) => v's id >_< xD
                |> nope => 0 >_< xD
            {owo} >_<
            ngl inspected >_<

            fr d-_-b wild ~> vibe_check make_opt nah / 599 // {uwu}
                |> _ => 0 >_< xD
            {owo} >_<
            ngl wild >_<

            fr Holder eh ~> Holder's Wrapped Guard {| id: 510 |} // >_<
            fr d-_-b enum_id ~> vibe_check eh {uwu}
                |> Holder's Wrapped(v) => v's id >_< xD
                |> Holder's Empty => 0 >_< xD
            {owo} >_<
            ngl enum_id >_<

            {uwu}
                fr Guard g1 ~> unwrap_or (make_opt love / 81 //) / (Guard {| id: 82 |}) // >_<
                ngl ({{g1:}} o_o (g1's id ~~~> $_$)) >_<
            {owo}
            {uwu}
                fr Guard g2 ~> unwrap_or (make_opt nah / 0 //) / (Guard {| id: 83 |}) // >_<
                ngl ({{g2:}} o_o (g2's id ~~~> $_$)) >_<
            {owo}
        {owo}

        main // >_<
    "#;

    assert_r12b_five_tier_parity(
        src,
        &[
            "drop:501", "501", "0", "drop:510", "510", "drop:82", "g1:81", "drop:81", "g2:83",
            "drop:83",
        ],
    );
}

#[cfg(feature = "codegen")]
#[test]
fn test_r12b_high1_sep_try_propagate_option_and_result_crashout_parity() {
    let src = r#"
        aura Crashout {uwu}
            cook on_crashout |me| >_<
        {owo}

        drip Guard {uwu}
            d-_-b id >_<
        {owo}

        lock_in Guard's Crashout {uwu}
            cook on_crashout |me| {uwu}
                ngl ({{drop:}} o_o (my id ~~~> $_$)) >_<
            {owo}
        {owo}

        cook make_opt |vibes ok_flag, d-_-b id| ~> Option[Guard] {uwu}
            vibe ok_flag {uwu}
                cooked bet(Guard {| id: id |}) >_<
            {owo}
            cooked nope >_<
        {owo}

        cook make_res |vibes ok_flag, d-_-b id| ~> Result[Guard, $_$] {uwu}
            vibe ok_flag {uwu}
                cooked nice(Guard {| id: id |}) >_<
            {owo}
            cooked dang({{fail}}) >_<
        {owo}

        cook forward_opt_sep |Option[Guard] opt_g| ~> Option[Guard] {uwu}
            fr g ~> opt_g sep >_<
            cooked bet(g) >_<
        {owo}

        cook inspect_res_sep |Result[Guard, $_$] res_g| ~> Result[d-_-b, $_$] {uwu}
            fr Guard local_before ~> Guard {| id: 90 |} >_<
            fr g ~> res_g sep >_<
            ngl ({{res_sep:}} o_o (g's id ~~~> $_$)) >_<
            cooked nice((g's id) +_+ (local_before's id)) >_<
        {owo}

        cook discard_opt_sep |Option[Guard] opt_g| ~> Option[d-_-b] {uwu}
            opt_g sep >_<
            ngl {{after_discard_sep}} >_<
            cooked bet(1) >_<
        {owo}

        cook main || {uwu}
            vibe_check forward_opt_sep (make_opt love / 85 //) // {uwu}
                |> bet(g) => ngl ({{sep_ok:}} o_o (g's id ~~~> $_$)) >_< xD
                |> nope => ngl {{sep_nope}} >_< xD
            {owo}

            vibe_check inspect_res_sep (make_res love / 86 //) // {uwu}
                |> nice(n) => ngl ({{sum:}} o_o (n ~~~> $_$)) >_< xD
                |> dang(e) => ngl e >_< xD
            {owo}

            vibe_check inspect_res_sep (make_res nah / 87 //) // {uwu}
                |> nice(n) => ngl n >_< xD
                |> dang(e) => ngl ({{err:}} o_o e) >_< xD
            {owo}

            vibe_check discard_opt_sep (make_opt love / 88 //) // {uwu}
                |> bet(v) => ngl v >_< xD
                |> nope => ngl 0 >_< xD
            {owo}
        {owo}

        main // >_<
    "#;

    assert_r12b_five_tier_parity(
        src,
        &[
            "sep_ok:85",
            "drop:85",
            "res_sep:86",
            "drop:86",
            "drop:90",
            "sum:176",
            "drop:90",
            "err:fail",
            "drop:88",
            "after_discard_sep",
            "1",
        ],
    );
}

// ── Task 2: [HIGH-2] Closure Type-Checking & 5-Tier Local Closure Calls ────

#[test]
fn test_r12b_high2_typechecker_rejects_ill_typed_closures_and_bad_closure_calls() {
    let bad_cases: &[(&str, &str)] = &[
        (
            "expr-body type mismatch inside standalone closure",
            "fr broken ~> \\~/ |d-_-b a| => a +_+ {{not_an_int}} /~\\ >_<\n",
        ),
        (
            "block-body type mismatch inside standalone closure",
            "fr broken_blk ~> \\~/ |d-_-b a| => {uwu} fr d-_-b n ~> {{bad}} >_< cooked n >_< {owo} /~\\ >_<\n",
        ),
        (
            "undefined identifier inside standalone closure",
            "fr ghost_ref ~> \\~/ |d-_-b a| => a +_+ missing_var /~\\ >_<\n",
        ),
        (
            "wrong arity calling local closure (too few args)",
            "fr add ~> \\~/ |d-_-b a, d-_-b b| => a +_+ b /~\\ >_<\nfr d-_-b s ~> add 10 // >_<\n",
        ),
        (
            "wrong arity calling local closure (too many args)",
            "fr add ~> \\~/ |d-_-b a, d-_-b b| => a +_+ b /~\\ >_<\nfr d-_-b s ~> add 1 / 2 / 3 // >_<\n",
        ),
        (
            "wrong argument type calling local closure",
            "fr add ~> \\~/ |d-_-b a, d-_-b b| => a +_+ b /~\\ >_<\nfr d-_-b s ~> add 10 / {{bad}} // >_<\n",
        ),
        (
            "closure return type mismatch on caller binding",
            "fr fmt_num ~> \\~/ |d-_-b x| => {uwu} cooked ({{v:}} o_o (x ~~~> $_$)) >_< {owo} /~\\ >_<\nfr d-_-b wrong ~> fmt_num 7 // >_<\n",
        ),
        (
            "wrong argument type calling inline closure expression",
            "fr d-_-b r ~> (\\~/ |d-_-b x| => x +_+ 1 /~\\) {{bad}} // >_<\n",
        ),
    ];

    for (label, src) in bad_cases {
        let tokens = tokenize(src).expect("lex");
        let mut prog = parse(tokens).expect("parse");
        hr_lang::middle::desugar_templates_and_normalize_types(&mut prog.items);
        let res = types::check(&prog);
        assert!(
            res.is_err(),
            "Expected typechecker to reject [{label}], but it passed!\nsrc:\n{src}"
        );
    }
}

#[cfg(feature = "codegen")]
#[test]
fn test_r12b_high2_local_closures_captures_blocks_and_higher_order_five_tier_parity() {
    let src = "
        cook apply_twice[F] |F f, d-_-b x| ~> d-_-b {uwu}
            cooked f (f x //) // >_<
        {owo}

        cook id_fn[F] |F f| ~> F {uwu}
            cooked f >_<
        {owo}

        cook top_double |d-_-b n| ~> d-_-b {uwu}
            cooked n *_* 2 >_<
        {owo}

        cook main || {uwu}
            ~//~ 1. Expression-body local closure
            fr add ~> \\~/ |d-_-b a, d-_-b b| => a +_+ b /~\\ >_<
            fr d-_-b sum ~> add 10 / 32 // >_<
            ngl sum >_<

            ~//~ 2. Direct inline closure call & 0-arg closure call
            ngl ((\\~/ |d-_-b x| => x +_+ 1 /~\\) 41 //) >_<
            fr forty ~> \\~/ || => 40 /~\\ >_<
            ngl (forty //) >_<

            ~//~ 3. Block-body local closure returning string and int
            fr fmt_num ~> \\~/ |d-_-b x| => {uwu}
                cooked ({{v:}} o_o (x ~~~> $_$)) >_<
            {owo} /~\\ >_<
            ngl (fmt_num 7 //) >_<

            fr clamp_pos ~> \\~/ |d-_-b x| => {uwu}
                vibe x <3 0 {uwu}
                    cooked 0 >_<
                {owo}
                cooked x *_* 3 >_<
            {owo} /~\\ >_<
            ngl (clamp_pos (-_- 5) //) >_<
            ngl (clamp_pos 6 //) >_<

            ~//~ 4. Capturing local closures (int & string)
            fr d-_-b offset ~> 5 >_<
            fr shift ~> \\~/ |d-_-b x| => x +_+ offset /~\\ >_<
            ngl (shift 10 //) >_<

            fr $_$ tag ~> {{item#}} >_<
            fr label_it ~> \\~/ |d-_-b x| => tag o_o (x ~~~> $_$) /~\\ >_<
            ngl (label_it 9 //) >_<

            ~//~ 5. Higher-order function + returned/tuple callees + arr's map & filter
            fr [d-_-b] nums ~> [1, 2, 3, 4] >_<
            fr [d-_-b] shifted ~> nums' map shift // >_<
            ngl (apply_twice shift / 10 //) >_<
            ngl (apply_twice top_double / 3 //) >_<
            ngl ((id_fn add //) 20 / 22 //) >_<
            fr pair ~> (\\~/ |d-_-b z| => z +_+ offset /~\\, 99) >_<
            ngl ((pair's 0) 25 //) >_<
            ngl shifted >_<
            fr [d-_-b] big ~> shifted's filter \\~/ |d-_-b v| => v </3 7 /~\\ // >_<
            ngl big >_<
        {owo}

        main // >_<
    ";

    assert_r12b_five_tier_parity(
        src,
        &[
            "42",
            "42",
            "40",
            "v:7",
            "0",
            "18",
            "15",
            "item#9",
            "20",
            "12",
            "42",
            "30",
            "[6, 7, 8, 9]",
            "[8, 9]",
        ],
    );
}

#[cfg(feature = "codegen")]
#[test]
fn test_r13_void_closure_side_effects_block_locals_and_per_instance_heap_captures_parity() {
    let src = "
        aura Crashout {uwu}
            cook on_crashout |me| >_<
        {owo}

        drip Guard {uwu}
            d-_-b id >_<
        {owo}

        lock_in Guard's Crashout {uwu}
            cook on_crashout |me| {uwu}
                ngl ({{drop:}} o_o (my id ~~~> $_$)) >_<
            {owo}
        {owo}

        cook take_guard |Guard g| ~> d-_-b {uwu}
            cooked g's id >_<
        {owo}

        cook rec |d-_-b depth| {uwu}
            fr d-_-b tag ~> 100 +_+ depth >_<
            fr cb ~> \\~/ || => tag /~\\ >_<
            vibe depth </3 0 {uwu}
                rec (depth -_- 1) // >_<
            {owo}
            ngl (cb //) >_<
        {owo}

        cook eval_two_adders[F] |d-_-b step, F first_adder| {uwu}
            fr d-_-b k ~> step *_* 10 >_<
            fr cur_adder ~> \\~/ |d-_-b x| => x +_+ k /~\\ >_<
            vibe step <3 2 {uwu}
                eval_two_adders 2 / cur_adder // >_<
            {owo} mid {uwu}
                fr [d-_-b] base ~> [1, 2, 3] >_<
                fr [d-_-b] mapped10 ~> base's map first_adder // >_<
                ngl (first_adder 5 //) >_<
                ngl (cur_adder 5 //) >_<
                ngl mapped10 >_<
                fr d-_-b min_v ~> 11 >_<
                fr [d-_-b] gt11 ~> mapped10's filter \\~/ |d-_-b v| => v </3 min_v /~\\ // >_<
                ngl gt11 >_<
            {owo}
        {owo}

        cook main || {uwu}
            ~//~ 1. Void closure calls in statement position & inside ngl
            fr say ~> \\~/ |$_$ msg| => {uwu}
                ngl msg >_<
            {owo} /~\\ >_<
            say {{hi_void}} // >_<
            ngl (say {{hi_void_2}} //) >_<

            ~//~ 2. Block-body closure with local struct binding + field access return
            fr get_id ~> \\~/ |d-_-b n| => {uwu}
                fr Guard g ~> Guard {| id: n |} >_<
                cooked g's id >_<
            {owo} /~\\ >_<
            ngl (get_id 77 //) >_<

            ~//~ 3. Recursive closure captures must not clobber outer frames
            rec 2 // >_<

            ~//~ 4. Two simultaneously live closures from the same site + arr's map & filter
            eval_two_adders 1 / (\\~/ |d-_-b x| => x /~\\) // >_<

            ~//~ 5. Single-use Crashout-consuming closure (called once vs uncalled)
            fr Guard g_called ~> Guard {| id: 88 |} >_<
            fr consume_once ~> \\~/ || => take_guard g_called // /~\\ >_<
            ngl (consume_once //) >_<

            fr Guard g_uncalled ~> Guard {| id: 89 |} >_<
            fr _never_called ~> \\~/ || => take_guard g_uncalled // /~\\ >_<
            ngl {{after_once}} >_<
        {owo}

        main // >_<
    ";

    assert_r12b_five_tier_parity(
        src,
        &[
            "hi_void",
            "hi_void_2",
            "[REDACTED]",
            "drop:77",
            "77",
            "100",
            "101",
            "102",
            "15",
            "25",
            "[11, 12, 13]",
            "[12, 13]",
            "drop:88",
            "88",
            "after_once",
            "drop:89",
        ],
    );
}
