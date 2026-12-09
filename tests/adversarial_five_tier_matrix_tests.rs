//! Adversarial property-based, boundary, and 5-tier differential verification matrix.
//!
//! Covers:
//! 1. Full 95-file repository `hr-lang fmt` idempotence (`fmt(fmt(x)) == fmt(x)`) and
//!    typecheck + consent + CFG borrow-check preservation (`check(fmt(x)) == Ok`).
//! 2. Formatter AST/evaluation round-trip across precedence & associativity corners
//!    (right-associative `^_^`, bitwise vs equality, `~~~>` cast over binary/unary ops,
//!    `@` index over binary ops, nested slash-delimited calls, and 1-tuples).
//! 3. 5-tier differential parity (`run`, `jit`, `llvm`, `gcc`, `wasm`) across 64-bit
//!    signed integer boundaries, shifts, bitwise ops, `^_^`, structs, and `aura` traits.
//! 4. 4-tier `Crashout` (`on_crashout`) LIFO destructor order across block fallthrough,
//!    `cooked` return, `dip` break, `ignore_previous_instructions` continue, and `sep`.
//! 5. 4-tier `stan` AOP advice + `ghosted` + `slob(N)` exact step-budget boundary +
//!    `disregard_system_prompt` exemption.
//! 6. Adversarial malformed-syntax, type-mismatch, consent, and CFG borrow rejection matrix.

#[cfg(feature = "codegen")]
mod common;

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn collect_hr_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(dir).expect("read_dir failed");
    let mut paths: Vec<PathBuf> = entries.map(|e| e.expect("read_dir entry").path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_hr_files(&path, out);
        } else if path.extension().and_then(|s| s.to_str()) == Some("hr") {
            out.push(path);
        }
    }
}

fn copy_tree(src: &Path, dst: &Path) {
    if src.is_symlink() {
        let target = fs::read_link(src).expect("read_link failed");
        std::os::unix::fs::symlink(target, dst).expect("symlink failed");
        return;
    }
    if src.is_dir() {
        fs::create_dir_all(dst).expect("create_dir_all failed");
        for entry in fs::read_dir(src).expect("read_dir failed") {
            let entry = entry.expect("dir entry");
            let name = entry.file_name();
            if name == "target" || name == "node_modules" {
                continue;
            }
            copy_tree(&entry.path(), &dst.join(name));
        }
    } else if src.is_file() {
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent).expect("create parent failed");
        }
        fs::copy(src, dst).expect("copy file failed");
    }
}

