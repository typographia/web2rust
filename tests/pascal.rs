//! The statement parser, against snippets and against the real `tex.p`.
//!
//! The snippets pin the shape of the tree for one construct each; the last
//! test parses all 356 routines of `tex.p`, which is what says the subset is
//! complete rather than merely plausible.

use web2rust::pascal::{self, BinOp, Expr, Stmt, StmtKind};
use web2rust::Lexer;

/// Parse one statement.
fn one(src: &str) -> Stmt {
    let lexed = Lexer::new(src.as_bytes()).lex().expect("the snippet lexes");
    pascal::statement(&lexed.tokens).expect("the snippet parses")
}

/// Parse one `begin ... end`.
fn block(src: &str) -> Stmt {
    let lexed = Lexer::new(src.as_bytes()).lex().expect("the snippet lexes");
    pascal::block(&lexed.tokens).expect("the block parses")
}

/// The statements of a compound.
fn body(stmt: &Stmt) -> &[Stmt] {
    match &stmt.kind {
        StmtKind::Compound(body) => body,
        other => panic!("expected a compound, got {other:?}"),
    }
}

#[test]
fn an_assignment_target_keeps_its_selectors() {
    let stmt = one("mem[p+1].hh.rh:=0");
    let StmtKind::Assign(Expr::Field(index, field), Expr::Int(0)) = &stmt.kind else {
        panic!("expected an assignment, got {:?}", stmt.kind);
    };
    assert_eq!(field, "rh");
    let Expr::Field(inner, half) = &**index else {
        panic!("expected a field, got {index:?}");
    };
    assert_eq!(half, "hh");
    let Expr::Index(name, at) = &**inner else {
        panic!("expected an index, got {inner:?}");
    };
    assert_eq!(**name, Expr::Name("mem".to_string()));
    assert_eq!(
        at,
        &[Expr::Binary(
            BinOp::Add,
            Box::new(Expr::Name("p".to_string())),
            Box::new(Expr::Int(1))
        )]
    );
}

#[test]
fn an_if_else_binds_the_else_to_the_nearest_if() {
    let stmt = one("if a then if b then x:=1 else x:=2");
    let StmtKind::If(_, then, otherwise) = &stmt.kind else {
        panic!("expected an if, got {:?}", stmt.kind);
    };
    assert!(matches!(then.kind, StmtKind::If(_, _, Some(_))));
    assert!(otherwise.is_none(), "the else belongs to the inner if");
}

#[test]
fn an_empty_statement_is_legal_after_then() {
    let stmt = one("if interaction=3 then ;");
    let StmtKind::If(_, then, _) = &stmt.kind else {
        panic!("expected an if, got {:?}", stmt.kind);
    };
    assert_eq!(then.kind, StmtKind::Empty);
}

#[test]
fn a_while_and_a_repeat_keep_their_bodies() {
    let stmt = one("while j<10 do j:=j+1");
    let StmtKind::While(cond, _) = &stmt.kind else {
        panic!("expected a while, got {:?}", stmt.kind);
    };
    assert!(matches!(cond, Expr::Binary(BinOp::Lt, _, _)));

    let stmt = one("repeat j:=j+1; k:=k-1 until j>=10");
    let StmtKind::Repeat(body, until) = &stmt.kind else {
        panic!("expected a repeat, got {:?}", stmt.kind);
    };
    assert_eq!(body.len(), 2);
    assert!(matches!(until, Expr::Binary(BinOp::Ge, _, _)));
}

#[test]
fn a_for_loop_knows_its_direction() {
    let stmt = one("for k:=1 to 10 do x:=x+k");
    let StmtKind::For { var, down, .. } = &stmt.kind else {
        panic!("expected a for, got {:?}", stmt.kind);
    };
    assert_eq!(var, "k");
    assert!(!down);

    let stmt = one("for k:=10 downto 1 do x:=x-k");
    let StmtKind::For { down, .. } = &stmt.kind else {
        panic!("expected a for, got {:?}", stmt.kind);
    };
    assert!(down);
}

