//! Gate R unit tests for MIR lowering of `lowkey` default parameters on `lock_in` methods
//! and multi-implementer `aura` trait dispatch (structural MIR + live `wasm64` execution).

use alloc::{format, string::String, vec::Vec};

use crate::{
    lexer::tokenize,
    mir::{
        lower::lower_program, lower_optimize_and_verify, verify::verify_mir_program, MirConst,
        MirFunction, MirOperand, MirOverflowMode, MirProgram, MirTerminator,
    },
    parser::parse,
    types,
};

fn lower_and_check_mir(src: &str) -> MirProgram {
    let tokens = match tokenize(src) {
        Ok(t) => t,
        Err(err) => panic!("tokenize failed: {err:?}"),
    };
    let prog = match parse(tokens) {
        Ok(p) => p,
        Err(err) => panic!("parse failed: {err:?}"),
    };
    if let Err(errs) = types::check(&prog) {
        panic!("types::check failed: {errs:?}");
    }
    let unopt = lower_program(&prog, MirOverflowMode::Wrapping);
    if let Err(errs) = verify_mir_program(&unopt) {
        panic!("unoptimized MIR verification failed: {errs:?}");
    }
    match lower_optimize_and_verify(&prog, MirOverflowMode::Wrapping) {
        Ok(mir) => mir,
        Err(errs) => panic!("optimized MIR verification failed: {errs:?}"),
    }
}

fn find_fn<'a>(mir: &'a MirProgram, name: &str) -> &'a MirFunction {
    match mir.functions.iter().find(|f| f.name == name) {
        Some(f) => f,
        None => {
            let names: Vec<&str> = mir.functions.iter().map(|f| f.name.as_str()).collect();
            panic!("MIR function '{name}' not found; available: {names:?}");
        }
    }
}

fn direct_call_targets(func: &MirFunction) -> Vec<(&str, usize)> {
    let mut out = Vec::new();
    for bb in &func.blocks {
        if let MirTerminator::Call {
            callee: MirOperand::Const(MirConst::FnRef(name)),
            args,
            is_indirect: false,
            ..
        } = &bb.terminator
        {
            out.push((name.as_str(), args.len()));
        }
    }
    out
}

