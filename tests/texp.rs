//! The lexer and the declaration index, against the real `tex.p`.
//!
//! `tangle tex.web` writes `tex.p`, so the tests run it when it is on the
//! path and skip when it is not: the reference tree is not always checked
//! out, and the tool is not a dependency of the engine.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use web2rust::{decl, DeclKind, Lexer};

/// `tangle tex.web` in a scratch directory, or None when it cannot run.
fn texp() -> Option<Vec<u8>> {
    let web = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../refs/engines/texlive-source/texk/web2c/tex.web");
    if !web.exists() {
        eprintln!("skipping: refs/ is not checked out");
        return None;
    }
    let dir = scratch();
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

fn scratch() -> PathBuf {
    // The tests run in parallel and each calls `texp`, so the name has to be
    // unique per call and not just per process: two of them sharing a
    // directory means one removes it while the other is still tangling.
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let mut dir = std::env::temp_dir();
    dir.push(format!(
        "web2rust-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    dir
}

#[test]
fn every_module_marker_closes() {
    let Some(src) = texp() else {
        return;
    };
    let lexed = Lexer::new(&src).lex().expect("tex.p lexes");
    // The last module ends at the end of the file, so every span is non-empty.
    assert!(
        lexed.modules.len() > 1000,
        "only {} modules",
        lexed.modules.len()
    );
    assert!(lexed.modules.iter().all(|span| span.end > span.start));
    // A number is not unique: `tangle` inlines the body of a module reference
    // wherever it is used, so `{404:}` appears at every use of module 404
    // (tex.p:1681, 4538, 5126, ...).  What has to hold is that the spans nest
    // or are disjoint -- a marker pair may sit inside another one, never
    // partly overlap it.
    let mut spans: Vec<_> = lexed.modules.iter().collect();
    spans.sort_by_key(|span| (span.start, std::cmp::Reverse(span.end)));
    let mut open: Vec<&web2rust::ModuleSpan> = Vec::new();
    for span in spans {
        while open.last().is_some_and(|top| top.end <= span.start) {
            open.pop();
        }
        if let Some(top) = open.last() {
            assert!(
                span.end <= top.end,
                "module {} at {}..{} leaves module {} at {}..{}",
                span.number,
                span.start,
                span.end,
                top.number,
                top.start,
                top.end
            );
        }
        open.push(span);
    }
}

#[test]
fn the_declarations_are_procedures_and_functions() {
    let Some(src) = texp() else {
        return;
    };
    let lexed = Lexer::new(&src).lex().expect("tex.p lexes");
    let decls = decl::decls(&lexed.tokens, &src);
    let procedures = decls
        .iter()
        .filter(|decl| decl.kind == DeclKind::Procedure)
        .count();
    let functions = decls
        .iter()
        .filter(|decl| decl.kind == DeclKind::Function)
        .count();
    // The counts `docs/06-web2rust.md` reports, taken by this tool.
    assert_eq!(procedures, 280, "procedures");
    assert_eq!(functions, 76, "functions");

    // The one routine WEB calls non-local: it exists, it takes nothing, and
    // it is where the WEB source puts it.
    let jumpout = decls
        .iter()
        .find(|decl| decl.name == "jumpout")
        .expect("jumpout");
    assert_eq!(jumpout.kind, DeclKind::Procedure);
    assert_eq!(jumpout.module, 81);
    assert_eq!(jumpout.params, None);
    assert!(!jumpout.forward);

    // A forward declaration has no body here, and one with parameters keeps
    // them as written.
    let scanint = decls
        .iter()
        .find(|decl| decl.name == "scanint")
        .expect("scanint");
    assert!(scanint.forward);
    let println = decls
        .iter()
        .find(|decl| decl.name == "println")
        .expect("println");
    assert_eq!(println.params, None);
    let printint = decls
        .iter()
        .find(|decl| decl.name == "printint")
        .expect("printint");
    assert_eq!(printint.params.as_deref(), Some("n:integer"));
    let rounddecimals = decls
        .iter()
        .find(|decl| decl.name == "rounddecimals")
        .expect("rounddecimals");
    assert_eq!(rounddecimals.kind, DeclKind::Function);
    assert_eq!(rounddecimals.params.as_deref(), Some("k:smallnumber"));
}

#[test]
fn a_module_marker_can_nest() {
    // `{4:}{9:}...{:9}` is how `tangle` puts the program header inside module
    // 9; the token after the inner marker belongs to the inner module.
    let src = b"{4:}{9:}program TEX;{:9}var x:integer;{:4}";
    let lexed = Lexer::new(src).lex().expect("lexes");
    assert_eq!(
        lexed
            .modules
            .iter()
            .map(|span| span.number)
            .collect::<Vec<_>>(),
        [4, 9]
    );
    assert_eq!(lexed.tokens[0].module, 9);
    assert_eq!(lexed.tokens[0].ident(), Some("program"));
}

#[test]
fn a_doubled_quote_is_one_quote() {
    let src = b"x:='it''s';";
    let lexed = Lexer::new(src).lex().expect("lexes");
    let string = lexed
        .tokens
        .iter()
        .find(|token| matches!(token.kind, web2rust::Kind::Str(_)))
        .expect("a string");
    assert_eq!(string.kind, web2rust::Kind::Str(b"it's".to_vec()));
}
