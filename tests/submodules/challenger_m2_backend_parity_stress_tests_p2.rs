use super::*;

#[test]
#[cfg(feature = "codegen")]
fn test_adv_m2_differential_vector3d_pipeline() {
    // Pipeline: Vector3D with scale and translate via mutable references
    // Initial: (1, 2, 3)
    // Scale by 3: (3, 6, 9)
    // Translate by (10, 20, 30): (13, 26, 39)
    // Sum: 13 + 26 + 39 = 78

    let source = "\n    drip Vec3 {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n        d-_-b z >_<\n    {owo}\n\n    cook scale |&jk Vec3 v, d-_-b factor| {uwu}\n        v's x ~> v's x *_* factor >_<\n        v's y ~> v's y *_* factor >_<\n        v's z ~> v's z *_* factor >_<\n    {owo}\n\n    cook translate |&jk Vec3 v, d-_-b dx, d-_-b dy, d-_-b dz| {uwu}\n        v's x ~> v's x +_+ dx >_<\n        v's y ~> v's y +_+ dy >_<\n        v's z ~> v's z +_+ dz >_<\n    {owo}\n\n    jk mut v ~> Vec3 {| x: 1, y: 2, z: 3 |} >_<\n    scale &jk v / 3 // >_<\n    translate &jk v / 10 / 20 / 30 // >_<\n    jk total ~> v's x +_+ v's y +_+ v's z >_<\n    ngl total >_<\n    ";

    // 1. Interpreter Execution
    let (_, interp_out) = run_interpreted_source(source);
    assert_eq!(interp_out, vec!["78"]);
    let interp_result: i64 = interp_out[0].parse().unwrap();

    // 2. LLVM Native JIT Execution
    let vec3_struct = make_struct_item(
        "Vec3",
        vec![("x", HrType::Int), ("y", HrType::Int), ("z", HrType::Int)],
    );
    let main_fn = make_main_fn(
        vec![
            Stmt::VarDecl {
                name: "v".into(),
                ty: Some(HrType::Named("Vec3".to_string())),
                value: Expr::StructLit {
                    name: "Vec3".into(),
                    fields: vec![
                        (
                            "x".into(),
                            Expr::IntLit {
                                value: 1,
                                span: test_span(),
                            },
                        ),
                        (
                            "y".into(),
                            Expr::IntLit {
                                value: 2,
                                span: test_span(),
                            },
                        ),
                        (
                            "z".into(),
                            Expr::IntLit {
                                value: 3,
                                span: test_span(),
                            },
                        ),
                    ],
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            // scale x
            Stmt::Assignment {
                target: Box::new(Expr::FieldAccess {
                    object: Box::new(Expr::Ident {
                        name: "v".into(),
                        span: test_span(),
                    }),
                    field: "x".into(),
                    span: test_span(),
                }),
                value: Expr::BinaryOp {
                    left: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Ident {
                            name: "v".into(),
                            span: test_span(),
                        }),
                        field: "x".into(),
                        span: test_span(),
                    }),
                    op: BinOp::Mul,
                    right: Box::new(Expr::IntLit {
                        value: 3,
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                span: test_span(),
            },
            // scale y
            Stmt::Assignment {
                target: Box::new(Expr::FieldAccess {
                    object: Box::new(Expr::Ident {
                        name: "v".into(),
                        span: test_span(),
                    }),
                    field: "y".into(),
                    span: test_span(),
                }),
                value: Expr::BinaryOp {
                    left: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Ident {
                            name: "v".into(),
                            span: test_span(),
                        }),
                        field: "y".into(),
                        span: test_span(),
                    }),
                    op: BinOp::Mul,
                    right: Box::new(Expr::IntLit {
                        value: 3,
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                span: test_span(),
            },
            // scale z
            Stmt::Assignment {
                target: Box::new(Expr::FieldAccess {
                    object: Box::new(Expr::Ident {
                        name: "v".into(),
                        span: test_span(),
                    }),
                    field: "z".into(),
                    span: test_span(),
                }),
                value: Expr::BinaryOp {
                    left: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Ident {
                            name: "v".into(),
                            span: test_span(),
                        }),
                        field: "z".into(),
                        span: test_span(),
                    }),
                    op: BinOp::Mul,
                    right: Box::new(Expr::IntLit {
                        value: 3,
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                span: test_span(),
            },
            // translate x
            Stmt::Assignment {
                target: Box::new(Expr::FieldAccess {
                    object: Box::new(Expr::Ident {
                        name: "v".into(),
                        span: test_span(),
                    }),
                    field: "x".into(),
                    span: test_span(),
                }),
                value: Expr::BinaryOp {
                    left: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Ident {
                            name: "v".into(),
                            span: test_span(),
                        }),
                        field: "x".into(),
                        span: test_span(),
                    }),
                    op: BinOp::Add,
                    right: Box::new(Expr::IntLit {
                        value: 10,
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                span: test_span(),
            },
            // translate y
            Stmt::Assignment {
                target: Box::new(Expr::FieldAccess {
                    object: Box::new(Expr::Ident {
                        name: "v".into(),
                        span: test_span(),
                    }),
                    field: "y".into(),
                    span: test_span(),
                }),
                value: Expr::BinaryOp {
                    left: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Ident {
                            name: "v".into(),
                            span: test_span(),
                        }),
                        field: "y".into(),
                        span: test_span(),
                    }),
                    op: BinOp::Add,
                    right: Box::new(Expr::IntLit {
                        value: 20,
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                span: test_span(),
            },
            // translate z
            Stmt::Assignment {
                target: Box::new(Expr::FieldAccess {
                    object: Box::new(Expr::Ident {
                        name: "v".into(),
                        span: test_span(),
                    }),
                    field: "z".into(),
                    span: test_span(),
                }),
                value: Expr::BinaryOp {
                    left: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Ident {
                            name: "v".into(),
                            span: test_span(),
                        }),
                        field: "z".into(),
                        span: test_span(),
                    }),
                    op: BinOp::Add,
                    right: Box::new(Expr::IntLit {
                        value: 30,
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Return {
                value: Some(Expr::BinaryOp {
                    left: Box::new(Expr::BinaryOp {
                        left: Box::new(Expr::FieldAccess {
                            object: Box::new(Expr::Ident {
                                name: "v".into(),
                                span: test_span(),
                            }),
                            field: "x".into(),
                            span: test_span(),
                        }),
                        op: BinOp::Add,
                        right: Box::new(Expr::FieldAccess {
                            object: Box::new(Expr::Ident {
                                name: "v".into(),
                                span: test_span(),
                            }),
                            field: "y".into(),
                            span: test_span(),
                        }),
                        span: test_span(),
                    }),
                    op: BinOp::Add,
                    right: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Ident {
                            name: "v".into(),
                            span: test_span(),
                        }),
                        field: "z".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                }),
                span: test_span(),
            },
        ],
        Some(HrType::Int),
    );

    let prog = Program {
        items: vec![vec3_struct, Item::Function(main_fn)],
    };
    let llvm_result = codegen::jit_run(&prog).expect("LLVM JIT run failed");
    assert_eq!(llvm_result, 78);

    // Differential Check: Interpreter and LLVM must match bit-identically!
    assert_eq!(
        interp_result, llvm_result,
        "Interpreter and LLVM output must be identical"
    );
}

#[test]
fn test_adv_m2_cranelift_backend_parity_test_suite_execution() {
    let use_offline = std::env::var("CARGO_NET_OFFLINE").as_deref() == Ok("true")
        || std::path::Path::new("target/.cargo_home_mirror").exists();
    let mut cmd = Command::new("cargo");
    cmd.arg("test");
    if use_offline {
        cmd.arg("--offline");
    }
    let output = cmd
        .args([
            "-j",
            "2",
            "--manifest-path",
            "hr-codegen-cl/Cargo.toml",
            "--",
            "--test-threads=2",
        ])
        .output()
        .expect("Failed to run cargo test on hr-codegen-cl");

    assert!(
        output.status.success(),
        "Cranelift JIT test suite failed:
stdout: {}
stderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
