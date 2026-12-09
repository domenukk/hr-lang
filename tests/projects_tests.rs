//! Integration tests for the three HR-lang example projects.
//!
//! Tests verify that each .hr file can be successfully lexed and parsed
//! through the HR-lang pipeline. For standalone programs (without network/IO
//! dependencies), we also verify interpretation and output.

use hr_lang::{
    interpreter::{env::Env, interpret_with_env},
    lexer::tokenize,
    parser::parse,
};

/// Read a .hr file from the examples directory and return its contents.
fn read_example(path: &str) -> String {
    let full_path = format!("examples/{path}");
    std::fs::read_to_string(&full_path)
        .unwrap_or_else(|e| panic!("Failed to read {full_path}: {e}"))
}

/// Full pipeline: lex → parse a source string. Panics with descriptive error on failure.
fn lex_and_parse(source: &str, file_label: &str) {
    let tokens = tokenize(source).unwrap_or_else(|errors| {
        let msg = errors
            .iter()
            .map(|e| format!("{e}"))
            .collect::<Vec<_>>()
            .join("\n  ");
        panic!("Lexer errors in {file_label}:\n  {msg}");
    });
    let _program = parse(tokens).unwrap_or_else(|errors| {
        let msg = errors
            .iter()
            .map(|e| format!("{e}"))
            .collect::<Vec<_>>()
            .join("\n  ");
        panic!("Parser errors in {file_label}:\n  {msg}");
    });
}

/// Full pipeline: read file → lex → parse. Verifies the file is syntactically valid.
fn lex_and_parse_file(path: &str) {
    let source = read_example(path);
    lex_and_parse(&source, path);
}

// ══════════════════════════════════════════════════════════════════
// Project 1: Script Server
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_script_server_server_hr_lexes_and_parses() {
    lex_and_parse_file("script-server/server.hr");
}

#[test]
fn test_script_server_engine_hr_lexes_and_parses() {
    lex_and_parse_file("script-server/engine.hr");
}

#[test]
fn test_script_server_has_minimum_line_count() {
    let server = read_example("script-server/server.hr");
    let engine = read_example("script-server/engine.hr");
    let total_lines = server.lines().count() + engine.lines().count();
    assert!(
        total_lines >= 150,
        "script-server should have >= 150 total lines, got {total_lines}"
    );
}

// ══════════════════════════════════════════════════════════════════
// Project 2: Task Manager
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_task_manager_main_hr_lexes_and_parses() {
    lex_and_parse_file("task-manager/main.hr");
}

#[test]
fn test_task_manager_tasks_hr_lexes_and_parses() {
    lex_and_parse_file("task-manager/tasks.hr");
}

#[test]
fn test_task_manager_storage_hr_lexes_and_parses() {
    lex_and_parse_file("task-manager/storage.hr");
}

#[test]
fn test_task_manager_has_minimum_line_count() {
    let main = read_example("task-manager/main.hr");
    let tasks = read_example("task-manager/tasks.hr");
    let storage = read_example("task-manager/storage.hr");
    let total_lines = main.lines().count() + tasks.lines().count() + storage.lines().count();
    assert!(
        total_lines >= 200,
        "task-manager should have >= 200 total lines, got {total_lines}"
    );
}

// ══════════════════════════════════════════════════════════════════
// Project 3: Data Pipeline
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_data_pipeline_pipeline_hr_lexes_and_parses() {
    lex_and_parse_file("data-pipeline/pipeline.hr");
}

#[test]
fn test_data_pipeline_transforms_hr_lexes_and_parses() {
    lex_and_parse_file("data-pipeline/transforms.hr");
}

#[test]
fn test_data_pipeline_has_minimum_line_count() {
    let pipeline = read_example("data-pipeline/pipeline.hr");
    let transforms = read_example("data-pipeline/transforms.hr");
    let total_lines = pipeline.lines().count() + transforms.lines().count();
    assert!(
        total_lines >= 100,
        "data-pipeline should have >= 100 total lines, got {total_lines}"
    );
}

// ══════════════════════════════════════════════════════════════════
// Cross-project structural tests
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_all_project_directories_exist() {
    assert!(
        std::path::Path::new("examples/script-server").is_dir(),
        "examples/script-server/ directory should exist"
    );
    assert!(
        std::path::Path::new("examples/task-manager").is_dir(),
        "examples/task-manager/ directory should exist"
    );
    assert!(
        std::path::Path::new("examples/data-pipeline").is_dir(),
        "examples/data-pipeline/ directory should exist"
    );
}

#[test]
fn test_script_server_file_count() {
    let hr_files: Vec<_> = std::fs::read_dir("examples/script-server")
        .expect("should read script-server dir")
        .map(|e| e.expect("read_dir entry"))
        .filter(|e| e.path().extension().is_some_and(|ext| ext == "hr"))
        .collect();
    assert!(
        hr_files.len() >= 2,
        "script-server should have >= 2 .hr files, got {}",
        hr_files.len()
    );
}

