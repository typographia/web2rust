//! The Pascal lexer, with the WEB module a token came from.
//!
//! `tangle` writes Pascal that is already lowercased and already free of
//! prose: the only comments are the module markers `{n:}` and `{:n}`, plus a
//! few compiler directives (`{$C-,A+,D-}`), and the only strings are
//! single-quoted with `''` for a quote.  That makes the lexer small, and it
//! makes the module numbers cheap to keep: a stack of open markers, and every
//! token records the top of the stack.

/// One punctuation token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sym {
    /// `;`
    Semi,
    /// `,`
    Comma,
    /// `:`
    Colon,
    /// `:=`
    Assign,
    /// `.`
    Dot,
    /// `..`
    DotDot,
    /// `(`
    LParen,
    /// `)`
    RParen,
    /// `[`
    LBracket,
    /// `]`
    RBracket,
    /// `^`
    Caret,
    /// `+`
    Plus,
    /// `-`
    Minus,
    /// `*`
    Star,
    /// `/`
    Slash,
    /// `=`
    Eq,
    /// `<>`
    Ne,
    /// `<`
    Lt,
    /// `>`
    Gt,
    /// `<=`
    Le,
    /// `>=`
    Ge,
}

impl Sym {
    /// The characters it was written with.
    #[must_use]
    pub fn text(self) -> &'static str {
        match self {
            Sym::Semi => ";",
            Sym::Comma => ",",
            Sym::Colon => ":",
            Sym::Assign => ":=",
            Sym::Dot => ".",
            Sym::DotDot => "..",
            Sym::LParen => "(",
            Sym::RParen => ")",
            Sym::LBracket => "[",
            Sym::RBracket => "]",
            Sym::Caret => "^",
            Sym::Plus => "+",
            Sym::Minus => "-",
            Sym::Star => "*",
            Sym::Slash => "/",
            Sym::Eq => "=",
            Sym::Ne => "<>",
            Sym::Lt => "<",
            Sym::Gt => ">",
            Sym::Le => "<=",
            Sym::Ge => ">=",
        }
    }
}

/// What a token is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A name.  `tangle` lowercases the program's own, so the only capitals
    /// left are in names WEB spells that way (`TEX`, `ASCIIcode`).
    Ident(String),
    /// A decimal literal.  Values up to 2^31 appear, and a negative one is a
    /// minus sign followed by its magnitude.
    Int(i64),
    /// A real literal, kept as written: `0.0`, `3.141592653`.  Pascal reals
    /// are only used for the glue ratio, and the text is enough for the
    /// emitter to choose `f64` for them.
    Real(String),
    /// A string, with `''` already folded to a single quote.
    Str(Vec<u8>),
    /// Punctuation.
    Sym(Sym),
}

/// One token, with where it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    /// What it is.
    pub kind: Kind,
    /// The innermost open module marker, or zero before the first one.
    pub module: u32,
    /// The line it starts on, counting from one.
    pub line: u32,
    /// The byte it starts at.
    pub start: usize,
    /// The byte after it.
    pub end: usize,
}

impl Token {
    /// The name, when the token is one.
    #[must_use]
    pub fn ident(&self) -> Option<&str> {
        match &self.kind {
            Kind::Ident(name) => Some(name),
            _ => None,
        }
    }

    /// Whether the token is this punctuation.
    #[must_use]
    pub fn is(&self, sym: Sym) -> bool {
        self.kind == Kind::Sym(sym)
    }

    /// Whether the token is this keyword.
    #[must_use]
    pub fn is_ident(&self, name: &str) -> bool {
        self.ident() == Some(name)
    }
}

/// Where a WEB module's text sits in the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleSpan {
    /// The module number.
    pub number: u32,
    /// The line the marker is on.
    pub line: u32,
    /// The byte of the opening brace.
    pub start: usize,
    /// The byte after the closing brace, or the end of the file.
    pub end: usize,
}

