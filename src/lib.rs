//! web2rust — the Pascal side of the WEB → Rust oracle.
//!
//! `tangle tex.web` writes `tex.p`: dense Pascal that keeps every WEB module
//! number as a `{n:}` comment, and that is the input language here.  Parsing
//! WEB itself would be the hardest part of the tool and is not needed —
//! `tangle` is stable, in every TeX Live, and its output is the *changed*
//! program, so the change files never have to be understood either
//! (`docs/06-web2rust.md`).
//!
//! This crate is the first layer: a lexer that records the module a token
//! came from, and a declaration index over it.  The statement parser and the
//! emitter follow; nothing here translates a statement yet.
//!
//! The point of the module numbers is traceability.  Every declaration this
//! index reports carries the module it starts in, so the Rust the emitter
//! produces can carry `// web <n>` and a reader can go back to the literate
//! source.

pub mod decl;
pub mod lexer;

pub use decl::{Decl, DeclKind};
pub use lexer::{Error, Kind, Lexed, Lexer, ModuleSpan, Sym, Token};
