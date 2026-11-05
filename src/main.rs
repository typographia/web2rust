//! `web2rust` — the WEB to Rust oracle's first layer.
//!
//!     web2rust decls FILE      every procedure and function, with its module
//!     web2rust modules FILE    every WEB module, with its line and size
//!     web2rust stmts FILE      every routine, with its statement count
//!
//! FILE is `tex.p`, as `tangle tex.web` writes it.

use std::process::ExitCode;

use web2rust::{decl, pascal, Lexer, Routine, Stmt};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [command, path] if command == "decls" => run(path, decls),
        [command, path] if command == "modules" => run(path, modules),
        [command, path] if command == "stmts" => run(path, stmts),
        _ => {
            eprintln!("usage: web2rust decls|modules|stmts FILE");
            ExitCode::from(2)
        }
    }
}

fn run(path: &str, show: fn(&[u8]) -> Result<String, String>) -> ExitCode {
    let src = match std::fs::read(path) {
        Ok(src) => src,
        Err(error) => {
            eprintln!("web2rust: {path}: {error}");
            return ExitCode::FAILURE;
        }
    };
    match show(&src) {
        Ok(text) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("web2rust: {path}: {error}");
            ExitCode::FAILURE
        }
    }
}

fn decls(src: &[u8]) -> Result<String, String> {
    let lexed = Lexer::new(src).lex().map_err(|error| error.to_string())?;
    let mut out = String::new();
    for decl in decl::decls(&lexed.tokens, src) {
        out.push_str(&format!(
            "{}\t{}\t{}",
            decl.module,
            decl.kind.keyword(),
            decl.name
        ));
        if let Some(params) = &decl.params {
            out.push_str(&format!("({params})"));
        }
        if decl.forward {
            out.push_str(" forward");
        }
        out.push('\n');
    }
    Ok(out)
}

fn modules(src: &[u8]) -> Result<String, String> {
    let lexed = Lexer::new(src).lex().map_err(|error| error.to_string())?;
    let mut out = String::new();
    for span in &lexed.modules {
        out.push_str(&format!(
            "{}\tline {}\t{} bytes\n",
            span.number,
            span.line,
            span.end.saturating_sub(span.start)
        ));
    }
    Ok(out)
}

/// Every routine, indented by how deeply it is declared, with the module its
/// header is in and how many statements its body has.
fn stmts(src: &[u8]) -> Result<String, String> {
    let lexed = Lexer::new(src).lex().map_err(|error| error.to_string())?;
    let program = pascal::program(&lexed.tokens).map_err(|error| error.to_string())?;
    let mut out = String::new();
    for routine in &program.routines {
        push_routine(routine, 0, &mut out);
    }
    out.push_str(&format!("main\t{}\n", program.body.count()));
    Ok(out)
}

fn push_routine(routine: &Routine, depth: usize, out: &mut String) {
    let count = routine.body.as_ref().map_or(0, Stmt::count);
    out.push_str(&format!(
        "{}{}\t{}\t{}\n",
        "  ".repeat(depth),
        routine.name,
        routine.module,
        count
    ));
    for nested in &routine.nested {
        push_routine(nested, depth + 1, out);
    }
}