#[test]
fn test_task_manager_file_count() {
    let hr_files: Vec<_> = std::fs::read_dir("examples/task-manager")
        .expect("should read task-manager dir")
        .map(|e| e.expect("read_dir entry"))
        .filter(|e| e.path().extension().is_some_and(|ext| ext == "hr"))
        .collect();
    assert!(
        hr_files.len() >= 3,
        "task-manager should have >= 3 .hr files, got {}",
        hr_files.len()
    );
}

#[test]
fn test_data_pipeline_file_count() {
    let hr_files: Vec<_> = std::fs::read_dir("examples/data-pipeline")
        .expect("should read data-pipeline dir")
        .map(|e| e.expect("read_dir entry"))
        .filter(|e| e.path().extension().is_some_and(|ext| ext == "hr"))
        .collect();
    assert!(
        hr_files.len() >= 2,
        "data-pipeline should have >= 2 .hr files, got {}",
        hr_files.len()
    );
}

// ══════════════════════════════════════════════════════════════════
// Content verification tests
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_script_server_uses_hr_theme() {
    let server = read_example("script-server/server.hr");
    let engine = read_example("script-server/engine.hr");
    let combined = format!("{server}\n{engine}");

    // Verify HR-themed elements
    assert!(combined.contains("perform"), "Should use 'perform' keyword");
    assert!(combined.contains("~//~"), "Should have HR-lang comments");
    assert!(combined.contains("og"), "Should use 'hard' constants");
    assert!(combined.contains("tax"), "Should use module imports");
}

#[test]
fn test_task_manager_uses_hr_statuses() {
    let tasks = read_example("task-manager/tasks.hr");

    // Verify HR-themed task statuses
    assert!(
        tasks.contains("onboarding"),
        "Should have 'onboarding' status"
    );
    assert!(
        tasks.contains("in review"),
        "Should have 'in review' status"
    );
    assert!(
        tasks.contains("terminated"),
        "Should have 'terminated' status"
    );
}

#[test]
fn test_task_manager_uses_module_system() {
    let main = read_example("task-manager/main.hr");

    // Verify module system usage (pride/tax)
    assert!(main.contains("tax storage"), "Should import storage module");
    assert!(main.contains("tax tasks"), "Should import tasks module");
}

#[test]
fn test_data_pipeline_demonstrates_operations() {
    let pipeline = read_example("data-pipeline/pipeline.hr");
    let transforms = read_example("data-pipeline/transforms.hr");
    let combined = format!("{pipeline}\n{transforms}");

    // Verify data processing operations
    assert!(combined.contains("+_+"), "Should use addition operator");
    assert!(combined.contains("/_/"), "Should use division operator");
    assert!(
        combined.contains("*_*"),
        "Should use multiplication operator"
    );
    assert!(
        combined.contains("doomscroll"),
        "Should use doomscroll while loops for iteration"
    );
}

// ══════════════════════════════════════════════════════════════════
// Interpretation tests for standalone code fragments
// ══════════════════════════════════════════════════════════════════

/// Run a source program through the full pipeline and return output.
fn interpret_ok(source: &str) -> Vec<String> {
    let tokens = tokenize(source).unwrap_or_else(|errors| {
        let msg = errors
            .iter()
            .map(|e| format!("{e}"))
            .collect::<Vec<_>>()
            .join("\n  ");
        panic!("Lexer errors:\n  {msg}");
    });
    let program = parse(tokens).unwrap_or_else(|errors| {
        let msg = errors
            .iter()
            .map(|e| format!("{e}"))
            .collect::<Vec<_>>()
            .join("\n  ");
        panic!("Parser errors:\n  {msg}");
    });
    let mut env = Env::new();
    interpret_with_env(&program, &mut env).unwrap_or_else(|errors| {
        let msg = errors
            .iter()
            .map(|e| format!("{e}"))
            .collect::<Vec<_>>()
            .join("\n  ");
        panic!("Interpreter errors:\n  {msg}");
    });
    env.get_output().to_vec()
}

#[test]
fn test_data_pipeline_sum_logic() {
    // Test the sum_array logic used in data-pipeline/transforms.hr
    let src = r#"
        cook sum_array |[d-_-b] arr| ~> d-_-b {uwu}
            jk total ~> 0 >_<
            jk count ~> #arr >_<
            jk i ~> 0 >_<
            doomscroll i <3 count {uwu}
                total ~> total +_+ arr@i >_<
                i ~> i +_+ 1 >_<
            {owo}
            cooked total >_<
        {owo}
        jk salaries ~> [95000, 87000, 72000, 110000, 65000] >_<
        ngl sum_array salaries // >_<
    "#;
    let out = interpret_ok(src);
    assert_eq!(out, vec!["429000"]);
}

