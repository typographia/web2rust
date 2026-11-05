//! The declaration index: every procedure and function `tex.p` declares.
//!
//! This is the inventory the translator needs before it can emit anything:
//! which routines exist, where each one starts in the WEB source, whether it
//! is a `forward` declaration, and what its parameters are.  The index is
//! flat: `tangle` writes `tex.p` with every routine declared at the top
//! level, so the 356 headers are the whole list.  The scan does not care
//! where a header sits, so a nested one would be indexed as well.

use crate::lexer::{Sym, Token};

/// Which of the two a declaration is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeclKind {
    /// `procedure`.
    Procedure,
    /// `function`.
    Function,
}

impl DeclKind {
    /// The keyword it was written with.
    #[must_use]
    pub fn keyword(self) -> &'static str {
        match self {
            DeclKind::Procedure => "procedure",
            DeclKind::Function => "function",
        }
    }
}

/// One routine `tex.p` declares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decl {
    /// Procedure or function.
    pub kind: DeclKind,
    /// The name, as `tangle` spells it.
    pub name: String,
    /// The WEB module it starts in, which the emitter turns into `// web n`.
    pub module: u32,
    /// The line of `tex.p` it starts on.
    pub line: u32,
    /// The parameter list, exactly as written, when there is one.
    pub params: Option<String>,
    /// Whether the header is followed by `forward;`, so the body is elsewhere.
    pub forward: bool,
}

/// Every declaration in the token stream, in source order.
#[must_use]
pub fn decls(tokens: &[Token], src: &[u8]) -> Vec<Decl> {
    let mut out = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        let kind = match token.ident() {
            Some("procedure") => DeclKind::Procedure,
            Some("function") => DeclKind::Function,
            _ => continue,
        };
        let Some(name) = tokens.get(i + 1).and_then(Token::ident) else {
            continue;
        };
        let mut at = i + 2;
        let mut params = None;
        if tokens.get(at).is_some_and(|token| token.is(Sym::LParen)) {
            let open = at;
            let mut depth = 0usize;
            while let Some(token) = tokens.get(at) {
                if token.is(Sym::LParen) {
                    depth += 1;
                } else if token.is(Sym::RParen) {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                at += 1;
            }
            let close = at.min(tokens.len() - 1);
            let start = tokens[open].end;
            let end = tokens[close].start.max(start);
            params = Some(squeeze(&String::from_utf8_lossy(&src[start..end])));
            at = close + 1;
        }
        // The header ends at the first `;` outside brackets, which is after
        // the result type of a function.
        let mut depth = 0i32;
        while let Some(token) = tokens.get(at) {
            if token.is(Sym::LParen) || token.is(Sym::LBracket) {
                depth += 1;
            } else if token.is(Sym::RParen) || token.is(Sym::RBracket) {
                depth -= 1;
            } else if depth <= 0 && token.is(Sym::Semi) {
                break;
            }
            at += 1;
        }
        out.push(Decl {
            kind,
            name: name.to_string(),
            module: token.module,
            line: token.line,
            params,
            forward: tokens
                .get(at + 1)
                .is_some_and(|token| token.is_ident("forward")),
        });
    }
    out
}

/// Runs of whitespace become one space, so a parameter list fits on a line.
fn squeeze(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            space = true;
        } else {
            if space && !out.is_empty() {
                out.push(' ');
            }
            space = false;
            out.push(ch);
        }
    }
    out
}