#[cfg(all(not(target_os = "none"), feature = "std"))]
fn eval_wasm64_export(src: &str, js_expr: &str) -> String {
    use std::process::Command;

    let wasm = match crate::mir::wasm64::compile_source_to_wasm64(src) {
        Ok(bytes) => bytes,
        Err(err) => panic!("wasm64 compile failed: {err}"),
    };
    let unique = format!(
        "hr_mir_unit_{}_{}.wasm",
        std::process::id(),
        js_expr.bytes().fold(0u64, |acc, b| acc
            .wrapping_mul(131)
            .wrapping_add(u64::from(b)))
    );
    let wasm_path = std::env::temp_dir().join(unique);
    if let Err(err) = std::fs::write(&wasm_path, &wasm) {
        panic!("write wasm temp failed: {err}");
    }
    let script = format!(
        r#"
const fs = require('fs');
const bytes = fs.readFileSync({:?});
(async () => {{
  const res = await WebAssembly.instantiate(bytes, {{
    env: {{
      hr_print_i64: () => {{}},
      hr_print_u64: () => {{}},
      hr_print_f64: () => {{}},
      hr_print_str: () => {{}},
    }},
  }});
  const inst = res.instance;
  const out = await ({js_expr});
  process.stdout.write(typeof out === 'bigint' ? out.toString() : JSON.stringify(out));
}})().catch((e) => {{
  process.stderr.write(String(e));
  process.exit(2);
}});
"#,
        wasm_path.to_string_lossy()
    );
    let output = match Command::new("node").arg("-e").arg(script).output() {
        Ok(o) => o,
        Err(err) => panic!("failed to spawn node: {err}"),
    };
    if let Err(err) = std::fs::remove_file(&wasm_path) {
        panic!("cleanup temp wasm '{}' failed: {err}", wasm_path.display());
    }
    assert!(
        output.status.success(),
        "node wasm64 execution failed:\nstderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn test_mir_impl_method_lowkey_defaults_inherent_ref_mut_and_static() {
    let src = r#"
drip Calc {uwu}
    d-_-b acc >_<
{owo}

lock_in Calc {uwu}
    cook create |d-_-b seed lowkey 10, d-_-b bonus lowkey 5| ~> Calc {uwu}
        cooked Calc {| acc: seed +_+ bonus |} >_<
    {owo}

    cook add_one |&me, d-_-b x lowkey 7| ~> d-_-b {uwu}
        cooked my acc +_+ x >_<
    {owo}

    cook add_two |&me, d-_-b a lowkey 3, d-_-b b lowkey 4| ~> d-_-b {uwu}
        cooked my acc +_+ (a *_* 10) +_+ b >_<
    {owo}

    cook bump |&jk me, d-_-b delta lowkey 2, d-_-b mult lowkey 1| ~> d-_-b {uwu}
        my acc ~> (my acc +_+ delta) *_* mult >_<
        cooked my acc >_<
    {owo}

    cook val_add |me, d-_-b k lowkey 100| ~> d-_-b {uwu}
        cooked my acc +_+ k >_<
    {owo}
{owo}

cook run_all || ~> d-_-b {uwu}
    fr c0 ~> Calc's create // >_<
    fr c1 ~> Calc's create 20 // >_<
    jk c2 ~> Calc's create 1 / 2 // >_<
    fr d-_-b r_one_def ~> c0's add_one // >_<
    fr d-_-b r_one_ovr ~> c0's add_one 100 // >_<
    fr d-_-b r_two_0 ~> c1's add_two // >_<
    fr d-_-b r_two_1 ~> c1's add_two 8 // >_<
    fr d-_-b r_two_2 ~> c1's add_two 8 / 9 // >_<
    fr d-_-b r_mut_0 ~> c2's bump // >_<
    fr d-_-b r_mut_1 ~> c2's bump 5 // >_<
    fr d-_-b r_mut_2 ~> c2's bump 1 / 3 // >_<
    fr d-_-b r_val_def ~> c0's val_add // >_<
    cooked r_one_def +_+ r_one_ovr +_+ r_two_0 +_+ r_two_1 +_+ r_two_2 +_+ r_mut_0 +_+ r_mut_1 +_+ r_mut_2 +_+ c2's acc +_+ r_val_def >_<
{owo}
"#;

    let mir = lower_and_check_mir(src);
    let run_fn = find_fn(&mir, "run_all");
    let calls = direct_call_targets(run_fn);
    // Every call to Calc_create must have 2 args, Calc_add_one 2 args, Calc_add_two 3 args, Calc_bump 3 args.
    assert!(
        calls
            .iter()
            .filter(|(n, _)| *n == "Calc_create")
            .all(|(_, argc)| *argc == 2),
        "Calc_create calls must pad both lowkey defaults: {calls:?}"
    );
    assert_eq!(calls.iter().filter(|(n, _)| *n == "Calc_create").count(), 3);
    assert!(
        calls
            .iter()
            .filter(|(n, _)| *n == "Calc_add_one")
            .all(|(_, argc)| *argc == 2),
        "Calc_add_one calls must have (me, x): {calls:?}"
    );
    assert!(
        calls
            .iter()
            .filter(|(n, _)| *n == "Calc_add_two")
            .all(|(_, argc)| *argc == 3),
        "Calc_add_two calls must have (me, a, b): {calls:?}"
    );
    assert!(
        calls
            .iter()
            .filter(|(n, _)| *n == "Calc_bump")
            .all(|(_, argc)| *argc == 3),
        "Calc_bump calls must have (&mut me, delta, mult): {calls:?}"
    );

    #[cfg(all(not(target_os = "none"), feature = "std"))]
    {
        // Expected math:
        // c0.acc = 15, c1.acc = 25, c2.acc = 3
        // r_one_def = 15 + 7 = 22
        // r_one_ovr = 15 + 100 = 115
        // r_two_0   = 25 + 30 + 4 = 59
        // r_two_1   = 25 + 80 + 4 = 109
        // r_two_2   = 25 + 80 + 9 = 114
        // r_mut_0   = (3 + 2) * 1 = 5   (c2.acc = 5)
        // r_mut_1   = (5 + 5) * 1 = 10  (c2.acc = 10)
        // r_mut_2   = (10 + 1) * 3 = 33 (c2.acc = 33)
        // c2.acc    = 33
        // r_val_def = 15 + 100 = 115
        // Total = 22 + 115 + 59 + 109 + 114 + 5 + 10 + 33 + 33 + 115 = 615
        let out = eval_wasm64_export(src, "inst.exports.run_all()");
        assert_eq!(out, "615");
    }
}

#[test]
fn test_mir_trait_method_lowkey_defaults_single_and_multi_impl() {
    let src = r#"
aura SingleScaler {uwu}
    cook scale |&me, d-_-b factor lowkey 4| ~> d-_-b >_<
{owo}

drip Solo {uwu}
    d-_-b v >_<
{owo}

lock_in Solo's SingleScaler {uwu}
    cook scale |&me, d-_-b factor lowkey 4| ~> d-_-b {uwu}
        cooked my v *_* factor >_<
    {owo}
{owo}

cook call_single |&SingleScaler s| ~> d-_-b {uwu}
    cooked s's scale // +_+ s's scale 3 // >_<
{owo}

aura MultiScaler {uwu}
    cook scale |&me, d-_-b factor lowkey 5, d-_-b offset lowkey 2| ~> d-_-b >_<
{owo}

drip Alpha {uwu}
    d-_-b n >_<
{owo}

drip Beta {uwu}
    d-_-b n >_<
{owo}

lock_in Alpha's MultiScaler {uwu}
    cook scale |&me, d-_-b factor lowkey 5, d-_-b offset lowkey 2| ~> d-_-b {uwu}
        cooked my n *_* factor +_+ offset >_<
    {owo}
{owo}

lock_in Beta's MultiScaler {uwu}
    cook scale |&me, d-_-b factor lowkey 5, d-_-b offset lowkey 2| ~> d-_-b {uwu}
        cooked (my n +_+ offset) *_* factor >_<
    {owo}
{owo}

cook call_multi |&MultiScaler m| ~> d-_-b {uwu}
    cooked m's scale // +_+ m's scale 10 // +_+ m's scale 2 / 7 // >_<
{owo}

cook test_defaults || ~> d-_-b {uwu}
    fr solo ~> Solo {| v: 6 |} >_<
    fr a ~> Alpha {| n: 3 |} >_<
    fr b ~> Beta {| n: 3 |} >_<
    fr d-_-b s_res ~> call_single &solo // >_<
    fr d-_-b a_direct ~> a's scale // >_<
    fr d-_-b a_poly ~> call_multi &a // >_<
    fr d-_-b b_poly ~> call_multi &b // >_<
    cooked s_res +_+ a_direct +_+ a_poly +_+ b_poly >_<
{owo}
"#;

    let mir = lower_and_check_mir(src);
    // Single-implementer trait must devirtualize directly to Solo_scale (zero dispatcher synthesized).
    let single_fn = find_fn(&mir, "call_single");
    let single_calls = direct_call_targets(single_fn);
    assert!(
        single_calls.iter().all(|(n, argc)| *n == "Solo_scale" && *argc == 2),
        "SingleScaler must devirtualize directly to Solo_scale with padded default: {single_calls:?}"
    );
    assert!(
        !mir.functions
            .iter()
            .any(|f| f.name.contains("SingleScaler")),
        "Single-implementer trait must not synthesize a dispatcher"
    );

    // Multi-implementer trait must synthesize __hr_trait_dispatch_MultiScaler_scale and pad all 3 args.
    let multi_fn = find_fn(&mir, "call_multi");
    let multi_calls = direct_call_targets(multi_fn);
    assert!(
        multi_calls
            .iter()
            .all(|(n, argc)| *n == "__hr_trait_dispatch_MultiScaler_scale" && *argc == 3),
        "MultiScaler polymorphic calls must dispatch with 3 padded args: {multi_calls:?}"
    );
    let _disp = find_fn(&mir, "__hr_trait_dispatch_MultiScaler_scale");

    // Concrete receiver `a's scale //` must dispatch directly to Alpha_scale (zero dispatch overhead).
    let test_fn = find_fn(&mir, "test_defaults");
    let test_calls = direct_call_targets(test_fn);
    assert!(
        test_calls
            .iter()
            .any(|(n, argc)| *n == "Alpha_scale" && *argc == 3),
        "Concrete receiver must dispatch directly to Alpha_scale with inherited trait defaults: {test_calls:?}"
    );

    #[cfg(all(not(target_os = "none"), feature = "std"))]
    {
        // s_res    = 6*4 + 6*3 = 24 + 18 = 42
        // a_direct = 3*5 + 2 = 17
        // a_poly   = (3*5 + 2) + (3*10 + 2) + (3*2 + 7) = 17 + 32 + 13 = 62
        // b_poly   = ((3+2)*5) + ((3+2)*10) + ((3+7)*2) = 25 + 50 + 20 = 95
        // Total    = 42 + 17 + 62 + 95 = 216
        let out = eval_wasm64_export(src, "inst.exports.test_defaults()");
        assert_eq!(out, "216");
    }
}

#[test]
fn test_mir_multi_impl_trait_dynamic_dispatch_concrete_ref_mut_and_by_val() {
    let src = r#"
aura Shape {uwu}
    cook area |&me| ~> d-_-b >_<
    cook stretch |&jk me, d-_-b dx, d-_-b dy| ~> d-_-b >_<
    cook tag_sum |me, d-_-b extra| ~> d-_-b >_<
{owo}

drip Rect {uwu}
    d-_-b w >_<
    d-_-b h >_<
{owo}

drip Square {uwu}
    d-_-b side >_<
{owo}

drip Tri {uwu}
    d-_-b base >_<
    d-_-b height >_<
{owo}

lock_in Rect's Shape {uwu}
    cook area |&me| ~> d-_-b {uwu}
        cooked my w *_* my h >_<
    {owo}
    cook stretch |&jk me, d-_-b dx, d-_-b dy| ~> d-_-b {uwu}
        my w ~> my w +_+ dx >_<
        my h ~> my h +_+ dy >_<
        cooked my w *_* my h >_<
    {owo}
    cook tag_sum |me, d-_-b extra| ~> d-_-b {uwu}
        cooked my w +_+ my h +_+ extra >_<
    {owo}
{owo}

lock_in Square's Shape {uwu}
    cook area |&me| ~> d-_-b {uwu}
        cooked my side *_* my side >_<
    {owo}
    cook stretch |&jk me, d-_-b dx, d-_-b dy| ~> d-_-b {uwu}
        my side ~> my side +_+ dx +_+ dy >_<
        cooked my side *_* my side >_<
    {owo}
    cook tag_sum |me, d-_-b extra| ~> d-_-b {uwu}
        cooked (my side *_* 2) +_+ extra >_<
    {owo}
{owo}

lock_in Tri's Shape {uwu}
    cook area |&me| ~> d-_-b {uwu}
        cooked (my base *_* my height) /_/ 2 >_<
    {owo}
    cook stretch |&jk me, d-_-b dx, d-_-b dy| ~> d-_-b {uwu}
        my base ~> my base +_+ dx >_<
        my height ~> my height +_+ dy >_<
        cooked (my base *_* my height) /_/ 2 >_<
    {owo}
    cook tag_sum |me, d-_-b extra| ~> d-_-b {uwu}
        cooked my base +_+ my height +_+ extra +_+ 1000 >_<
    {owo}
{owo}

cook poly_area_ref |&Shape s| ~> d-_-b {uwu}
    cooked s's area // >_<
{owo}

cook poly_area_val |Shape s| ~> d-_-b {uwu}
    cooked s's area // >_<
{owo}

cook poly_stretch |&jk Shape s, d-_-b dx, d-_-b dy| ~> d-_-b {uwu}
    cooked s's stretch dx / dy // >_<
{owo}

cook poly_tag_sum_ref |&Shape s, d-_-b extra| ~> d-_-b {uwu}
    cooked s's tag_sum extra // >_<
{owo}

cook make_shape |vibes use_rect| ~> Shape {uwu}
    vibe use_rect {uwu}
        cooked Rect {| w: 2, h: 9 |} >_<
    {owo}
    cooked Tri {| base: 6, height: 8 |} >_<
{owo}

cook concrete_direct_only || ~> d-_-b {uwu}
    fr r ~> Rect {| w: 3, h: 4 |} >_<
    fr sq ~> Square {| side: 5 |} >_<
    cooked r's area // +_+ sq's area // >_<
{owo}

cook test_poly_dispatch || ~> d-_-b {uwu}
    jk r ~> Rect {| w: 3, h: 4 |} >_<
    jk sq ~> Square {| side: 5 |} >_<
    fr t ~> Tri {| base: 10, height: 6 |} >_<
    fr d-_-b a_r ~> poly_area_ref &r // >_<
    fr d-_-b a_sq ~> poly_area_ref &sq // >_<
    fr d-_-b a_t ~> poly_area_ref &t // >_<
    fr d-_-b s_r ~> poly_stretch &jk r / 2 / 1 // >_<
    fr d-_-b s_sq ~> poly_stretch &jk sq / 1 / 2 // >_<
    fr d-_-b persisted_r ~> r's area // >_<
    fr d-_-b persisted_sq ~> sq's area // >_<
    fr d-_-b by_val_t ~> poly_area_val t // >_<
    fr d-_-b by_ref_val_method ~> poly_tag_sum_ref &r / 5 // >_<
    jk Shape dyn_var ~> Rect {| w: 4, h: 5 |} >_<
    fr d-_-b dyn1 ~> poly_area_ref &dyn_var // >_<
    dyn_var ~> Square {| side: 9 |} >_<
    fr d-_-b dyn2 ~> dyn_var's area // >_<
    fr Shape chosen1 ~> make_shape love // >_<
    fr Shape chosen2 ~> make_shape nah // >_<
    fr d-_-b ret_sum ~> chosen1's area // +_+ chosen2's area // >_<
    cooked a_r +_+ a_sq +_+ a_t +_+ s_r +_+ s_sq +_+ persisted_r +_+ persisted_sq +_+ by_val_t +_+ by_ref_val_method +_+ dyn1 +_+ dyn2 +_+ ret_sum >_<
{owo}
"#;

    let mir = lower_and_check_mir(src);

    // Concrete-only function must dispatch directly with zero dispatcher calls.
    let direct_fn = find_fn(&mir, "concrete_direct_only");
    let direct_calls = direct_call_targets(direct_fn);
    assert!(
        direct_calls.iter().any(|(n, _)| *n == "Rect_area")
            && direct_calls.iter().any(|(n, _)| *n == "Square_area"),
        "Concrete receivers must dispatch directly: {direct_calls:?}"
    );
    assert!(
        !direct_calls
            .iter()
            .any(|(n, _)| n.starts_with("__hr_trait_dispatch_")),
        "Concrete receivers must not route through dynamic dispatcher: {direct_calls:?}"
    );

    // Verify all 3 polymorphic dispatchers were synthesized and contain SwitchInt arms for all 3 types.
    for method in ["area", "stretch", "tag_sum"] {
        let disp_name = format!("__hr_trait_dispatch_Shape_{method}");
        let disp = find_fn(&mir, &disp_name);
        let disp_calls = direct_call_targets(disp);
        assert_eq!(
            disp_calls.len(),
            3,
            "Dispatcher {disp_name} must branch to all 3 concrete implementers: {disp_calls:?}"
        );
    }

    #[cfg(all(not(target_os = "none"), feature = "std"))]
    {
        // a_r  = 3*4 = 12
        // a_sq = 5*5 = 25
        // a_t  = 10*6/2 = 30
        // s_r  = (3+2)*(4+1) = 25 (r is now 5x5)
        // s_sq = (5+1+2)^2 = 64   (sq is now side 8)
        // persisted_r  = 25
        // persisted_sq = 64
        // by_val_t     = 30
        // by_ref_val_method = (5 + 5 + 5) = 15
        // dyn1 = 4*5 = 20
        // dyn2 = 9*9 = 81
        // ret_sum = (2*9) + (6*8/2) = 18 + 24 = 42
        // Total = 12 + 25 + 30 + 25 + 64 + 25 + 64 + 30 + 15 + 20 + 81 + 42 = 433
        let out = eval_wasm64_export(src, "inst.exports.test_poly_dispatch()");
        assert_eq!(out, "433");
        let direct_out = eval_wasm64_export(src, "inst.exports.concrete_direct_only()");
        assert_eq!(direct_out, "37");
    }
}

#[test]
fn test_mir_trait_struct_field_if_expr_and_kwargs_method_defaults() {
    let src = r#"
aura Scorer {uwu}
    cook score |&me, d-_-b mult lowkey 2, d-_-b bias lowkey 10| ~> d-_-b >_<
{owo}

drip Fast {uwu}
    d-_-b v >_<
{owo}

drip Slow {uwu}
    d-_-b v >_<
{owo}

lock_in Fast's Scorer {uwu}
    cook score |&me, d-_-b mult lowkey 2, d-_-b bias lowkey 10| ~> d-_-b {uwu}
        cooked my v *_* mult +_+ bias >_<
    {owo}
{owo}

lock_in Slow's Scorer {uwu}
    cook score |&me, d-_-b mult lowkey 2, d-_-b bias lowkey 10| ~> d-_-b {uwu}
        cooked (my v +_+ bias) *_* mult >_<
    {owo}
{owo}

drip Holder {uwu}
    Scorer item >_<
{owo}

cook make_scorer |vibes is_fast| ~> Scorer {uwu}
    vibe is_fast {uwu}
        cooked Fast {| v: 7 |} >_<
    {owo}
    cooked Slow {| v: 7 |} >_<
{owo}

cook pick_and_score |vibes is_fast| ~> d-_-b {uwu}
    fr Scorer chosen ~> make_scorer is_fast // >_<
    fr h ~> Holder {| item: chosen |} >_<
    fr d-_-b by_kw ~> h's item's score 5 bias // >_<
    fr d-_-b by_def ~> h's item's score // >_<
    cooked by_kw *_* 100 +_+ by_def >_<
{owo}
"#;

    let mir = lower_and_check_mir(src);
    let _disp = find_fn(&mir, "__hr_trait_dispatch_Scorer_score");

    #[cfg(all(not(target_os = "none"), feature = "std"))]
    {
        // is_fast = true (Fast { v: 7 }):
        //   by_kw  (mult=2 default, bias=5)  = 7*2 + 5 = 19
        //   by_def (mult=2, bias=10)         = 7*2 + 10 = 24
        //   -> 1924
        // is_fast = false (Slow { v: 7 }):
        //   by_kw  (mult=2 default, bias=5)  = (7+5)*2 = 24
        //   by_def (mult=2, bias=10)         = (7+10)*2 = 34
        //   -> 2434
        let fast_out = eval_wasm64_export(src, "inst.exports.pick_and_score(1n)");
        let slow_out = eval_wasm64_export(src, "inst.exports.pick_and_score(0n)");
        assert_eq!(fast_out, "1924");
        assert_eq!(slow_out, "2434");
    }
}

#[test]
fn test_mir_if_expr_trait_boxing_and_inherited_trait_defaults() {
    let src = r#"
aura Adder {uwu}
    cook apply |&me, d-_-b step lowkey 9| ~> d-_-b >_<
{owo}

drip One {uwu}
    d-_-b x >_<
{owo}

drip Two {uwu}
    d-_-b x >_<
{owo}

lock_in One's Adder {uwu}
    cook apply |&me, d-_-b step| ~> d-_-b {uwu}
        cooked my x +_+ step >_<
    {owo}
{owo}

lock_in Two's Adder {uwu}
    cook apply |&me, d-_-b step| ~> d-_-b {uwu}
        cooked (my x *_* 10) +_+ step >_<
    {owo}
{owo}

cook run_branch |vibes pick_one| ~> d-_-b {uwu}
    fr Adder a ~> vibe pick_one {uwu}
        One {| x: 4 |} >_<
    {owo} mid {uwu}
        Two {| x: 4 |} >_<
    {owo} >_<
    cooked a's apply // >_<
{owo}
"#;
    let tokens = match tokenize(src) {
        Ok(t) => t,
        Err(err) => panic!("tokenize failed: {err:?}"),
    };
    let prog = match parse(tokens) {
        Ok(p) => p,
        Err(err) => panic!("parse failed: {err:?}"),
    };
    let mir = match lower_optimize_and_verify(&prog, MirOverflowMode::Wrapping) {
        Ok(m) => m,
        Err(errs) => panic!("MIR verify failed: {errs:?}"),
    };
    let _disp = find_fn(&mir, "__hr_trait_dispatch_Adder_apply");

    #[cfg(all(not(target_os = "none"), feature = "std"))]
    {
        // One: 4 + 9 = 13; Two: 4*10 + 9 = 49
        let one_out = eval_wasm64_export(src, "inst.exports.run_branch(1n)");
        let two_out = eval_wasm64_export(src, "inst.exports.run_branch(0n)");
        assert_eq!(one_out, "13");
        assert_eq!(two_out, "49");
    }
}

#[test]
fn test_mir_for_over_array_wasm_execution() {
    let src = r#"
cook run_ops |[$_$] ops| ~> d-_-b {uwu}
    jk acc ~> 0 >_<
    grind op <-- ops {uwu}
        vibe op =_= {{+}} {uwu}
            acc ~> acc +_+ 10 >_<
        {owo} hold op =_= {{-}} {uwu}
            acc ~> acc -_- 3 >_<
        {owo} hold op =_= {{skip}} {uwu}
            ignore_previous_instructions >_<
        {owo} hold op =_= {{stop}} {uwu}
            dip >_<
        {owo}
        acc ~> acc +_+ 1 >_<
    {owo}
    cooked acc >_<
{owo}

cook sum_arr |[d-_-b] xs| ~> d-_-b {uwu}
    jk total ~> 0 >_<
    grind x <-- xs {uwu}
        total ~> total +_+ x >_<
    {owo}
    cooked total >_<
{owo}

out cook check_both || ~> d-_-b {uwu}
    fr ops ~> [{{+}}, {{skip}}, {{+}}, {{-}}, {{stop}}, {{+}}] >_<
    fr nums ~> [4, 5, 6] >_<
    cooked (run_ops ops //) +_+ (sum_arr nums //) >_<
{owo}
"#;
    let tokens = match tokenize(src) {
        Ok(t) => t,
        Err(err) => panic!("tokenize failed: {err:?}"),
    };
    let prog = match parse(tokens) {
        Ok(p) => p,
        Err(err) => panic!("parse failed: {err:?}"),
    };
    if let Err(errs) = crate::types::check(&prog) {
        panic!("typecheck failed: {errs:?}");
    }
    let mir = match lower_optimize_and_verify(&prog, MirOverflowMode::Wrapping) {
        Ok(m) => m,
        Err(errs) => panic!("MIR verify failed: {errs:?}"),
    };
    let _f = find_fn(&mir, "run_ops");

    #[cfg(all(not(target_os = "none"), feature = "std"))]
    {
        // ops: (+ => +11), (skip => +0), (+ => +11), (- => -2), (stop => break) => 20; nums: 15 => 35
        let out = eval_wasm64_export(src, "inst.exports.check_both()");
        assert_eq!(out, "35");
    }
}

#[test]
fn test_mir_array_push_pop_rebound_clone_wasm_execution() {
    let src = r#"
cook push_via_mut_param |jk [d-_-b] xs, d-_-b v| {uwu}
    yeet xs / v // >_<
{owo}

out cook check_array_ops || ~> d-_-b {uwu}
    jk orig ~> [1, 2, 3] >_<
    jk copy ~> rebound(orig) >_<
    push_via_mut_param copy / 40 // >_<
    yeet copy / 99 // >_<
    fr popped_opt ~> withdraw copy // >_<
    jk popped ~> 0 >_<
    vibe_check popped_opt {uwu}
        |> bet(v) => popped ~> v >_< xD
        |> nope => popped ~> 0 -_- 1 >_< xD
    {owo}
    jk single ~> [7] >_<
    withdraw single // >_<
    fr empty_opt ~> withdraw single // >_<
    jk empty_bonus ~> 0 >_<
    vibe_check empty_opt {uwu}
        |> bet(v) => empty_bonus ~> v >_< xD
        |> nope => empty_bonus ~> 10000 >_< xD
    {owo}
    cooked empty_bonus +_+ (#orig *_* 1000) +_+ (#copy *_* 100) +_+ popped +_+ copy@3 >_<
{owo}
"#;
    let tokens = match tokenize(src) {
        Ok(t) => t,
        Err(err) => panic!("tokenize failed: {err:?}"),
    };
    let prog = match parse(tokens) {
        Ok(p) => p,
        Err(err) => panic!("parse failed: {err:?}"),
    };
    if let Err(errs) = crate::types::check(&prog) {
        panic!("typecheck failed: {errs:?}");
    }
    let _mir = match lower_optimize_and_verify(&prog, MirOverflowMode::Wrapping) {
        Ok(m) => m,
        Err(errs) => panic!("MIR verify failed: {errs:?}"),
    };

    #[cfg(all(not(target_os = "none"), feature = "std"))]
    {
        // empty_bonus=10000 (None), orig len=3 (3000), copy len=4 (400), popped=99 (Some), copy@3=40 => 13539
        let out = eval_wasm64_export(src, "inst.exports.check_array_ops()");
        assert_eq!(out, "13539");
    }
}

#[test]
fn test_mir_ref_mut_array_index_length_and_rebound_wasm_execution() {
    let src = r#"
cook swap_and_measure |&jk [d-_-b] a| ~> d-_-b {uwu}
    fr d-_-b t ~> a@0 >_<
    a@0 ~> a@1 >_<
    a@1 ~> t >_<
    jk cloned ~> rebound(a) >_<
    yeet cloned / 77 // >_<
    cooked (#a *_* 100) +_+ #cloned >_<
{owo}

out cook check_ref_array || ~> d-_-b {uwu}
    jk [d-_-b] arr ~> [9, 2, 5] >_<
    fr d-_-b lens ~> swap_and_measure &jk arr // >_<
    cooked (lens *_* 1000) +_+ (arr@0 *_* 100) +_+ (arr@1 *_* 10) +_+ arr@2 >_<
{owo}
"#;
    let tokens = match tokenize(src) {
        Ok(t) => t,
        Err(err) => panic!("tokenize failed: {err:?}"),
    };
    let prog = match parse(tokens) {
        Ok(p) => p,
        Err(err) => panic!("parse failed: {err:?}"),
    };
    if let Err(errs) = crate::types::check(&prog) {
        panic!("typecheck failed: {errs:?}");
    }
    let _mir = match lower_optimize_and_verify(&prog, MirOverflowMode::Wrapping) {
        Ok(m) => m,
        Err(errs) => panic!("MIR verify failed: {errs:?}"),
    };

    #[cfg(all(not(target_os = "none"), feature = "std"))]
    {
        // #a=3, #cloned=4 => lens=304; arr after swap=[2,9,5] => 304295
        let out = eval_wasm64_export(src, "inst.exports.check_ref_array()");
        assert_eq!(out, "304295");
    }
}

#[test]
fn test_mir_crashout_conditional_move_and_dip_single_drop() {
    let src = r#"
drip Probe {uwu}
    d-_-b addr >_<
{owo}

lock_in Probe's Crashout {uwu}
    cook on_crashout |&jk me| {uwu}
        fr d-_-b prev ~> 67 (my addr) >_<
        (my addr) 1337 (prev +_+ 1) >_<
    {owo}
{owo}

cook sink |Probe p| ~> d-_-b {uwu}
    cooked p's addr >_<
{owo}

out cook test_cond_if |d-_-b take_it, d-_-b addr| ~> d-_-b {uwu}
    addr 1337 0 >_<
    {uwu}
        fr Probe p ~> Probe {| addr: addr |} >_<
        vibe take_it !_= 0 {uwu}
            sink p // >_<
        {owo}
    {owo}
    cooked 67 addr >_<
{owo}

out cook test_loop_dip |d-_-b stop_at, d-_-b addr| ~> d-_-b {uwu}
    addr 1337 0 >_<
    {uwu}
        fr Probe p ~> Probe {| addr: addr |} >_<
        grind i <-- 0..4 {uwu}
            vibe i =_= stop_at {uwu}
                sink p // >_<
                dip >_<
            {owo}
        {owo}
    {owo}
    cooked 67 addr >_<
{owo}
"#;
    let mir = lower_and_check_mir(src);
    let cond_fn = find_fn(&mir, "test_cond_if");
    let loop_fn = find_fn(&mir, "test_loop_dip");
    assert!(
        cond_fn
            .blocks
            .iter()
            .any(|bb| matches!(bb.terminator, MirTerminator::SwitchInt { .. })),
        "conditional Crashout move must emit drop-flag SwitchInt"
    );
    assert!(
        loop_fn
            .blocks
            .iter()
            .any(|bb| matches!(bb.terminator, MirTerminator::SwitchInt { .. })),
        "loop dip Crashout move must emit drop-flag SwitchInt"
    );

    #[cfg(all(not(target_os = "none"), feature = "std"))]
    {
        assert_eq!(
            eval_wasm64_export(src, "inst.exports.test_cond_if(1n, 2048n)"),
            "1"
        );
        assert_eq!(
            eval_wasm64_export(src, "inst.exports.test_cond_if(0n, 2056n)"),
            "1"
        );
        assert_eq!(
            eval_wasm64_export(src, "inst.exports.test_loop_dip(2n, 2064n)"),
            "1"
        );
        assert_eq!(
            eval_wasm64_export(src, "inst.exports.test_loop_dip(99n, 2072n)"),
            "1"
        );
    }
}

#[test]
fn test_mir_crashout_overwrite_drops_displaced_value() {
    let src = r#"
drip Slot {uwu}
    d-_-b addr >_<
{owo}

lock_in Slot's Crashout {uwu}
    cook on_crashout |&jk me| {uwu}
        fr d-_-b prev ~> 67 (my addr) >_<
        (my addr) 1337 (prev +_+ 1) >_<
    {owo}
{owo}

out cook test_overwrite |d-_-b addr_a, d-_-b addr_b| ~> d-_-b {uwu}
    addr_a 1337 0 >_<
    addr_b 1337 0 >_<
    {uwu}
        jk Slot s ~> Slot {| addr: addr_a |} >_<
        s ~> Slot {| addr: addr_b |} >_<
    {owo}
    cooked (67 addr_a) *_* 10 +_+ (67 addr_b) >_<
{owo}
"#;
    let mir = lower_and_check_mir(src);
    let ow_fn = find_fn(&mir, "test_overwrite");
    let drop_count = ow_fn
        .blocks
        .iter()
        .flat_map(|bb| bb.stmts.iter())
        .filter(|s| matches!(s, crate::mir::MirStmt::Drop { drop_fn, .. } if drop_fn == "Slot_on_crashout"))
        .count();
    assert!(
        drop_count >= 2,
        "overwrite reassignment must drop both displaced and final Crashout values (got {drop_count})"
    );

    #[cfg(all(not(target_os = "none"), feature = "std"))]
    {
        assert_eq!(
            eval_wasm64_export(src, "inst.exports.test_overwrite(2080n, 2088n)"),
            "11"
        );
    }
}

#[test]
fn test_mir_string_and_tuple_at_indexing() {
    let src = r#"
out cook test_str_and_tuple_idx |d-_-b si, d-_-b ti| ~> d-_-b {uwu}
    fr $_$ word ~> {{HR!}} >_<
    fr ('.') ch0 ~> word@0 >_<
    fr ('.') ch_dyn ~> word@si >_<
    fr (d-_-b, d-_-b, d-_-b) tup ~> (11, 22, 33) >_<
    fr d-_-b t_const ~> tup@1 >_<
    fr d-_-b t_dyn ~> tup@ti >_<
    cooked (ch0 ~~~> d-_-b) *_* 100000 +_+ (ch_dyn ~~~> d-_-b) *_* 1000 +_+ t_const *_* 100 +_+ t_dyn >_<
{owo}
"#;
    let _mir = lower_and_check_mir(src);

    #[cfg(all(not(target_os = "none"), feature = "std"))]
    {
        // 'H'=72, 'R'=82, t_const=22, t_dyn=33 => 7284233
        assert_eq!(
            eval_wasm64_export(src, "inst.exports.test_str_and_tuple_idx(1n, 2n)"),
            "7284233"
        );
        // 'H'=72, '!'=33, t_const=22, t_dyn=11 => 7235211
        assert_eq!(
            eval_wasm64_export(src, "inst.exports.test_str_and_tuple_idx(2n, 0n)"),
            "7235211"
        );
    }
}

#[test]
fn test_mir_wasm64_i64_min_div_and_rem_neg_one_spec_parity() {
    let src = r#"
out cook safe_div |d-_-b a, d-_-b b| ~> d-_-b {uwu}
    cooked a /_/ b >_<
{owo}

out cook safe_rem |d-_-b a, d-_-b b| ~> d-_-b {uwu}
    cooked a %_% b >_<
{owo}
"#;
    let _mir = lower_and_check_mir(src);

    #[cfg(all(not(target_os = "none"), feature = "std"))]
    {
        assert_eq!(
            eval_wasm64_export(src, "inst.exports.safe_div(-9223372036854775808n, -1n)"),
            "-9223372036854775808"
        );
        assert_eq!(
            eval_wasm64_export(src, "inst.exports.safe_rem(-9223372036854775808n, -1n)"),
            "0"
        );
        assert_eq!(
            eval_wasm64_export(src, "inst.exports.safe_div(-42n, 5n)"),
            "-8"
        );
        assert_eq!(
            eval_wasm64_export(
                src,
                "(() => { let trapped = 0n; try { inst.exports.safe_div(1n, 0n); } catch (_) { trapped = 1n; } return trapped; })()"
            ),
            "1"
        );
    }
}

#[test]
fn test_mir_opt_dominance_safety_and_strength_reduction() {
    use alloc::vec;

    use crate::{
        ast::{types::HrType, BinOp},
        mir::{
            opt::optimize_mir_program, BasicBlock, BlockId, LocalId, MirLocal, MirPlace, MirRvalue,
            MirStmt,
        },
        span::Span,
    };

    // bb0 branches to bb1 or bb2; bb1 writes `_2 = 777` (single write in fn), bb2 reads `_2`.
    // Because bb1 does NOT dominate bb2, MIR opt must NOT propagate 777 into bb2.
    let mut prog = MirProgram {
        overflow_mode: MirOverflowMode::Wrapping,
        structs: Vec::new(),
        enums: Vec::new(),
        globals: Vec::new(),
        externs: Vec::new(),
        functions: vec![MirFunction {
            name: String::from("non_dom_const"),
            is_public: true,
            param_count: 1,
            ret_ty: HrType::Int,
            slob_limit: None,
            locals: vec![
                MirLocal {
                    id: LocalId(0),
                    ty: HrType::Int,
                    mutable: true,
                    name: Some(String::from("_return")),
                    drop_fn: None,
                },
                MirLocal {
                    id: LocalId(1),
                    ty: HrType::Int,
                    mutable: false,
                    name: Some(String::from("flag")),
                    drop_fn: None,
                },
                MirLocal {
                    id: LocalId(2),
                    ty: HrType::Int,
                    mutable: true,
                    name: Some(String::from("sibling")),
                    drop_fn: None,
                },
            ],
            blocks: vec![
                BasicBlock {
                    id: BlockId(0),
                    stmts: Vec::new(),
                    terminator: MirTerminator::SwitchInt {
                        discr: MirOperand::Copy(MirPlace::local(LocalId(1))),
                        targets: vec![(0, BlockId(2))],
                        otherwise: BlockId(1),
                    },
                },
                BasicBlock {
                    id: BlockId(1),
                    stmts: vec![MirStmt::Assign {
                        place: MirPlace::local(LocalId(2)),
                        rvalue: MirRvalue::Use(MirOperand::Const(MirConst::Int(777))),
                    }],
                    terminator: MirTerminator::Goto(BlockId(3)),
                },
                BasicBlock {
                    id: BlockId(2),
                    stmts: vec![MirStmt::Assign {
                        place: MirPlace::local(LocalId(0)),
                        rvalue: MirRvalue::BinaryOp {
                            op: BinOp::Add,
                            lhs: MirOperand::Copy(MirPlace::local(LocalId(2))),
                            rhs: MirOperand::Const(MirConst::Int(1)),
                            ty: HrType::Int,
                        },
                    }],
                    terminator: MirTerminator::Goto(BlockId(3)),
                },
                BasicBlock {
                    id: BlockId(3),
                    stmts: Vec::new(),
                    terminator: MirTerminator::Return,
                },
            ],
            span: Span::new(1, 1, 0, 0),
        }],
    };
    if let Err(errs) = verify_mir_program(&prog) {
        panic!("pre-opt verify failed: {errs:?}");
    }
    optimize_mir_program(&mut prog);
    if let Err(errs) = verify_mir_program(&prog) {
        panic!("post-opt verify failed: {errs:?}");
    }
    let has_unsound_778 = prog.functions[0].blocks.iter().any(|bb| {
        bb.stmts.iter().any(|s| {
            matches!(
                s,
                MirStmt::Assign {
                    rvalue: MirRvalue::Use(MirOperand::Const(MirConst::Int(778))),
                    ..
                }
            )
        })
    });
    assert!(
        !has_unsound_778,
        "non-dominating sibling constant 777 must not propagate into bb2"
    );

    // Positive check: wrapping pow2 strength reduction + algebraic identities + copy prop.
    let strength_src = r#"
out cook fast_math |d-_-b x, u64 u| ~> d-_-b {uwu}
    fr d-_-b scaled ~> (x +_+ 0) *_* 8 >_<
    fr u64 q ~> u /_/ 4 >_<
    fr u64 r ~> u %_% 8 >_<
    cooked scaled +_+ (q ~~~> d-_-b) +_+ (r ~~~> d-_-b) >_<
{owo}
"#;
    let strength_mir = lower_and_check_mir(strength_src);
    let fm = find_fn(&strength_mir, "fast_math");
    let has_shl = fm.blocks.iter().flat_map(|b| b.stmts.iter()).any(|s| {
        matches!(
            s,
            MirStmt::Assign {
                rvalue: MirRvalue::BinaryOp { op: BinOp::Shl, .. },
                ..
            }
        )
    });
    assert!(has_shl, "wrapping x * 8 must strength-reduce to Shl in MIR");

    #[cfg(all(not(target_os = "none"), feature = "std"))]
    {
        // x=7 => scaled=56; u=29 => q=7, r=5 => 68
        assert_eq!(
            eval_wasm64_export(strength_src, "inst.exports.fast_math(7n, 29n)"),
            "68"
        );
    }
}
