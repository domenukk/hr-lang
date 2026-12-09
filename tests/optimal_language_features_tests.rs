#[cfg(feature = "codegen")]
mod common;

use hr_lang::{
    ast::{Item, Stmt},
    lexer::tokenize,
    optimizer::optimize,
    parser::parse,
};

#[test]
fn test_licm_hoists_invariant_declarations_and_cascades() {
    let source = r#"
        cook test_loop |d-_-b factor, d-_-b offset| ~> d-_-b {uwu}
            jk i ~> 0 >_<
            jk total ~> 0 >_<
            doomscroll i <3 10 {uwu}
                fr inv1 ~> factor *_* 4 +_+ offset >_<
                fr inv2 ~> inv1 *_* 2 >_<
                fr loop_dep ~> inv2 +_+ i >_<
                total ~> total +_+ loop_dep >_<
                i ~> i +_+ 1 >_<
            {owo}
            cooked total >_<
        {owo}
    "#;

    let tokens = tokenize(source).expect("tokenize failed");
    let mut program = parse(tokens).expect("parse failed");
    optimize(&mut program);

    let func = match &program.items[0] {
        Item::Function(f) => f,
        other => panic!("expected function, got {:?}", other),
    };

    let while_idx = func
        .body
        .iter()
        .position(|s| matches!(s, Stmt::While { .. }))
        .expect("while loop must exist");

    assert!(
        while_idx >= 4,
        "inv1 and inv2 must be hoisted before the while loop, found while at index {}",
        while_idx
    );

    let hoisted_names: Vec<String> = func.body[..while_idx]
        .iter()
        .filter_map(|s| match s {
            Stmt::VarDecl { name, .. } | Stmt::ConstDecl { name, .. } => Some(name.clone()),
            _ => None,
        })
        .collect();

    assert!(
        hoisted_names.iter().any(|i| i == "inv1"),
        "inv1 should be hoisted before the while loop, got {:?}",
        hoisted_names
    );
    assert!(
        hoisted_names.iter().any(|i| i == "inv2"),
        "cascading invariant inv2 should be hoisted before the while loop, got {:?}",
        hoisted_names
    );

    if let Stmt::While { body, .. } = &func.body[while_idx] {
        let inside_decls: Vec<String> = body
            .iter()
            .filter_map(|s| match s {
                Stmt::VarDecl { name, .. } | Stmt::ConstDecl { name, .. } => Some(name.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            inside_decls,
            vec!["loop_dep".to_string()],
            "only loop_dep should remain inside the loop body"
        );
    }
}

#[test]
fn test_licm_differential_execution_parity() {
    let source = r#"
        cook compute |d-_-b a, d-_-b b| ~> d-_-b {uwu}
            jk idx ~> 0 >_<
            jk acc ~> 0 >_<
            doomscroll idx <3 50 {uwu}
                fr k1 ~> a *_* 3 +_+ b >_<
                fr k2 ~> k1 +_+ 7 >_<
                acc ~> acc +_+ k2 +_+ idx >_<
                idx ~> idx +_+ 1 >_<
            {owo}
            cooked acc >_<
        {owo}

        compute 5 / 11 // >_<
    "#;

    let tokens = tokenize(source).expect("tokenize failed");
    let unopt_program = parse(tokens).expect("parse failed");
    let mut opt_program = unopt_program.clone();
    optimize(&mut opt_program);

    let res_unopt = hr_lang::interpreter::interpret(&unopt_program).expect("unopt run failed");
    let res_opt = hr_lang::interpreter::interpret(&opt_program).expect("opt run failed");
    assert_eq!(
        format!("{:?}", res_unopt),
        format!("{:?}", res_opt),
        "LICM-optimized execution must match unoptimized execution exactly"
    );
}

#[cfg(feature = "codegen")]
#[test]
fn test_bidirectional_generic_type_inference_and_unification() {
    use hr_lang::{ast::types::HrType, codegen::monomorphize::unify_types};
    use rustc_hash::FxHashMap as HashMap;

    let type_params = vec!["T".to_string(), "U".to_string()];
    let mut subst = HashMap::default();

    // Unify Tuple(Array(T), Option(U)) with Tuple(Array(Str), Option(Bool))
    let formal = HrType::Tuple(vec![
        HrType::Array(Box::new(HrType::Named("T".to_string()))),
        HrType::Option(Box::new(HrType::Named("U".to_string()))),
    ]);
    let actual = HrType::Tuple(vec![
        HrType::Array(Box::new(HrType::Str)),
        HrType::Option(Box::new(HrType::Bool)),
    ]);

    unify_types(&formal, &actual, &type_params, &mut subst);

    assert_eq!(subst.get("T"), Some(&HrType::Str));
    assert_eq!(subst.get("U"), Some(&HrType::Bool));
}

#[cfg(feature = "codegen")]
#[test]
fn test_dwarf_debug_info_emission_in_llvm_ir() {
    let source = r#"
        cook square |d-_-b n| ~> d-_-b {uwu}
            fr res ~> n *_* n >_<
            cooked res >_<
        {owo}

        fr val ~> square 9 // >_<
        ngl val >_<
    "#;

    let tokens = tokenize(source).expect("tokenize failed");
    let program = parse(tokens).expect("parse failed");

    let tmp_dir = tempfile::tempdir().expect("tempdir failed");
    let ll_path = tmp_dir.path().join("debug_test.ll");
    let ll_str = ll_path.to_str().unwrap();

    hr_lang::codegen::compile_to_llvm_ir(&program, ll_str, hr_lang::codegen::OptLevel::O0)
        .expect("LLVM IR emission with DWARF debug info must succeed");

    let ir_content = std::fs::read_to_string(&ll_path).expect("must read emitted .ll");
    assert!(
        ir_content.contains("!DICompileUnit"),
        "LLVM IR must contain !DICompileUnit DWARF metadata"
    );
    assert!(
        ir_content.contains("!DISubprogram"),
        "LLVM IR must contain !DISubprogram DWARF metadata for functions"
    );
    assert!(
        ir_content.contains("!DILocation"),
        "LLVM IR must contain !DILocation line/column source mapping metadata"
    );
    assert!(
        ir_content.contains("Debug Info Version"),
        "LLVM IR must contain Debug Info Version module flag"
    );
}

#[cfg(feature = "codegen")]
#[test]
fn test_short_showcase_four_tier_parity() {
    let source = std::fs::read_to_string("examples/short_showcase.hr")
        .expect("examples/short_showcase.hr must exist");
    let tokens = tokenize(&source).expect("tokenize short_showcase.hr failed");
    let program = parse(tokens).expect("parse short_showcase.hr failed");

    let mut env = hr_lang::interpreter::env::Env::new();
    let src_dir = std::path::Path::new("examples").to_path_buf();
    env.set_module_search_path(src_dir);
    hr_lang::interpreter::interpret_with_env(&program, &mut env).expect("interpreter run failed");
    let interp_all = env.get_output().to_vec();
    let expected_stdout: Vec<String> = interp_all
        .iter()
        .filter(|l| !l.contains("Compliance warning"))
        .cloned()
        .collect();
    let expected_stderr = vec!["⚠️ Compliance warning issued".to_string()];

    let tmp_dir = tempfile::tempdir().expect("tempdir failed");
    let llvm_bin = tmp_dir.path().join("short_showcase_llvm");
    hr_lang::codegen::compile(
        &program,
        llvm_bin.to_str().expect("utf8 path"),
        hr_lang::codegen::OptLevel::O3,
    )
    .expect("LLVM compilation of short_showcase.hr must succeed");
    let llvm_out = std::process::Command::new(&llvm_bin)
        .output()
        .expect("run LLVM binary");
    assert!(llvm_out.status.success(), "LLVM binary exited non-zero");
    let llvm_stdout: Vec<String> = String::from_utf8_lossy(&llvm_out.stdout)
        .lines()
        .map(String::from)
        .collect();
    let llvm_stderr: Vec<String> = String::from_utf8_lossy(&llvm_out.stderr)
        .lines()
        .map(String::from)
        .collect();
    assert_eq!(
        expected_stdout, llvm_stdout,
        "LLVM compiled stdout must match interpreter stdout on short_showcase.hr"
    );
    assert_eq!(
        expected_stderr, llvm_stderr,
        "LLVM compiled stderr must match interpreter stderr on short_showcase.hr"
    );

    if gccjit_available_or_skip("test_short_showcase_four_tier_parity") {
        let gcc_bin = tmp_dir.path().join("short_showcase_gcc");
        hr_lang::gcc::compile(
            &program,
            gcc_bin.to_str().expect("utf8 path"),
            hr_lang::gcc::GccOptLevel::O3,
        )
        .expect("GCC compilation of short_showcase.hr must succeed");
        let gcc_out = std::process::Command::new(&gcc_bin)
            .output()
            .expect("run GCC binary");
        assert!(gcc_out.status.success(), "GCC binary exited non-zero");
        let gcc_stdout: Vec<String> = String::from_utf8_lossy(&gcc_out.stdout)
            .lines()
            .map(String::from)
            .collect();
        let gcc_stderr: Vec<String> = String::from_utf8_lossy(&gcc_out.stderr)
            .lines()
            .map(String::from)
            .collect();
        assert_eq!(
            expected_stdout, gcc_stdout,
            "GCC compiled stdout must match interpreter stdout on short_showcase.hr"
        );
        assert_eq!(
            expected_stderr, gcc_stderr,
            "GCC compiled stderr must match interpreter stderr on short_showcase.hr"
        );
    }
}

#[cfg(feature = "codegen")]
#[test]
fn test_mega_showcase_four_tier_parity() {
    let source =
        std::fs::read_to_string("examples/showcase.hr").expect("examples/showcase.hr must exist");
    let tokens = tokenize(&source).expect("tokenize showcase.hr failed");
    let program = parse(tokens).expect("parse showcase.hr failed");

    // Tier 1: Interpreter
    let mut env = hr_lang::interpreter::env::Env::new();
    let src_dir = std::path::Path::new("examples").to_path_buf();
    env.set_module_search_path(src_dir);
    hr_lang::interpreter::interpret_with_env(&program, &mut env).expect("interpreter run failed");
    let interp_all = env.get_output().to_vec();
    let interp_joined = interp_all.join("\n");
    let expected_stdout: Vec<String> = interp_joined
        .lines()
        .filter(|l| !l.contains("warning goes to stderr"))
        .map(String::from)
        .collect();

    // Tier 2: Native LLVM JIT
    let hr_bin = &common::hr_binary();
    let jit_out = std::process::Command::new(hr_bin)
        .args(["jit", "examples/showcase.hr"])
        .output()
        .expect("run JIT on showcase.hr");
    assert!(jit_out.status.success(), "JIT exited non-zero");
    let jit_stdout: Vec<String> = String::from_utf8_lossy(&jit_out.stdout)
        .lines()
        .map(String::from)
        .collect();
    assert_eq!(
        expected_stdout, jit_stdout,
        "Native LLVM JIT stdout must match interpreter stdout on showcase.hr"
    );

    // Tier 3: LLVM AOT
    let tmp_dir = tempfile::tempdir().expect("tempdir failed");
    let llvm_bin = tmp_dir.path().join("mega_showcase_llvm");
    hr_lang::codegen::compile(
        &program,
        llvm_bin.to_str().expect("utf8 path"),
        hr_lang::codegen::OptLevel::O3,
    )
    .expect("LLVM compilation of showcase.hr must succeed");
    let llvm_out = std::process::Command::new(&llvm_bin)
        .output()
        .expect("run LLVM binary");
    assert!(llvm_out.status.success(), "LLVM binary exited non-zero");
    let llvm_stdout: Vec<String> = String::from_utf8_lossy(&llvm_out.stdout)
        .lines()
        .map(String::from)
        .collect();
    assert_eq!(
        expected_stdout, llvm_stdout,
        "LLVM compiled stdout must match interpreter stdout on showcase.hr"
    );

    // Tier 4: GCC AOT
    if gccjit_available_or_skip("test_mega_showcase_four_tier_parity") {
        let gcc_bin = tmp_dir.path().join("mega_showcase_gcc");
        hr_lang::gcc::compile(
            &program,
            gcc_bin.to_str().expect("utf8 path"),
            hr_lang::gcc::GccOptLevel::O3,
        )
        .expect("GCC compilation of showcase.hr must succeed");
        let gcc_out = std::process::Command::new(&gcc_bin)
            .output()
            .expect("run GCC binary");
        assert!(gcc_out.status.success(), "GCC binary exited non-zero");
        let gcc_stdout: Vec<String> = String::from_utf8_lossy(&gcc_out.stdout)
            .lines()
            .map(String::from)
            .collect();
        assert_eq!(
            expected_stdout, gcc_stdout,
            "GCC compiled stdout must match interpreter stdout on showcase.hr"
        );
    }
}

#[test]
#[cfg(feature = "codegen")]
fn test_four_tier_examples_differential_regressions() {
    let hr_bin = &common::hr_binary();
    let tmp_dir = tempfile::tempdir().expect("tempdir failed");
    let examples = [
        "examples/todo_list.hr",
        "examples/factorial.hr",
        "examples/consent_demo.hr",
        "examples/regex_demo.hr",
        "examples/template_demo.hr",
        "examples/file_io.hr",
    ];

    for example in examples {
        let run_out = std::process::Command::new(hr_bin)
            .args(["run", example])
            .output()
            .expect("run interpreter");
        assert!(run_out.status.success(), "run failed on {example}");
        let expected = String::from_utf8_lossy(&run_out.stdout).into_owned();

        let jit_out = std::process::Command::new(hr_bin)
            .args(["jit", example])
            .output()
            .expect("run jit");
        assert!(jit_out.status.success(), "jit failed on {example}");
        let jit_stdout = String::from_utf8_lossy(&jit_out.stdout).into_owned();
        assert_eq!(expected, jit_stdout, "JIT mismatch on {example}");

        let stem = std::path::Path::new(example)
            .file_stem()
            .and_then(|s| s.to_str())
            .expect("example file must have valid UTF-8 stem");
        let llvm_bin = tmp_dir.path().join(format!("{stem}_llvm"));
        let b_llvm = std::process::Command::new(hr_bin)
            .args([
                "build",
                "--backend",
                "llvm",
                example,
                "-o",
                llvm_bin.to_str().expect("utf8"),
            ])
            .output()
            .expect("build llvm");
        assert!(b_llvm.status.success(), "LLVM build failed on {example}");
        let r_llvm = std::process::Command::new(&llvm_bin)
            .output()
            .expect("run llvm");
        assert!(r_llvm.status.success(), "LLVM run failed on {example}");
        assert_eq!(
            expected,
            String::from_utf8_lossy(&r_llvm.stdout),
            "LLVM AOT mismatch on {example}"
        );

        if gccjit_available_or_skip("test_four_tier_examples_differential_regressions") {
            let gcc_bin = tmp_dir.path().join(format!("{stem}_gcc"));
            let b_gcc = std::process::Command::new(hr_bin)
                .args([
                    "build",
                    "--backend",
                    "gcc",
                    example,
                    "-o",
                    gcc_bin.to_str().expect("utf8"),
                ])
                .output()
                .expect("build gcc");
            assert!(
                b_gcc.status.success(),
                "GCC build failed on {example}: {}",
                String::from_utf8_lossy(&b_gcc.stderr)
            );
            let r_gcc = std::process::Command::new(&gcc_bin)
                .output()
                .expect("run gcc");
            assert!(r_gcc.status.success(), "GCC run failed on {example}");
            assert_eq!(
                expected,
                String::from_utf8_lossy(&r_gcc.stdout),
                "GCC AOT mismatch on {example}"
            );
        }
    }
}

#[test]
fn test_interprocedural_and_local_const_propagation_with_shadowing() {
    let source = r#"
        og d-_-b GLOBAL_FACTOR ~> 7 >_<
        og vibes DEAD_FLAG ~> nah >_<

        cook compute_folded |d-_-b shadowed| ~> d-_-b {uwu}
            og d-_-b LOCAL_STEP ~> 6 >_<
            vibe DEAD_FLAG {uwu}
                cooked 999999 >_<
            {owo}
            fr folded ~> GLOBAL_FACTOR *_* LOCAL_STEP >_<
            cooked folded +_+ shadowed >_<
        {owo}

        cook compute_shadowed |d-_-b GLOBAL_FACTOR| ~> d-_-b {uwu}
            cooked GLOBAL_FACTOR +_+ 1 >_<
        {owo}

        fr a ~> compute_folded 8 // >_<
        fr b ~> compute_shadowed 10 // >_<
        a +_+ b >_<
    "#;

    let tokens = tokenize(source).expect("tokenize failed");
    let mut program = parse(tokens).expect("parse failed");
    optimize(&mut program);

    let func = match &program.items[2] {
        Item::Function(f) => f,
        other => panic!("expected compute_folded function, got {:?}", other),
    };
    // The `vibe DEAD_FLAG` block must be eliminated by constant propagation + dead-branch elimination,
    // and `GLOBAL_FACTOR *_* LOCAL_STEP` must fold to `IntLit { value: 42 }`.
    assert!(
        !func.body.iter().any(|s| matches!(s, Stmt::If { .. })),
        "dead branch gated by og DEAD_FLAG ~> nah must be eliminated inside function"
    );
    let folded_decl = func
        .body
        .iter()
        .find_map(|s| match s {
            Stmt::VarDecl { name, value, .. } if name == "folded" => Some(value),
            _ => None,
        })
        .expect("folded VarDecl must exist");
    assert!(
        matches!(folded_decl, hr_lang::ast::Expr::IntLit { value: 42, .. }),
        "GLOBAL_FACTOR * LOCAL_STEP should fold to 42, got {:?}",
        folded_decl
    );

    let res = hr_lang::interpreter::interpret(&program).expect("interpret failed");
    assert_eq!(format!("{res}"), "61");

    #[cfg(feature = "codegen")]
    {
        let llvm_ret = hr_lang::codegen::jit_run(&program).expect("LLVM JIT failed");
        assert_eq!(llvm_ret, 61);
    }

    if gccjit_available_or_skip("test_interprocedural_and_local_const_propagation_with_shadowing") {
        let gcc_ret = hr_lang::gcc::jit_run(&program, None).expect("GCC JIT failed");
        assert_eq!(gcc_ret, 61);
    }
}

const REQUIRE_GCCJIT_ENV: &str = "HR_REQUIRE_GCCJIT";

fn gccjit_available_or_skip(test_name: &str) -> bool {
    if let Err(err) = hr_lang::gcc::ffi::LibGccJit::get() {
        assert!(
            std::env::var_os(REQUIRE_GCCJIT_ENV).is_none(),
            "{test_name}: {REQUIRE_GCCJIT_ENV} is set but libgccjit failed to load: {err:?}"
        );
        eprintln!("note: skipping {test_name} GCC check (libgccjit unavailable)");
        return false;
    }
    true
}

#[test]
fn test_licm_for_loop_hoists_invariants() {
    let source = r#"
        cook sum_with_for_invariant |d-_-b scale, d-_-b bias| ~> d-_-b {uwu}
            jk acc ~> 0 >_<
            grind idx <-- 0..20 {uwu}
                fr inv_step ~> scale *_* 5 +_+ bias >_<
                fr inv_double ~> inv_step *_* 2 >_<
                acc ~> acc +_+ inv_double +_+ idx >_<
            {owo}
            cooked acc >_<
        {owo}
    "#;

    let tokens = tokenize(source).expect("tokenize failed");
    let mut program = parse(tokens).expect("parse failed");
    optimize(&mut program);

    let func = match &program.items[0] {
        Item::Function(f) => f,
        other => panic!("expected function, got {:?}", other),
    };
    let for_idx = func
        .body
        .iter()
        .position(|s| matches!(s, Stmt::For { .. }))
        .expect("for loop must exist");
    assert!(
        for_idx >= 3,
        "inv_step and inv_double must be hoisted before the for loop, found for at index {}",
        for_idx
    );
}

#[test]
fn test_optimizer_folds_if_expr_and_struct_tuple_field_access() {
    let source = r#"
        drip Pair {uwu}
            d-_-b first >_<
            d-_-b second >_<
        {owo}

        cook compute_static || ~> d-_-b {uwu}
            fr s_val ~> Pair {| first: 10, second: 32 |}'s second >_<
            fr t_val ~> (7, 15, 29)@[1] >_<
            fr t_len ~> #(4, 5, 6, 7) >_<
            fr branch_val ~> vibe love {uwu} 100 >_< {owo} mid {uwu} 999 >_< {owo} >_<
            cooked s_val +_+ t_val +_+ t_len +_+ branch_val >_<
        {owo}

        compute_static // >_<
    "#;

    let tokens = tokenize(source).expect("tokenize failed");
    let mut program = parse(tokens).expect("parse failed");
    optimize(&mut program);

    let func = match &program.items[1] {
        Item::Function(f) => f,
        other => panic!("expected function, got {:?}", other),
    };
    for (var_name, expected_lit) in [
        ("s_val", 32),
        ("t_val", 15),
        ("t_len", 4),
        ("branch_val", 100),
    ] {
        let val_expr = func
            .body
            .iter()
            .find_map(|s| match s {
                Stmt::VarDecl { name, value, .. } if name == var_name => Some(value),
                _ => None,
            })
            .unwrap_or_else(|| panic!("expected VarDecl {var_name}"));
        assert!(
            matches!(val_expr, hr_lang::ast::Expr::IntLit { value, .. } if *value == expected_lit),
            "{var_name} should fold to IntLit({expected_lit}), got {val_expr:?}"
        );
    }

    let res = hr_lang::interpreter::interpret(&program).expect("interpret failed");
    assert_eq!(format!("{res}"), "151");
}

#[test]
fn test_in_place_concat_and_int_arith_assignment_parity() {
    let source = r#"
        cook accum_all |d-_-b limit| ~> $_$ {uwu}
            jk sum ~> 0 >_<
            jk prod ~> 1 >_<
            jk buf ~> {{start:}} >_<
            grind i <-- 1..=limit {uwu}
                sum ~> sum +_+ i >_<
                sum ~> sum -_- 1 >_<
                prod ~> prod *_* 3 >_<
                buf ~> buf o_o {{x}} >_<
            {owo}
            fr total_str ~> (sum +_+ prod) ~~~> $_$ >_<
            cooked buf o_o {{:}} o_o total_str >_<
        {owo}

        ngl accum_all 4 // >_<
    "#;

    let tokens = tokenize(source).expect("tokenize failed");
    let mut program = parse(tokens).expect("parse failed");
    optimize(&mut program);

    let mut env = hr_lang::interpreter::env::Env::new();
    hr_lang::interpreter::interpret_with_env(&program, &mut env).expect("interpret failed");
    assert_eq!(env.get_output(), &["start:xxxx:87"]);
}

#[test]
fn test_sharded_handle_registry_multithreaded_stress() {
    let mut threads = Vec::new();
    for tid in 0..8i64 {
        threads.push(std::thread::spawn(move || unsafe {
            for iter in 0..500i64 {
                let h = hr_runtime::hr_struct_new();
                hr_runtime::hr_struct_set_field(h, c"tid".as_ptr(), tid);
                hr_runtime::hr_struct_set_field(h, c"iter".as_ptr(), iter);
                hr_runtime::hr_struct_set_field(h, c"sum".as_ptr(), tid + iter);
                hr_runtime::hr_struct_set_field(h, c"prod".as_ptr(), tid * iter);
                hr_runtime::hr_struct_set_field(h, c"extra_overflow_field".as_ptr(), iter * 3);
                assert_eq!(hr_runtime::hr_struct_get_field(h, c"tid".as_ptr()), tid);
                assert_eq!(hr_runtime::hr_struct_get_field(h, c"iter".as_ptr()), iter);
                assert_eq!(
                    hr_runtime::hr_struct_get_field(h, c"sum".as_ptr()),
                    tid + iter
                );
                assert_eq!(
                    hr_runtime::hr_struct_get_field(h, c"prod".as_ptr()),
                    tid * iter
                );
                assert_eq!(
                    hr_runtime::hr_struct_get_field(h, c"extra_overflow_field".as_ptr()),
                    iter * 3
                );
                let cloned = hr_runtime::hr_clone(h);
                hr_runtime::hr_struct_set_field(cloned, c"sum".as_ptr(), -1);
                assert_eq!(
                    hr_runtime::hr_struct_get_field(h, c"sum".as_ptr()),
                    tid + iter
                );
                assert_eq!(hr_runtime::hr_struct_get_field(cloned, c"sum".as_ptr()), -1);
            }
        }));
    }
    for t in threads {
        t.join().expect("thread panicked");
    }
}

#[test]
fn test_mood_enum_four_tier_parity() {
    let source = "\
        mood Phase {uwu}\n\
            Dormant >_<\n\
            Active >_<\n\
            Critical >_<\n\
        {owo}\n\
        cook phase_weight |Phase p| ~> d-_-b {uwu}\n\
            vibe_check p {uwu}\n\
                |> Phase's Dormant => {uwu} cooked 10 >_< {owo} xD\n\
                |> Phase's Active => {uwu} cooked 25 >_< {owo} xD\n\
                |> Critical => {uwu} cooked 99 >_< {owo} xD\n\
            {owo}\n\
        {owo}\n\
        cook classify |d-_-b x| ~> d-_-b {uwu}\n\
            vibe x <3 0 {uwu}\n\
                cooked (phase_weight Phase's Dormant //) >_<\n\
            {owo} hold x =_= 0 {uwu}\n\
                cooked (phase_weight Phase's Active //) >_<\n\
            {owo} mid {uwu}\n\
                cooked (phase_weight Critical //) >_<\n\
            {owo}\n\
        {owo}\n\
        fr a ~> classify (-_- 5) // >_<\n\
        fr b ~> classify 0 // >_<\n\
        fr c ~> classify 7 // >_<\n\
        a +_+ b +_+ c >_<\n\
    ";

    let tokens = tokenize(source).expect("tokenize failed");
    let mut program = parse(tokens).expect("parse failed");
    hr_lang::types::check(&program).expect("typecheck failed");
    optimize(&mut program);

    let interp_val = hr_lang::interpreter::interpret(&program).expect("interpret failed");
    assert_eq!(format!("{interp_val}"), "134");

    #[cfg(feature = "codegen")]
    {
        let llvm_val = hr_lang::codegen::jit_run(&program).expect("llvm jit failed");
        assert_eq!(llvm_val, 134);
    }

    if gccjit_available_or_skip("test_licm_hoists_invariant_and_gcc_parity") {
        let gcc_val = hr_lang::gcc::jit_run(&program, None).expect("gcc jit failed");
        assert_eq!(gcc_val, 134);
    }
}

#[test]
fn test_custom_plot_armor_struct_copies_without_ghosting() {
    let source = r#"
        drip Vec2 {uwu}
            d-_-b x >_<
            d-_-b y >_<
        {owo}

        aura PlotArmor {uwu} {owo}

        lock_in Vec2's PlotArmor {uwu} {owo}

        cook main || {uwu}
            fr Vec2 v1 ~> Vec2 {| x: 10, y: 20 |} >_<
            fr Vec2 v2 ~> v1 >_<
            ngl v1's x +_+ v2's y >_<
        {owo}
    "#;
    let tokens = tokenize(source).expect("tokenize failed");
    let program = parse(tokens).expect("parse failed");
    hr_lang::types::check(&program).expect("typecheck failed");
    hr_lang::consent::check_consent(&program)
        .expect("PlotArmor struct should copy without ghosting in consent checker");
    hr_lang::borrow_checker::check_program(&program)
        .expect("PlotArmor struct should copy without move error in NLL borrow checker");
}

#[test]
fn test_custom_plot_armor_and_crashout_mutual_exclusion() {
    let source = r#"
        drip Handle {uwu}
            d-_-b id >_<
        {owo}

        aura PlotArmor {uwu} {owo}
        aura Crashout {uwu}
            cook on_crashout |me| >_<
        {owo}

        lock_in Handle's PlotArmor {uwu} {owo}
        lock_in Handle's Crashout {uwu}
            cook on_crashout |me| {uwu}
                ngl {{dropping}} >_<
            {owo}
        {owo}
    "#;
    let tokens = tokenize(source).expect("tokenize failed");
    let program = parse(tokens).expect("parse failed");
    let type_err = hr_lang::types::check(&program)
        .expect_err("typechecker must reject PlotArmor + Crashout on same struct");
    assert!(
        type_err[0].message.contains("Crashout") && type_err[0].message.contains("PlotArmor"),
        "unexpected type error: {}",
        type_err[0].message
    );
    let consent_err = hr_lang::consent::check_consent(&program)
        .expect_err("consent checker must reject PlotArmor + Crashout on same struct");
    assert!(
        consent_err[0].message.contains("Crashout") && consent_err[0].message.contains("PlotArmor"),
        "unexpected consent error: {}",
        consent_err[0].message
    );
}

#[test]
fn test_custom_plot_armor_rejects_non_plot_armor_field() {
    let source = r#"
        drip NamedRecord {uwu}
            d-_-b id >_<
            $_$ label >_<
        {owo}

        aura PlotArmor {uwu} {owo}

        lock_in NamedRecord's PlotArmor {uwu} {owo}
    "#;
    let tokens = tokenize(source).expect("tokenize failed");
    let program = parse(tokens).expect("parse failed");
    let type_err = hr_lang::types::check(&program)
        .expect_err("typechecker must reject PlotArmor on struct with String field");
    assert!(
        type_err[0].message.contains("PlotArmor") && type_err[0].message.contains("label"),
        "unexpected type error: {}",
        type_err[0].message
    );
    let consent_err = hr_lang::consent::check_consent(&program)
        .expect_err("consent checker must reject PlotArmor on struct with String field");
    assert!(
        consent_err[0].message.contains("PlotArmor") && consent_err[0].message.contains("label"),
        "unexpected consent error: {}",
        consent_err[0].message
    );
}

#[test]
fn test_consent_field_assignment_conflict_and_disjoint_mutation() {
    let bad_source = r#"
        drip Pair {uwu}
            d-_-b a >_<
            d-_-b b >_<
        {owo}
        cook main || {uwu}
            jk Pair p ~> Pair {| a: 1, b: 2 |} >_<
            fr ra ~> &p's a >_<
            p's a ~> 99 >_<
            ngl ra >_<
        {owo}
    "#;
    let bad_tokens = tokenize(bad_source).expect("tokenize failed");
    let bad_program = parse(bad_tokens).expect("parse failed");
    let err = hr_lang::consent::check_consent(&bad_program)
        .expect_err("mutating borrowed field must be rejected by consent checker");
    assert!(
        err[0].message.contains("CEASE AND DESIST"),
        "unexpected consent error: {}",
        err[0].message
    );

    let good_source = r#"
        drip Pair {uwu}
            d-_-b a >_<
            d-_-b b >_<
        {owo}
        cook main || {uwu}
            jk Pair p ~> Pair {| a: 1, b: 2 |} >_<
            fr ra ~> &p's a >_<
            p's b ~> 99 >_<
            ngl ra >_<
        {owo}
    "#;
    let good_tokens = tokenize(good_source).expect("tokenize failed");
    let good_program = parse(good_tokens).expect("parse failed");
    hr_lang::consent::check_consent(&good_program)
        .expect("mutating disjoint field p's b while p's a is borrowed should succeed");
    hr_lang::borrow_checker::check_program(&good_program)
        .expect("NLL borrow checker should allow mutating disjoint field p's b");
}

#[test]
fn test_side_quest_reference_capture_rejected_by_consent() {
    let source = r#"
        cook main || {uwu}
            fr d-_-b x ~> 42 >_<
            fr rx ~> &x >_<
            fr worker ~> side_quest {uwu}
                cooked *rx >_<
            {owo} >_<
        {owo}
    "#;
    let tokens = tokenize(source).expect("tokenize failed");
    let program = parse(tokens).expect("parse failed");
    let err = hr_lang::consent::check_consent(&program)
        .expect_err("side_quest capturing a reference must be rejected");
    assert!(
        err[0].message.contains("#T-001") && err[0].message.contains("THREAD SHARING VIOLATION"),
        "unexpected consent error: {}",
        err[0].message
    );
}