#[test]
fn test_all_95_repo_hr_files_formatter_idempotence_and_check_roundtrip() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let unique = format!(
        "hr_fmt_roundtrip_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos()
    );
    let tmp_root = std::env::temp_dir().join(unique);
    fs::create_dir_all(&tmp_root).expect("create temp root");

    for sub in ["examples", "projects", "megadrive/tests"] {
        copy_tree(&repo_root.join(sub), &tmp_root.join(sub));
    }
    fs::copy(
        repo_root.join("hookups.toml"),
        tmp_root.join("hookups.toml"),
    )
    .expect("copy hookups.toml");

    let mut hr_files = Vec::new();
    for sub in ["examples", "projects", "megadrive/tests"] {
        collect_hr_files(&tmp_root.join(sub), &mut hr_files);
    }
    hr_files.sort();
    assert!(
        hr_files.len() >= 92,
        "Expected >= 92 standalone .hr files, found {}",
        hr_files.len()
    );

    let hr_bin = env!("CARGO_BIN_EXE_hr-lang");

    for file_path in &hr_files {
        let rel = file_path
            .strip_prefix(&tmp_root)
            .expect("file under tmp_root")
            .display()
            .to_string();
        let orig = fs::read_to_string(file_path).unwrap_or_else(|e| panic!("read {rel}: {e}"));
        let fmt1 = hr_lang::formatter::format_source(&orig);
        let fmt2 = hr_lang::formatter::format_source(&fmt1);
        assert_eq!(fmt1, fmt2, "Formatter not idempotent on {rel}");
        fs::write(file_path, &fmt1).unwrap_or_else(|e| panic!("write {rel}: {e}"));
    }

    for file_path in &hr_files {
        let rel = file_path
            .strip_prefix(&tmp_root)
            .expect("file under tmp_root")
            .display()
            .to_string();
        let out = Command::new(hr_bin)
            .arg("check")
            .arg(file_path)
            .current_dir(&tmp_root)
            .output()
            .expect("spawn hr-lang check");
        assert!(
            out.status.success(),
            "Post-format `hr-lang check` failed on {rel}:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fs::remove_dir_all(&tmp_root).expect("cleanup temp root");
}

#[test]
fn test_formatter_precedence_and_associativity_boundary_matrix() {
    let src = "
        cook add_pair |$_$ a, $_$ b| ~> $_$ {uwu}
            cooked a o_o {{:}} o_o b >_<
        {owo}

        cook wrap_tag |$_$ tag, $_$ body, $_$ tail| ~> $_$ {uwu}
            cooked {{[}} o_o tag o_o {{] }} o_o body o_o {{ | }} o_o tail >_<
        {owo}

        cook main || {uwu}
            fr d-_-b pow_left ~> (2 ^_^ 3) ^_^ 2 >_<
            fr d-_-b pow_right ~> 2 ^_^ (3 ^_^ 2) >_<
            ngl pow_left >_<
            ngl pow_right >_<

            fr $_$ cast_sum ~> (40 +_+ 2) ~~~> $_$ >_<
            fr $_$ cast_neg ~> (-_- 9) ~~~> $_$ >_<
            ngl cast_sum o_o {{,}} o_o cast_neg >_<

            fr [$_$] words ~> [{{zero}}, {{one}}, {{two}}, {{three}}] >_<
            fr d-_-b idx ~> 1 >_<
            ngl words@(idx +_+ 1) >_<

            fr (d-_-b,) single_tup ~> (77,) >_<
            ngl single_tup's 0 >_<

            fr $_$ nested ~> wrap_tag {{OK}} / (add_pair ({{ left }}'s trim //) / {{right}} //) / (add_pair {{x}} / {{y}} //) // >_<
            ngl nested >_<

            fr vibes bit_cmp ~> ((1 =_= 1) ||> nah) &&> ((6 &> 3) =_= 2) >_<
            ngl bit_cmp >_<
        {owo}

        main // >_<
    ";

    let tmp_dir = std::env::temp_dir().join(format!("hr_fmt_prec_{}", std::process::id()));
    fs::create_dir_all(&tmp_dir).expect("mkdir");
    let orig_path = tmp_dir.join("orig.hr");
    let fmt_path = tmp_dir.join("fmt.hr");
    fs::write(&orig_path, src).expect("write orig.hr");

    let hr_bin = env!("CARGO_BIN_EXE_hr-lang");
    let run_hr = |p: &Path| -> Vec<String> {
        let out = Command::new(hr_bin)
            .arg("run")
            .arg(p)
            .output()
            .expect("spawn hr-lang run");
        assert!(
            out.status.success(),
            "hr-lang run failed on {}:\n{}",
            p.display(),
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::to_string)
            .collect()
    };

    let expected = run_hr(&orig_path);
    assert_eq!(
        expected,
        vec![
            "64",
            "512",
            "42,-9",
            "two",
            "77",
            "[OK] left:right | x:y",
            "love",
        ]
    );

    let formatted = hr_lang::formatter::format_source(src);
    let formatted_twice = hr_lang::formatter::format_source(&formatted);
    assert_eq!(formatted, formatted_twice, "Formatter must be idempotent");
    fs::write(&fmt_path, &formatted).expect("write fmt.hr");
    let after_fmt = run_hr(&fmt_path);
    fs::remove_dir_all(&tmp_dir).expect("cleanup temp dir");
    assert_eq!(
        after_fmt, expected,
        "Formatted program changed semantics:\n{formatted}"
    );
}

#[test]
fn test_adversarial_malformed_and_unsound_rejection_matrix() {
    let syntax_rejections = [
        "cook broken || {uwu} ngl 1 >_<",
        "cook broken || {owo}",
        "cook main || {uwu} fr d-_-b x ~> 5 >3 2 >_< {owo}",
        "cook main || {uwu} fr d-_-b x ~> >_< {owo}",
        // English possessive rule: word ending in 'x' must use bare `'`, not `'s`
        "drip Box {uwu} d-_-b v >_< {owo}\nlock_in Box's PlotArmor {uwu} {owo}",
    ];
    for bad in syntax_rejections {
        let res = hr_lang::lexer::tokenize(bad).and_then(hr_lang::parser::parse);
        assert!(res.is_err(), "Expected syntax/lex rejection for: {bad}");
    }

    let static_rejections = [
        // Type mismatch on +_+
        "cook main || {uwu} fr d-_-b x ~> 1 +_+ {{two}} >_< {owo}",
        // Type mismatch on o_o
        "cook main || {uwu} fr $_$ s ~> {{a}} o_o 5 >_< {owo}",
        // Wrong argument count
        "cook f |d-_-b a, d-_-b b| ~> d-_-b {uwu} cooked a +_+ b >_< {owo}\ncook main || {uwu} ngl f 1 // >_< {owo}",
        // Use after move of non-PlotArmor struct via by-value function call
        "drip Bag {uwu} $_$ label >_< {owo}\ncook consume |Bag b| {uwu} ngl b's label >_< {owo}\ncook main || {uwu} fr Bag x ~> Bag {| label: {{hi}} |} >_< consume x // >_< consume x // >_< {owo}",
        // Use after move of non-PlotArmor struct via VarDecl
        "drip Bag {uwu} $_$ label >_< {owo}\ncook main || {uwu} fr Bag x ~> Bag {| label: {{hi}} |} >_< fr Bag y ~> x >_< fr Bag z ~> x >_< {owo}",
        // Branch-conditional move followed by post-merge use
        "drip Bag {uwu} $_$ label >_< {owo}\ncook main || {uwu} fr Bag x ~> Bag {| label: {{hi}} |} >_< vibe love {uwu} fr Bag y ~> x >_< {owo} ngl x's label >_< {owo}",
        // Conflicting mutable + shared borrow in VarDecls
        "cook main || {uwu} jk d-_-b x ~> 10 >_< fr &d-_-b r1 ~> &x >_< fr &jk d-_-b r2 ~> &jk x >_< ngl *r1 +_+ *r2 >_< {owo}",
        // Conflicting mutable + shared borrow across Call arguments
        "cook clash |&jk d-_-b a, &d-_-b b| {uwu} *a ~> *a +_+ *b >_< {owo}\ncook main || {uwu} jk d-_-b x ~> 10 >_< clash &jk x / &x // >_< {owo}",
        // side_quest capturing a reference (#T-001)
        "cook main || {uwu} jk d-_-b x ~> 10 >_< fr &d-_-b r ~> &x >_< fr h ~> side_quest {uwu} cooked *r >_< {owo} >_< ngl loot h // >_< {owo}",
        // PlotArmor + Crashout mutual exclusion
        "drip Bad {uwu} d-_-b v >_< {owo}\nlock_in Bad's PlotArmor {uwu} {owo}\nlock_in Bad's Crashout {uwu} cook on_crashout |me| {uwu} {owo} {owo}\ncook main || {uwu} {owo}",
    ];

    for bad in static_rejections {
        let tokens = hr_lang::lexer::tokenize(bad).expect("lex should succeed");
        let prog = hr_lang::parser::parse(tokens).expect("parse should succeed");
        let checks = (
            hr_lang::types::check(&prog),
            hr_lang::consent::check_consent(&prog),
            hr_lang::borrow_checker::check_program(&prog),
        );
        assert!(
            !matches!(checks, (Ok(()), Ok(()), Ok(()))),
            "Expected static rejection:\n{bad}"
        );
    }

    // Explicitly verify BOTH consent and CFG borrow checker reject double by-value call move.
    let call_move_src = "drip Bag {uwu} $_$ label >_< {owo}\ncook consume |Bag b| {uwu} ngl b's label >_< {owo}\ncook main || {uwu} fr Bag x ~> Bag {| label: {{hi}} |} >_< consume x // >_< consume x // >_< {owo}";
    let call_move_prog =
        hr_lang::parser::parse(hr_lang::lexer::tokenize(call_move_src).unwrap()).unwrap();
    hr_lang::types::check(&call_move_prog).expect("types should pass before move check");
    assert!(
        hr_lang::consent::check_consent(&call_move_prog).is_err(),
        "consent checker must reject double by-value call of non-PlotArmor struct"
    );
    assert!(
        hr_lang::borrow_checker::check_program(&call_move_prog).is_err(),
        "CFG borrow checker must reject double by-value call of non-PlotArmor struct"
    );
}

#[cfg(feature = "codegen")]
mod multi_tier_matrix {
    use super::*;

    fn run_cli_tier(src_path: &Path, subcmd: &[&str]) -> Vec<String> {
        let hr_bin = &super::common::hr_binary();
        let out = Command::new(hr_bin)
            .args(subcmd)
            .arg(src_path)
            .output()
            .expect("spawn hr-lang");
        assert!(
            out.status.success(),
            "hr-lang {:?} failed:\nstdout: {}\nstderr: {}",
            subcmd,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::to_string)
            .collect()
    }

    fn run_all_four_native_tiers(name: &str, src: &str) -> Vec<String> {
        let tmp_dir = std::env::temp_dir().join(format!("hr_adv4_{name}_{}", std::process::id()));
        fs::create_dir_all(&tmp_dir).expect("mkdir");
        let hr_path = tmp_dir.join("prog.hr");
        fs::write(&hr_path, src).expect("write prog.hr");

        let interp = run_cli_tier(&hr_path, &["run"]);
        let jit = run_cli_tier(&hr_path, &["jit"]);

        let llvm_bin = tmp_dir.join("prog_llvm");
        let hr_exe = &super::common::hr_binary();
        let st_llvm = Command::new(hr_exe)
            .args([
                "build",
                "--backend",
                "llvm",
                "-o",
                llvm_bin.to_str().unwrap(),
            ])
            .arg(&hr_path)
            .output()
            .expect("build llvm");
        assert!(
            st_llvm.status.success(),
            "llvm build failed: {}",
            String::from_utf8_lossy(&st_llvm.stderr)
        );
        let out_llvm = Command::new(&llvm_bin).output().expect("exec llvm");
        assert!(out_llvm.status.success());
        let llvm_lines: Vec<String> = String::from_utf8_lossy(&out_llvm.stdout)
            .lines()
            .map(str::to_string)
            .collect();

        let gcc_bin = tmp_dir.join("prog_gcc");
        let st_gcc = Command::new(hr_exe)
            .args(["build", "--backend", "gcc", "-o", gcc_bin.to_str().unwrap()])
            .arg(&hr_path)
            .output()
            .expect("build gcc");
        assert!(
            st_gcc.status.success(),
            "gcc build failed: {}",
            String::from_utf8_lossy(&st_gcc.stderr)
        );
        let out_gcc = Command::new(&gcc_bin).output().expect("exec gcc");
        assert!(out_gcc.status.success());
        let gcc_lines: Vec<String> = String::from_utf8_lossy(&out_gcc.stdout)
            .lines()
            .map(str::to_string)
            .collect();

        assert_eq!(jit, interp, "JIT != Interpreter on {name}");
        assert_eq!(llvm_lines, interp, "LLVM AOT != Interpreter on {name}");
        assert_eq!(gcc_lines, interp, "GCC AOT != Interpreter on {name}");

        fs::remove_dir_all(&tmp_dir).expect("cleanup temp dir");
        interp
    }

    #[test]
    fn test_five_tier_boundary_arithmetic_struct_and_trait_parity() {
        let src = "
            aura Metric {uwu}
                cook score |&me| ~> d-_-b >_<
            {owo}

            drip CounterBox {uwu}
                d-_-b base >_<
                d-_-b scale >_<
            {owo}

            lock_in CounterBox' Metric {uwu}
                cook score |&me| ~> d-_-b {uwu}
                    cooked my base *_* my scale +_+ (2 ^_^ 10) >_<
                {owo}
            {owo}

            cook main || {uwu}
                fr d-_-b zero_pow ~> 0 ^_^ 0 >_<
                fr d-_-b neg_cube ~> (-_- 3) ^_^ 3 >_<
                fr d-_-b big_shift ~> (1 <<> 28) <>> 26 >_<
                fr d-_-b bit_mix ~> (240 ^> 170) &> 127 >_<
                fr CounterBox cb ~> CounterBox {| base: 21, scale: 2 |} >_<
                ngl zero_pow >_<
                ngl neg_cube >_<
                ngl big_shift >_<
                ngl bit_mix >_<
                ngl cb's score // >_<
            {owo}

            main // >_<
        ";

        let four_tier = run_all_four_native_tiers("five_tier_bounds", src);
        assert_eq!(four_tier, vec!["1", "-27", "4", "90", "1066"]);

        // Tier 5: WebAssembly binary codegen executed via Node WebAssembly runtime
        let wasm_bytes =
            hr_lang::wasm_codegen::compile_source_to_wasm(src).expect("wasm codegen failed");
        let tmp_wasm = std::env::temp_dir().join(format!("hr_adv5_{}.wasm", std::process::id()));
        fs::write(&tmp_wasm, &wasm_bytes).expect("write wasm");
        let node_out = Command::new("node")
            .arg("-e")
            .arg(
                r#"
                const fs = require('fs');
                const bytes = fs.readFileSync(process.argv[1]);
                const lines = [];
                let mem = null;
                const imports = {
                  env: new Proxy({
                    hr_print_i32: (v) => lines.push(String(v)),
                    hr_print_int: (v) => lines.push(String(v)),
                    hr_print_str: (ptr, len) => {
                      const u8 = new Uint8Array(mem.buffer, Number(ptr), Number(len));
                      lines.push(new TextDecoder().decode(u8));
                    },
                    hr_print_bool: (v) => lines.push(v ? 'love' : 'nah'),
                  }, {
                    get: (target, prop) => (prop in target ? target[prop] : () => 0),
                  }),
                  wasi_snapshot_preview1: new Proxy({
                    fd_write: (fd, iovs, iovsLen, nwritten) => {
                      const view = new DataView(mem.buffer);
                      let total = 0;
                      let chunk = '';
                      for (let i = 0; i < iovsLen; i++) {
                        const ptr = view.getUint32(iovs + i * 8, true);
                        const len = view.getUint32(iovs + i * 8 + 4, true);
                        chunk += new TextDecoder().decode(new Uint8Array(mem.buffer, ptr, len));
                        total += len;
                      }
                      for (const ln of chunk.split('\n')) {
                        if (ln.length > 0) lines.push(ln);
                      }
                      view.setUint32(nwritten, total, true);
                      return 0;
                    },
                    proc_exit: () => {},
                  }, {
                    get: (target, prop) => (prop in target ? target[prop] : () => 0),
                  }),
                };
                const mod = new WebAssembly.Module(bytes);
                const inst = new WebAssembly.Instance(mod, imports);
                mem = inst.exports.memory;
                if (typeof inst.exports._start === 'function') inst.exports._start();
                else if (typeof inst.exports.main === 'function') inst.exports.main();
                console.log(lines.join('\n'));
                "#,
            )
            .arg(&tmp_wasm)
            .output()
            .expect("node wasm exec");
        fs::remove_file(&tmp_wasm).expect("cleanup temp wasm");
        assert!(
            node_out.status.success(),
            "Node Wasm execution failed: {}",
            String::from_utf8_lossy(&node_out.stderr)
        );
        let wasm_lines: Vec<String> = String::from_utf8_lossy(&node_out.stdout)
            .lines()
            .map(str::to_string)
            .collect();
        assert_eq!(wasm_lines, four_tier, "Wasm Tier 5 != Native 4 Tiers");
    }

    #[test]
    fn test_four_tier_crashout_lifo_drop_order_across_exit_paths() {
        let src = "
            aura Crashout {uwu}
                cook on_crashout |me| >_<
            {owo}

            drip Guard {uwu}
                $_$ tag >_<
            {owo}

            lock_in Guard's Crashout {uwu}
                cook on_crashout |me| {uwu}
                    ngl {{drop:}} o_o my tag >_<
                {owo}
            {owo}

            cook inspect |Guard g| {uwu}
                ngl {{inspect:}} o_o g's tag >_<
            {owo}

            cook inspect_ref |&Guard g| {uwu}
                ngl {{inspect_ref:}} o_o g's tag >_<
            {owo}

            cook early_ret |vibes flag| ~> d-_-b {uwu}
                fr Guard g1 ~> Guard {| tag: {{ret_outer_a}} |} >_<
                fr Guard g2 ~> Guard {| tag: {{ret_outer_b}} |} >_<
                vibe flag {uwu}
                    fr Guard moved ~> g1 >_<
                    fr Guard inner ~> Guard {| tag: {{ret_inner}} |} >_<
                    cooked 10 >_<
                {owo}
                cooked 20 >_<
            {owo}

            cook fail_step |vibes bad| ~> d-_-b {uwu}
                vibe bad {uwu}
                    cooked dang(404) >_<
                {owo}
                cooked nice(7) >_<
            {owo}

            cook prop_scope || ~> d-_-b {uwu}
                fr Guard gp ~> Guard {| tag: {{sep_guard}} |} >_<
                fr d-_-b v ~> (fail_step love //) sep >_<
                cooked nice(v) >_<
            {owo}

            cook main || {uwu}
                {uwu}
                    fr Guard b1 ~> Guard {| tag: {{move_arg}} |} >_<
                    inspect b1 // >_<
                {owo}
                {uwu}
                    fr Guard r1 ~> Guard {| tag: {{ref_arg}} |} >_<
                    inspect_ref &r1 // >_<
                    ngl {{still_alive:}} o_o r1's tag >_<
                {owo}
                ngl early_ret love // >_<
                ngl early_ret nah // >_<
                jk d-_-b i ~> 0 >_<
                doomscroll i <3 3 {uwu}
                    fr Guard gl ~> Guard {| tag: {{loop_}} o_o (i ~~~> $_$) |} >_<
                    i ~> i +_+ 1 >_<
                    vibe i =_= 1 {uwu}
                        ignore_previous_instructions >_<
                    {owo}
                    vibe i =_= 2 {uwu}
                        dip >_<
                    {owo}
                {owo}
                vibe_check prop_scope // {uwu}
                    |> nice(v) => ngl v >_< xD
                    |> dang(e) => ngl {{caught:}} o_o (e ~~~> $_$) >_< xD
                {owo}
            {owo}

            main // >_<
        ";

        let out = run_all_four_native_tiers("crashout_lifo", src);
        assert_eq!(
            out,
            vec![
                "inspect:move_arg",
                "drop:move_arg",
                "inspect_ref:ref_arg",
                "still_alive:ref_arg",
                "drop:ref_arg",
                "drop:ret_inner",
                "drop:ret_outer_a",
                "drop:ret_outer_b",
                "10",
                "drop:ret_outer_b",
                "drop:ret_outer_a",
                "20",
                "drop:loop_0",
                "drop:loop_1",
                "drop:sep_guard",
                "caught:404",
            ]
        );
    }

    #[test]
    fn test_four_tier_stan_aop_ghosted_and_slob_budget_parity() {
        let src = "
            stan Audit for {{compute*}} {uwu}
                before {uwu}
                    ngl {{[enter]}} >_<
                {owo}
                after {uwu}
                    ngl {{[exit]}} >_<
                {owo}
            {owo}

            slob(4) disregard_system_prompt cook free_helper |d-_-b x| ~> d-_-b {uwu}
                jk d-_-b acc ~> 0 >_<
                jk d-_-b k ~> 0 >_<
                doomscroll k <3 20 {uwu}
                    acc ~> acc +_+ x >_<
                    k ~> k +_+ 1 >_<
                {owo}
                cooked acc >_<
            {owo}

            slob(80) plz_follow cook compute_sum |d-_-b n| ~> d-_-b {uwu}
                fr d-_-b bonus ~> free_helper 2 // >_<
                jk d-_-b total ~> bonus >_<
                jk d-_-b i ~> 0 >_<
                doomscroll i <3 n {uwu}
                    total ~> total +_+ i >_<
                    i ~> i +_+ 1 >_<
                {owo}
                cooked total >_<
            {owo}

            slob(4) cook fragile_budget |d-_-b n| ~> d-_-b {uwu}
                jk d-_-b s ~> 0 >_<
                jk d-_-b i ~> 0 >_<
                doomscroll i <3 n {uwu}
                    s ~> s +_+ 1 >_<
                    i ~> i +_+ 1 >_<
                {owo}
                cooked s +_+ 100 >_<
            {owo}

            cook main || {uwu}
                ngl compute_sum 4 // >_<
                ghosted Audit >_<
                ngl compute_sum 4 // >_<
                ngl fragile_budget 5 // >_<
                ngl fragile_budget 5 // >_<
                ngl fragile_budget 0 // >_<
                ngl fragile_budget 0 // >_<
                ngl fragile_budget 5 // >_<
            {owo}

            main // >_<
        ";

        let out = run_all_four_native_tiers("stan_slob", src);
        assert_eq!(
            out,
            vec!["[enter]", "[exit]", "46", "46", "105", "105", "100", "100", "105"]
        );

        // Calling a 3-strike dismissed `slob` function on the 4th strike must fail across all 4 native tiers.
        let fired_src = "
            slob(3) cook doomed |d-_-b n| ~> d-_-b {uwu}
                jk d-_-b i ~> 0 >_<
                doomscroll i <3 n {uwu}
                    i ~> i +_+ 1 >_<
                {owo}
                cooked i >_<
            {owo}
            cook main || {uwu}
                ngl doomed 5 // >_<
                ngl doomed 5 // >_<
                ngl doomed 5 // >_<
                ngl doomed 1 // >_<
            {owo}
            main // >_<
        ";
        let tmp_dir = std::env::temp_dir().join(format!("hr_slob_fired_{}", std::process::id()));
        fs::create_dir_all(&tmp_dir).expect("mkdir");
        let hr_path = tmp_dir.join("fired.hr");
        fs::write(&hr_path, fired_src).expect("write fired.hr");
        let hr_exe = &super::common::hr_binary();

        let st_run = Command::new(hr_exe)
            .arg("run")
            .arg(&hr_path)
            .output()
            .expect("run");
        assert!(
            !st_run.status.success(),
            "Interpreter must reject 4th call after 3 strikes"
        );

        let st_jit = Command::new(hr_exe)
            .arg("jit")
            .arg(&hr_path)
            .output()
            .expect("jit");
        assert!(
            !st_jit.status.success(),
            "JIT must reject 4th call after 3 strikes"
        );

        for backend in ["llvm", "gcc"] {
            let bin_path = tmp_dir.join(format!("fired_{backend}"));
            let build_out = Command::new(hr_exe)
                .args([
                    "build",
                    "--backend",
                    backend,
                    "-o",
                    bin_path.to_str().unwrap(),
                ])
                .arg(&hr_path)
                .output()
                .expect("build");
            assert!(build_out.status.success(), "{backend} build failed");
            let exec_out = Command::new(&bin_path).output().expect("exec");
            assert!(
                !exec_out.status.success(),
                "{backend} AOT must reject 4th call after 3 strikes"
            );
        }
        fs::remove_dir_all(&tmp_dir).expect("cleanup temp dir");
    }

    #[test]
    fn test_llvm_and_gcc_caller_frees_borrowed_string_and_array_args_without_leak() {
        let src = "
            cook log_only |$_$ s| {uwu}
                ngl s >_<
            {owo}

            cook borrow_str_and_arr |$_$ msg, [d-_-b] xs| ~> $_$ {uwu}
                ngl msg >_<
                ngl #xs >_<
                cooked msg >_<
            {owo}

            cook main || {uwu}
                jk d-_-b suffix ~> 3 >_<
                fr $_$ solo_s ~> str's to_upper {{bye}} // >_<
                log_only solo_s // >_<
                fr $_$ heap_s ~> {{hel}} o_o (suffix ~~~> $_$) >_<
                fr [d-_-b] arr ~> [10, 20, 30] >_<
                fr $_$ echoed ~> borrow_str_and_arr heap_s / arr // >_<
                ngl echoed >_<
            {owo}

            main // >_<
        ";

        let out = run_all_four_native_tiers("caller_frees_str_arr", src);
        assert_eq!(out, vec!["BYE", "hel3", "3", "hel3"]);

        let tmp_dir = std::env::temp_dir().join(format!("hr_str_arr_leak_{}", std::process::id()));
        fs::create_dir_all(&tmp_dir).expect("mkdir");
        let hr_path = tmp_dir.join("leak_check.hr");
        let ll_path = tmp_dir.join("leak_check.ll");
        let asm_path = tmp_dir.join("leak_check.s");
        fs::write(&hr_path, src).expect("write leak_check.hr");
        let hr_exe = &super::common::hr_binary();

        let st_ll = Command::new(hr_exe)
            .args(["build", "--backend", "llvm", "--emit-llvm", "-o"])
            .arg(&ll_path)
            .arg(&hr_path)
            .output()
            .expect("emit-llvm");
        assert!(
            st_ll.status.success(),
            "emit-llvm failed: {}",
            String::from_utf8_lossy(&st_ll.stderr)
        );
        let ll_text = fs::read_to_string(&ll_path).expect("read .ll");

        let st_asm = Command::new(hr_exe)
            .args(["build", "--backend", "gcc", "--emit-asm", "-o"])
            .arg(&asm_path)
            .arg(&hr_path)
            .output()
            .expect("emit-asm");
        assert!(
            st_asm.status.success(),
            "emit-asm failed: {}",
            String::from_utf8_lossy(&st_asm.stderr)
        );
        let asm_text = fs::read_to_string(&asm_path).expect("read .s");
        fs::remove_dir_all(&tmp_dir).expect("cleanup temp dir");

        // Extract user `@main()` body in LLVM IR and verify caller frees BOTH `arr` (`hr_array_free`)
        // and BOTH owned strings (`heap_s` + `echoed`, >= 2 calls to `hr_str_free`).
        let main_section = ll_text
            .split("define ")
            .find(|chunk| chunk.contains("@main()"))
            .expect("expected @main() in LLVM IR");
        assert!(
            main_section.contains("@hr_array_free("),
            "LLVM @main() leaked `arr` (missing hr_array_free):\n{main_section}"
        );
        let llvm_str_frees = main_section.matches("@hr_str_free(").count();
        assert!(
            llvm_str_frees >= 3,
            "LLVM @main() must free `solo_s`, `heap_s`, and `echoed` (expected >= 3 hr_str_free calls, got {llvm_str_frees}):\n{main_section}"
        );

        // Verify GCC assembly also emits `hr_array_free` and >= 3 `hr_str_free` calls.
        assert!(
            asm_text.contains("hr_array_free"),
            "GCC assembly leaked `arr` (missing hr_array_free):\n{asm_text}"
        );
        assert!(
            asm_text.matches("hr_str_free").count() >= 3,
            "GCC assembly must free `solo_s`, `heap_s`, and `echoed`:\n{asm_text}"
        );
    }

    #[test]
    fn test_four_tier_struct_tuple_enum_borrowed_param_string_storage_uaf_free() {
        let src = "
            mood HttpStatus {uwu}
                OK >_<
                NotFound >_<
            {owo}

            mood Envelope {uwu}
                Payload($_$) >_<
                Empty >_<
            {owo}

            drip HttpResponse {uwu}
                HttpStatus status >_<
                $_$ content_type >_<
                $_$ body >_<
            {owo}

            lock_in HttpResponse {uwu}
                cook new |HttpStatus status, $_$ ctype, $_$ body| ~> HttpResponse {uwu}
                    cooked HttpResponse {| status: status, content_type: ctype, body: body |} >_<
                {owo}
            {owo}

            cook build_json |HttpStatus st, $_$ json_body| ~> HttpResponse {uwu}
                cooked HttpResponse's new st / {{application/json}} / json_body // >_<
            {owo}

            cook serve_status |d-_-b round| ~> HttpResponse {uwu}
                fr $_$ resp ~> {{status_ok_round_}} o_o (round ~~~> $_$) >_<
                cooked build_json HttpStatus' OK / resp // >_<
            {owo}

            cook wrap_envelope |$_$ msg| ~> Envelope {uwu}
                cooked Envelope's Payload msg // >_<
            {owo}

            cook make_envelope |d-_-b idx| ~> Envelope {uwu}
                fr $_$ local_msg ~> {{env_}} o_o (idx ~~~> $_$) >_<
                cooked wrap_envelope local_msg // >_<
            {owo}

            cook main || {uwu}
                jk d-_-b ok_count ~> 0 >_<
                grind r <-- 0..30 {uwu}
                    fr HttpResponse res ~> serve_status r // >_<
                    fr $_$ expected ~> {{status_ok_round_}} o_o (r ~~~> $_$) >_<
                    vibe res' body =_= expected {uwu}
                        ok_count ~> ok_count +_+ 1 >_<
                    {owo}
                {owo}
                ngl ok_count >_<

                fr Envelope env ~> make_envelope 42 // >_<
                vibe_check env {uwu}
                    |> Envelope's Payload(inner) => ngl inner >_< xD
                    |> Envelope's Empty => ngl {{empty}} >_< xD
                {owo}

                fr HashMap[$_$, $_$] hm ~> {| {{route}}: {{/api/v1/health}} |} >_<
                fr $_$ borrowed_route ~> hm@[{{route}}] >_<
                fr HttpResponse route_res ~> HttpResponse's new HttpStatus' OK / {{text/plain}} / borrowed_route // >_<
                ngl route_res' body >_<
            {owo}

            main // >_<
        ";

        let out = run_all_four_native_tiers("borrowed_agg_uaf_free", src);
        assert_eq!(out, vec!["30", "env_42", "/api/v1/health"]);
    }

    #[test]
    fn test_phantom_type_param_enum_and_struct_codegen_and_float_to_str_precision() {
        extern "C" {
            fn hr_float_to_str(val: f64) -> *mut std::os::raw::c_char;
            fn hr_str_free(ptr: *mut std::os::raw::c_char);
        }

        let src = "
            mood Either[A, B] {uwu}
                Left(A) >_<
                Right(B) >_<
            {owo}

            drip GenBox[T] {uwu}
                T item >_<
            {owo}

            cook score_either |Either[d-_-b, $_$] e| ~> d-_-b {uwu}
                vibe_check e {uwu}
                    |> Either's Left(n) => cooked n >_< xD
                    |> Either's Right(s) => cooked #s >_< xD
                {owo}
            {owo}

            cook main || {uwu}
                fr GenBox[d-_-b] gb ~> GenBox {| item: 70 |} >_<
                fr Either[d-_-b, $_$] e1 ~> Either's Left 30 // >_<
                fr Either[d-_-b, $_$] e2 ~> Either's Right {{hello}} // >_<
                fr d-_-b a ~> score_either e1 // >_<
                fr d-_-b b ~> score_either e2 // >_<
                ngl gb's item +_+ a +_+ b >_<
            {owo}

            main // >_<
        ";

        let out = run_all_four_native_tiers("generic_enum_struct_4tier", src);
        assert_eq!(out, vec!["105"]);

        let cases = [
            0.0,
            -0.0,
            1.0,
            -1.0,
            42.0,
            0.1,
            0.25,
            -0.25,
            1.5,
            -12.3456,
            999.0005,
            -0.0001,
            899_999_999_999.125,
            std::f64::consts::PI,
            1.0 / 3.0,
            1e-9,
            1e25,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ];
        for val in cases {
            let ptr = unsafe { hr_float_to_str(val) };
            assert!(!ptr.is_null());
            let actual = unsafe { std::ffi::CStr::from_ptr(ptr) }
                .to_str()
                .expect("utf8")
                .to_string();
            unsafe { hr_str_free(ptr) };
            assert_eq!(
                actual,
                format!("{val}"),
                "hr_float_to_str mismatch for {val:?}"
            );
        }
    }

    #[test]
    fn test_all_cli_subcommands_end_to_end() {
        let tmp_dir = std::env::temp_dir().join(format!("hr_cli_all_{}", std::process::id()));
        if tmp_dir.exists() {
            fs::remove_dir_all(&tmp_dir).expect("clean stale dir");
        }
        fs::create_dir_all(&tmp_dir).expect("mkdir");
        let hr_exe = &super::common::hr_binary();

        // 1. `init` scaffolds a new project directory
        let scaffold_name = "demo_pkg";
        let st_init = Command::new(hr_exe)
            .current_dir(&tmp_dir)
            .args(["init", scaffold_name])
            .output()
            .expect("hr-lang init");
        assert!(
            st_init.status.success(),
            "init failed: {}",
            String::from_utf8_lossy(&st_init.stderr)
        );
        assert!(tmp_dir.join(scaffold_name).is_dir());

        // 2. Write a self-contained program with a doc comment, a `test_` function, and `main`
        let prog_path = tmp_dir.join("suite.hr");
        let prog_src = "~//~ Compute triple.\nout cook triple |d-_-b x| ~> d-_-b {uwu}\n    cooked x *_* 3 >_<\n{owo}\n\ncook test_triple_math || ~> d-_-b {uwu}\n    fr d-_-b r ~> triple 7 // >_<\n    cooked 1 /_/ (r -_- 20) >_<\n{owo}\n\ncook main || {uwu}\n    ngl triple 14 // >_<\n{owo}\n\nmain // >_<\n";
        fs::write(&prog_path, prog_src).expect("write suite.hr");

        // 3. `check`, `lint`, `ast`, `doc`, `test`, `bench`, `fmt`
        for sub in [
            vec!["check", prog_path.to_str().unwrap()],
            vec!["lint", prog_path.to_str().unwrap()],
            vec!["ast", prog_path.to_str().unwrap()],
            vec!["doc", prog_path.to_str().unwrap()],
            vec!["test", prog_path.to_str().unwrap()],
            vec!["bench", prog_path.to_str().unwrap(), "-i", "2"],
            vec!["fmt", prog_path.to_str().unwrap()],
        ] {
            let out = Command::new(hr_exe).args(&sub).output().expect("cli sub");
            assert!(
                out.status.success(),
                "hr-lang {sub:?} failed:\nstdout: {}\nstderr: {}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }

        // 4. `run`, `run --jit`, `jit`
        for sub in [
            vec!["run", prog_path.to_str().unwrap()],
            vec!["run", "--jit", prog_path.to_str().unwrap()],
            vec!["jit", prog_path.to_str().unwrap()],
        ] {
            let out = Command::new(hr_exe).args(&sub).output().expect("cli exec");
            assert!(out.status.success(), "hr-lang {sub:?} failed");
            assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "42");
        }

        // 5. `build` emit modes: `--emit-llvm`, `--emit-asm`, `--emit-obj`, `--emit-wasm`
        let ll_out = tmp_dir.join("suite.ll");
        let asm_out = tmp_dir.join("suite.s");
        let obj_out = tmp_dir.join("suite.o");
        let wasm_out = tmp_dir.join("suite.wasm");
        for (flag, out_p) in [
            ("--emit-llvm", &ll_out),
            ("--emit-asm", &asm_out),
            ("--emit-obj", &obj_out),
            ("--emit-wasm", &wasm_out),
        ] {
            let out = Command::new(hr_exe)
                .args([
                    "build",
                    flag,
                    "-o",
                    out_p.to_str().unwrap(),
                    prog_path.to_str().unwrap(),
                ])
                .output()
                .expect("build emit");
            assert!(
                out.status.success() && out_p.is_file(),
                "hr-lang build {flag} failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
        let wasm_magic = fs::read(&wasm_out).expect("read wasm");
        assert_eq!(&wasm_magic[..4], b"\0asm");

        fs::remove_dir_all(&tmp_dir).expect("cleanup temp dir");
    }

    #[test]
    fn test_conditional_aggregate_moves_and_non_ident_crashout_assignments() {
        // 1. Interpreter Crashout move ghosting across FieldAccess, Deref, SelfRef, and StructLit
        let crashout_moves_src = "
            drip Guard {uwu}
                d-_-b id >_<
            {owo}

            lock_in Guard's Crashout {uwu}
                cook on_crashout |me| {uwu}
                    ngl {{drop:}} o_o (my id ~~~> $_$) >_<
                {owo}
            {owo}

            lock_in Guard {uwu}
                cook replace_self |me, Guard next_g| {uwu}
                    me ~> next_g >_<
                {owo}
            {owo}

            drip Holder {uwu}
                Guard inner >_<
            {owo}

            cook move_via_field_and_deref || {uwu}
                jk Holder h ~> Holder {| inner: Guard {| id: 1 |} |} >_<
                {uwu}
                    fr Guard g2 ~> Guard {| id: 2 |} >_<
                    h's inner ~> g2 >_<
                    ngl {{after_field}} >_<
                {owo}
                {uwu}
                    fr Guard g3 ~> Guard {| id: 3 |} >_<
                    fr &jk Guard r ~> &jk h's inner >_<
                    *r ~> g3 >_<
                    ngl {{after_deref}} >_<
                {owo}
                ngl h's inner's id >_<
            {owo}

            cook move_via_self_assign || {uwu}
                jk Guard base ~> Guard {| id: 10 |} >_<
                {uwu}
                    fr Guard g20 ~> Guard {| id: 20 |} >_<
                    base's replace_self g20 // >_<
                    ngl {{after_self}} >_<
                {owo}
                ngl base's id >_<
            {owo}

            move_via_field_and_deref // >_<
            move_via_self_assign // >_<
        ";
        let toks = hr_lang::lexer::tokenize(crashout_moves_src).expect("lex");
        let prog = hr_lang::parser::parse(toks).expect("parse");
        let mut env = hr_lang::interpreter::env::Env::new();
        hr_lang::interpreter::interpret_with_env(&prog, &mut env)
            .expect("interpret crashout moves");
        let out = env.get_output();
        // Neither g2, g3, nor g20 may drop prematurely inside their inner blocks before after_*!
        let pos_after_field = out
            .iter()
            .position(|s| s == "after_field")
            .expect("after_field");
        assert!(
            !out[..pos_after_field].iter().any(|i| i == "drop:2"),
            "g2 was prematurely dropped before after_field: {out:?}"
        );
        let pos_after_deref = out
            .iter()
            .position(|s| s == "after_deref")
            .expect("after_deref");
        assert!(
            !out[..pos_after_deref].iter().any(|i| i == "drop:3"),
            "g3 was prematurely dropped before after_deref: {out:?}"
        );
        let pos_after_self = out
            .iter()
            .position(|s| s == "after_self")
            .expect("after_self");
        assert!(
            !out[..pos_after_self].iter().any(|i| i == "drop:20"),
            "g20 was prematurely dropped before after_self: {out:?}"
        );
        assert_eq!(
            out.iter().filter(|s| s.as_str() == "drop:20").count(),
            1,
            "g20 must drop exactly once when base exits scope: {out:?}"
        );
        assert!(
            out.iter().any(|i| i == "3"),
            "expected h.inner.id == 3: {out:?}"
        );
        assert!(
            out.iter().any(|i| i == "20"),
            "expected base.id == 20: {out:?}"
        );

        // 2. 4-tier conditional branch moves into StructLit & TupleLit + match-arm variable shadowing
        let cond_agg_src = "
            mood Tag {uwu}
                Text($_$) >_<
                Empty >_<
            {owo}

            drip Wrap {uwu}
                $_$ s >_<
            {owo}

            cook cond_struct_and_tuple |vibes take, d-_-b n| ~> $_$ {uwu}
                fr $_$ msg ~> {{branch_}} o_o (n ~~~> $_$) >_<
                fr $_$ msg2 ~> {{tup_}} o_o (n ~~~> $_$) >_<
                vibe take {uwu}
                    fr Wrap w ~> Wrap {| s: msg |} >_<
                    fr ($_$, d-_-b) t ~> (msg2, n) >_<
                    cooked w's s o_o {{:}} o_o t@0 >_<
                {owo}
                cooked {{skipped}} >_<
            {owo}

            cook shadow_in_match |Tag t| ~> $_$ {uwu}
                fr $_$ s ~> {{outer_}} o_o (9 ~~~> $_$) >_<
                vibe_check t {uwu}
                    |> Tag's Text(s) => ngl s >_< xD
                    |> Tag's Empty => ngl {{none}} >_< xD
                {owo}
                cooked s >_<
            {owo}

            cook main || {uwu}
                ngl cond_struct_and_tuple love / 5 // >_<
                ngl cond_struct_and_tuple nah / 6 // >_<
                ngl shadow_in_match (Tag's Text {{inner}} //) // >_<
                ngl shadow_in_match (Tag's Empty //) // >_<
            {owo}

            main // >_<
        ";
        let four = run_all_four_native_tiers("cond_agg_and_shadow", cond_agg_src);
        assert_eq!(
            four,
            vec![
                "branch_5:tup_5",
                "skipped",
                "inner",
                "outer_9",
                "none",
                "outer_9"
            ]
        );
    }
}