#[test]
fn test_data_pipeline_average_logic() {
    // Test the average logic from the transforms module
    let src = concat!(
        r#"
        cook sum_array |[d-_-b] arr| ~> d-_-b {uwu}
            jk total ~> 0 >_<
            jk count ~> #arr >_<
            jk i ~> 0 >_<
            doomscroll i <3 count {uwu}
                total ~> total +_+ arr@i >_<
                i ~> i +_+ 1 >_<
            {owo}
            cooked total >_<
        {owo}
        cook average |[d-_-b] arr| ~> d-_-b {uwu}
            jk count ~> #arr >_<
            vibe count "#,
        "=_=",
        r#" 0 {uwu} cooked 0 >_< {owo}
            jk total ~> sum_array arr // >_<
            cooked total /_/ count >_<
        {owo}
        ngl average [10, 20, 30, 40, 50] // >_<
    "#
    );
    let out = interpret_ok(src);
    assert_eq!(out, vec!["30"]);
}

#[test]
fn test_data_pipeline_find_min_max_logic() {
    // Test min/max logic from the transforms module
    let src = concat!(
        r#"
        cook find_min |[d-_-b] arr| ~> d-_-b {uwu}
            jk count ~> #arr >_<
            vibe count "#,
        "=_=",
        r#" 0 {uwu} cooked 0 >_< {owo}
            jk min_val ~> arr@0 >_<
            jk i ~> 1 >_<
            doomscroll i <3 count {uwu}
                jk val ~> arr@i >_<
                vibe val <3 min_val {uwu}
                    min_val ~> val >_<
                {owo}
                i ~> i +_+ 1 >_<
            {owo}
            cooked min_val >_<
        {owo}
        cook find_max |[d-_-b] arr| ~> d-_-b {uwu}
            jk count ~> #arr >_<
            vibe count "#,
        "=_=",
        r#" 0 {uwu} cooked 0 >_< {owo}
            jk max_val ~> arr@0 >_<
            jk i ~> 1 >_<
            doomscroll i <3 count {uwu}
                jk val ~> arr@i >_<
                vibe val </3 max_val {uwu}
                    max_val ~> val >_<
                {owo}
                i ~> i +_+ 1 >_<
            {owo}
            cooked max_val >_<
        {owo}
        ngl find_min [5, 3, 8, 1, 9] // >_<
        ngl find_max [5, 3, 8, 1, 9] // >_<
    "#
    );
    let out = interpret_ok(src);
    assert_eq!(out, vec!["1", "9"]);
}

#[test]
fn test_data_pipeline_raise_logic() {
    // Test the apply_raises logic from transforms
    let src = r#"
        cook apply_raises |[d-_-b] salaries, d-_-b percent| ~> [d-_-b] {uwu}
            jk result ~> [0] >_<
            withdraw result // >_<
            jk count ~> #salaries >_<
            jk i ~> 0 >_<
            doomscroll i <3 count {uwu}
                jk salary ~> salaries@i >_<
                jk raise_amount ~> salary *_* percent /_/ 100 >_<
                jk new_salary ~> salary +_+ raise_amount >_<
                yeet result / new_salary // >_<
                i ~> i +_+ 1 >_<
            {owo}
            cooked result >_<
        {owo}
        ngl apply_raises [100000, 80000] / 10 // >_<
    "#;
    let out = interpret_ok(src);
    assert_eq!(out, vec!["[110000, 88000]"]);
}

#[test]
fn test_task_manager_status_transition_logic() {
    // Test the task status transition logic from tasks.hr
    let src = concat!(
        r#"
        jk statuses ~> [{{onboarding}}, {{onboarding}}, {{in review}}] >_<

        ~//~ Move first task to "in review"
        vibe statuses@0 "#,
        "=_=",
        r#" {{onboarding}} {uwu}
            statuses@0 ~> {{in review}} >_<
        {owo}

        ~//~ Terminate second task
        statuses@1 ~> {{terminated}} >_<

        ngl statuses@0 >_<
        ngl statuses@1 >_<
        ngl statuses@2 >_<
    "#
    );
    let out = interpret_ok(src);
    assert_eq!(out, vec!["in review", "terminated", "in review"]);
}

#[test]
fn test_task_manager_filter_by_status_logic() {
    // Test the filter_by_status logic from tasks.hr
    let src = concat!(
        r#"
        jk statuses ~> [{{onboarding}}, {{in review}}, {{terminated}}, {{onboarding}}, {{in review}}] >_<
        jk result ~> [0] >_<
        withdraw result // >_<
        jk count ~> #statuses >_<
        jk i ~> 0 >_<
        doomscroll i <3 count {uwu}
            jk status ~> statuses@i >_<
            vibe status "#,
        "=_=",
        r#" {{onboarding}} {uwu}
                yeet result / i // >_<
            {owo}
            i ~> i +_+ 1 >_<
        {owo}
        ngl result >_<
    "#
    );
    let out = interpret_ok(src);
    assert_eq!(out, vec!["[0, 3]"]);
}