/// A lexing error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    /// The line it was found on.
    pub line: u32,
    /// What went wrong.
    pub message: &'static str,
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for Error {}

/// What a whole file lexes to.
pub struct Lexed {
    /// Every token, in order.
    pub tokens: Vec<Token>,
    /// The module markers, in the order they opened.
    pub modules: Vec<ModuleSpan>,
}

/// The lexer.
pub struct Lexer<'a> {
    src: &'a [u8],
    at: usize,
    line: u32,
    open: Vec<u32>,
    modules: Vec<ModuleSpan>,
}

impl<'a> Lexer<'a> {
    /// A lexer over a whole `tex.p`.
    #[must_use]
    pub fn new(src: &'a [u8]) -> Self {
        Lexer {
            src,
            at: 0,
            line: 1,
            open: Vec::new(),
            modules: Vec::new(),
        }
    }

    /// Every token and every module marker.
    ///
    /// # Errors
    ///
    /// An unterminated string or comment, or a character Pascal does not use.
    pub fn lex(mut self) -> Result<Lexed, Error> {
        let mut out = Vec::new();
        while let Some(byte) = self.peek() {
            match byte {
                b' ' | b'\t' | b'\r' => self.at += 1,
                b'\n' => {
                    self.at += 1;
                    self.line += 1;
                }
                b'{' => self.comment()?,
                b'\'' => out.push(self.string()?),
                b'0'..=b'9' => out.push(self.number()),
                b'a'..=b'z' | b'A'..=b'Z' | b'_' => out.push(self.ident()),
                _ => out.push(self.sym()?),
            }
        }
        // A module that never closes ends with the file.
        let end = self.src.len();
        for span in &mut self.modules {
            if span.end == 0 {
                span.end = end;
            }
        }
        Ok(Lexed {
            tokens: out,
            modules: self.modules,
        })
    }

    fn peek(&self) -> Option<u8> {
        self.src.get(self.at).copied()
    }

    fn module(&self) -> u32 {
        self.open.last().copied().unwrap_or(0)
    }

    /// A brace comment: a module marker, or a compiler directive to skip.
    fn comment(&mut self) -> Result<(), Error> {
        let line = self.line;
        let start = self.at;
        let mut at = self.at + 1;
        let close = self.src[at..].iter().position(|&b| b == b'}');
        let close = close.ok_or(Error {
            line,
            message: "the comment never closes",
        })? + at;
        let body = &self.src[at..close];
        at = close + 1;
        // A comment may span lines -- WEB writes prose in them -- and the
        // line count has to include those newlines, or every token after it
        // is reported on the wrong line.
        self.line += self.src[self.at..at]
            .iter()
            .filter(|&&byte| byte == b'\n')
            .count() as u32;
        self.at = at;
        // `{:n}` closes the innermost marker; `{n:}` opens one.  Anything
        // else is a compiler directive (`{$C-,A+,D-}`) and is skipped.
        if body.first() == Some(&b':') {
            let number = digits(&body[1..], line)?;
            self.open.pop();
            if let Some(span) = self.modules.iter_mut().rev().find(|s| s.number == number) {
                span.end = at;
            }
        } else if body.last() == Some(&b':') && body.first().is_some_and(u8::is_ascii_digit) {
            let number = digits(&body[..body.len() - 1], line)?;
            self.open.push(number);
            self.modules.push(ModuleSpan {
                number,
                line,
                start,
                end: 0,
            });
        }
        Ok(())
    }

    fn string(&mut self) -> Result<Token, Error> {
        let line = self.line;
        let start = self.at;
        let mut bytes = Vec::new();
        let mut at = self.at + 1;
        loop {
            let Some(&byte) = self.src.get(at) else {
                return Err(Error {
                    line,
                    message: "the string never closes",
                });
            };
            at += 1;
            if byte != b'\'' {
                if byte == b'\n' {
                    self.line += 1;
                }
                bytes.push(byte);
                continue;
            }
            // A doubled quote is one quote inside the string.
            if self.src.get(at) == Some(&b'\'') {
                bytes.push(b'\'');
                at += 1;
                continue;
            }
            break;
        }
        self.at = at;
        Ok(Token {
            kind: Kind::Str(bytes),
            module: self.module(),
            line,
            start,
            end: at,
        })
    }