#[test]
fn a_case_keeps_every_arm_and_the_default() {
    let stmt = one("case c of 1,2:begin a end;3:b;others:c end");
    let StmtKind::Case { arms, others, .. } = &stmt.kind else {
        panic!("expected a case, got {:?}", stmt.kind);
    };
    assert_eq!(arms.len(), 2);
    assert_eq!(arms[0].0, vec![Expr::Int(1), Expr::Int(2)]);
    assert!(matches!(arms[0].1.kind, StmtKind::Compound(_)));
    assert_eq!(arms[1].0, vec![Expr::Int(3)]);
    assert!(others.is_some());
}

#[test]
fn a_label_and_a_goto_are_numbers() {
    let stmt = one("10:end");
    let StmtKind::Label(10, inner) = &stmt.kind else {
        panic!("expected a label, got {:?}", stmt.kind);
    };
    assert_eq!(inner.kind, StmtKind::Empty);

    let stmt = one("goto 9999");
    assert_eq!(stmt.kind, StmtKind::Goto(9999));
}

#[test]
fn a_write_parameter_carries_its_width() {
    let stmt = one("writeln(termout,'case ',bad:1)");
    let StmtKind::Call(name, args) = &stmt.kind else {
        panic!("expected a call, got {:?}", stmt.kind);
    };
    assert_eq!(name, "writeln");
    assert_eq!(args.len(), 3);
    assert!(matches!(args[2], Expr::Format(_, _, None)));
}

#[test]
fn a_block_reads_statements_until_end() {
    let stmt = block("begin a:=1;b:=2;end");
    let body = body(&stmt);
    assert_eq!(body.len(), 2);
    assert!(matches!(body[0].kind, StmtKind::Assign(..)));
}

#[test]
fn a_statement_keeps_its_module() {
    let lexed = Lexer::new(b"{7:}x:=1{:7}").lex().expect("lexes");
    let stmt = pascal::statement(&lexed.tokens).expect("parses");
    assert_eq!(stmt.module, 7);
}

// ------------------------------------------------------------ the real file

/// `tangle tex.web` in a scratch directory, or None when it cannot run.
fn texp() -> Option<Vec<u8>> {
    use std::path::Path;
    use std::process::Command;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let web = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../refs/engines/texlive-source/texk/web2c/tex.web");
    if !web.exists() {
        eprintln!("skipping: refs/ is not checked out");
        return None;
    }
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let mut dir = std::env::temp_dir();
    dir.push(format!(
        "web2rust-pascal-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).ok()?;
    let copy = dir.join("tex.web");
    std::fs::copy(&web, &copy).ok()?;
    let status = Command::new("tangle")
        .arg("tex.web")
        .current_dir(&dir)
        .status()
        .ok()?;
    if !status.success() {
        eprintln!("skipping: tangle failed");
        return None;
    }
    let text = std::fs::read(dir.join("tex.p")).ok();
    let _ = std::fs::remove_dir_all(&dir);
    text
}

#[test]
fn every_routine_of_tex_p_parses() {
    let Some(src) = texp() else {
        return;
    };
    let lexed = Lexer::new(&src).lex().expect("tex.p lexes");
    let program = pascal::program(&lexed.tokens).expect("tex.p parses");
    // 280 procedures and 76 functions, the counts docs/06-web2rust.md reports.
    assert_eq!(program.routines.len(), 356);
    // `tangle` writes every routine at the top level: no routine of tex.p
    // declares another, so the nested lists are all empty.
    let nested: usize = program.routines.iter().map(|r| r.nested.len()).sum();
    assert_eq!(nested, 0);
    let statements: usize =
        program.routines.iter().map(count).sum::<usize>() + program.body.count();
    assert!(
        statements > 15_000,
        "only {statements} statements, which is too few"
    );
    assert!(
        program.routines.iter().any(|r| r.name == "initialize"),
        "the main body is the last begin, not a routine"
    );
}

fn count(routine: &web2rust::Routine) -> usize {
    routine.body.as_ref().map_or(0, Stmt::count) + routine.nested.iter().map(count).sum::<usize>()
}