#[test]
fn test_script_server_validate_logic() {
    // Test script validation logic from server.hr
    let src = concat!(
        r#"
        og d-_-b MAX_SCRIPT_SIZE ~> 100 >_<

        cook validate_script |$_$ code| ~> $_$ {uwu}
            jk code_len ~> #code >_<
            vibe code_len "#,
        "=_=",
        r#" 0 {uwu}
                cooked {{error: empty script}} >_<
            {owo}
            vibe code_len </3 MAX_SCRIPT_SIZE {uwu}
                cooked {{error: too large}} >_<
            {owo}
            cooked {{ok}} >_<
        {owo}

        ngl validate_script {{}} // >_<
        ngl validate_script {{hello}} // >_<
    "#
    );
    let out = interpret_ok(src);
    assert_eq!(out, vec!["error: empty script", "ok"]);
}

#[test]
fn test_script_server_format_response_logic() {
    // Test HTTP response formatting logic
    let src = concat!(
        r#"
        cook format_response |d-_-b status, $_$ content_type, $_$ payload| ~> $_$ {uwu}
            jk status_str ~> status ~~~> $_$ >_<
            jk status_text ~> {{}} >_<
            vibe status "#,
        "=_=",
        r#" 200 {uwu}
                status_text ~> {{OK}} >_<
            {owo}
            hold status "#,
        "=_=",
        r#" 404 {uwu}
                status_text ~> {{Not Found}} >_<
            {owo}
            mid {uwu}
                status_text ~> {{Unknown}} >_<
            {owo}
            cooked status_str o_o {{ }} o_o status_text o_o {{ | }} o_o content_type o_o {{ | }} o_o payload >_<
        {owo}
        ngl format_response 200 / {{text/html}} / {{hello}} // >_<
        ngl format_response 404 / {{application/json}} / {{not found}} // >_<
    "#
    );
    let out = interpret_ok(src);
    assert_eq!(
        out,
        vec![
            "200 OK | text/html | hello",
            "404 Not Found | application/json | not found"
        ]
    );
}

fn interpret_with_path(source: &str, module_path: &std::path::Path) -> Vec<String> {
    let tokens = tokenize(source).unwrap();
    let program = parse(tokens).unwrap();
    let mut env = Env::new();
    env.set_module_search_path(module_path.to_path_buf());
    interpret_with_env(&program, &mut env).unwrap();
    env.get_output().to_vec()
}

#[test]
fn test_hrms_payroll_calculations() {
    let src = r#"
        tax payroll >_<
        jk t1 ~> calculate_tax 25000.0 // >_<
        jk t2 ~> calculate_tax 50000.0 // >_<
        jk t3 ~> calculate_tax 100000.0 // >_<
        jk t4 ~> calculate_tax 150000.0 // >_<
        
        jk ded1 ~> calculate_deductions 50000.0 // >_<
        jk net1 ~> calculate_net_pay 50000.0 // >_<
        
        jk bonus1 ~> calculate_bonus 100000.0 / 5 // >_<
        jk ctc1 ~> calculate_ctc 100000.0 / 5 // >_<
        
        jk band1 ~> salary_band 30000.0 // >_<
        jk band2 ~> salary_band 60000.0 // >_<
        
        jk ot1 ~> calculate_overtime 104000.0 / 10.0 // >_<
        
        ngl {{t1: }} o_o t1 ~~~> $_$ >_<
        ngl {{t2: }} o_o t2 ~~~> $_$ >_<
        ngl {{t3: }} o_o t3 ~~~> $_$ >_<
        ngl {{t4: }} o_o t4 ~~~> $_$ >_<
        ngl {{ded1: }} o_o ded1 ~~~> $_$ >_<
        ngl {{net1: }} o_o net1 ~~~> $_$ >_<
        ngl {{bonus1: }} o_o bonus1 ~~~> $_$ >_<
        ngl {{ctc1: }} o_o ctc1 ~~~> $_$ >_<
        ngl band1 >_<
        ngl band2 >_<
        ngl {{ot1: }} o_o ot1 ~~~> $_$ >_<
    "#;
    let path = std::path::Path::new("projects/hrms/src/hr_files");
    let out = interpret_with_path(src, path);
    assert_eq!(
        out,
        vec![
            "t1: 2500",
            "t2: 7000",
            "t3: 20000",
            "t4: 36500",
            "ded1: 5500",
            "net1: 37500",
            "bonus1: 15000",
            "ctc1: 122650",
            "Entry Level",
            "Mid Level",
            "ot1: 750",
        ]
    );
}