    fn number(&mut self) -> Token {
        let start = self.at;
        let mut at = self.at;
        while self.src.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        // A real literal: `0.0`, `3.141592653`.  A `.` that is not followed by
        // a digit is the range operator of `1..2` or a field selector.
        if self.src.get(at) == Some(&b'.') && self.src.get(at + 1).is_some_and(u8::is_ascii_digit) {
            at += 1;
            while self.src.get(at).is_some_and(u8::is_ascii_digit) {
                at += 1;
            }
            let text = String::from_utf8_lossy(&self.src[start..at]).into_owned();
            self.at = at;
            return Token {
                kind: Kind::Real(text),
                module: self.module(),
                line: self.line,
                start,
                end: at,
            };
        }
        let text = core::str::from_utf8(&self.src[start..at]).unwrap_or("0");
        self.at = at;
        Token {
            kind: Kind::Int(text.parse().unwrap_or(0)),
            module: self.module(),
            line: self.line,
            start,
            end: at,
        }
    }

    fn ident(&mut self) -> Token {
        let start = self.at;
        let mut at = self.at;
        while self
            .src
            .get(at)
            .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
        {
            at += 1;
        }
        let text = String::from_utf8_lossy(&self.src[start..at]).into_owned();
        self.at = at;
        Token {
            kind: Kind::Ident(text),
            module: self.module(),
            line: self.line,
            start,
            end: at,
        }
    }

    fn sym(&mut self) -> Result<Token, Error> {
        let line = self.line;
        let start = self.at;
        let rest = &self.src[self.at..];
        let (sym, len) = match rest {
            [b':', b'=', ..] => (Sym::Assign, 2),
            [b'.', b'.', ..] => (Sym::DotDot, 2),
            [b'<', b'>', ..] => (Sym::Ne, 2),
            [b'<', b'=', ..] => (Sym::Le, 2),
            [b'>', b'=', ..] => (Sym::Ge, 2),
            [b';', ..] => (Sym::Semi, 1),
            [b',', ..] => (Sym::Comma, 1),
            [b':', ..] => (Sym::Colon, 1),
            [b'.', ..] => (Sym::Dot, 1),
            [b'(', ..] => (Sym::LParen, 1),
            [b')', ..] => (Sym::RParen, 1),
            [b'[', ..] => (Sym::LBracket, 1),
            [b']', ..] => (Sym::RBracket, 1),
            [b'^', ..] => (Sym::Caret, 1),
            [b'+', ..] => (Sym::Plus, 1),
            [b'-', ..] => (Sym::Minus, 1),
            [b'*', ..] => (Sym::Star, 1),
            [b'/', ..] => (Sym::Slash, 1),
            [b'=', ..] => (Sym::Eq, 1),
            [b'<', ..] => (Sym::Lt, 1),
            [b'>', ..] => (Sym::Gt, 1),
            _ => {
                return Err(Error {
                    line,
                    message: "a character Pascal does not use",
                })
            }
        };
        self.at += len;
        Ok(Token {
            kind: Kind::Sym(sym),
            module: self.module(),
            line,
            start,
            end: self.at,
        })
    }
}

fn digits(bytes: &[u8], line: u32) -> Result<u32, Error> {
    let mut value: u32 = 0;
    for &byte in bytes {
        let Some(digit) = byte.checked_sub(b'0').filter(|d| *d < 10) else {
            return Err(Error {
                line,
                message: "a module marker is not a number",
            });
        };
        value = value.saturating_mul(10).saturating_add(u32::from(digit));
    }
    Ok(value)
}
