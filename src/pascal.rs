//! The Pascal statement parser: `tex.p` as a tree.
//!
//! `tangle` emits the subset of Pascal that WEB's `@<...@>` notation can
//! produce: no `with` of several records, no procedural parameters, no
//! variant records in statements.  What is left is small enough that a
//! recursive-descent parser fits in one file, and having the tree is what
//! lets the emitter lower control flow without re-reading the text.
//!
//! Every statement keeps the WEB module it came from, so the Rust the emitter
//! writes can carry `// web <n>` and a reader can go back to the literate
//! source (docs/06-web2rust.md).
//!
//! Two Pascal details are worth naming here because they are easy to get
//! wrong and they decide the shape of the tree:
//!
//! * `case ... of ... end` also ends with `end`, so `end` cannot be treated
//!   as the end of a `begin` without knowing which construct is open.  The
//!   parser handles it by parsing `case` in one piece.
//! * a statement may be empty: `if a then ;` and the `others:;` arm of a case
//!   are both legal, and the empty statement consumes nothing.

use crate::lexer::{Kind, Sym, Token};

/// A parse error, with the line of the token that stopped the parser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    /// The line of `tex.p`.
    pub line: u32,
    /// What was expected.
    pub message: String,
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

/// A prefix operator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    /// `not`.
    Not,
    /// A leading `-`.
    Neg,
}

/// An infix operator, in the four Pascal precedence levels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    /// `+`
    Add,
    /// `-`
    Sub,
    /// `or`
    Or,
    /// `*`
    Mul,
    /// `/`, the real division
    Div,
    /// `div`, the integer division
    DivInt,
    /// `mod`
    Mod,
    /// `and`
    And,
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
    /// `in`
    In,
}

/// An expression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expr {
    /// A decimal literal.
    Int(i64),
    /// A string literal, with `''` already folded.
    Str(Vec<u8>),
    /// A real literal, as written.
    Real(String),
    /// A name: a variable, a constant, or a call with no arguments.
    Name(String),
    /// `x.f`
    Field(Box<Expr>, String),
    /// `x[i, j]`
    Index(Box<Expr>, Vec<Expr>),
    /// `x^`
    Deref(Box<Expr>),
    /// `f(x, y)`
    Call(String, Vec<Expr>),
    /// `not x`, `-x`
    Unary(UnOp, Box<Expr>),
    /// `e : width` or `e : width : decimals`, the field format of a `write`
    /// parameter (tex.p uses `bad:1` and `s:1`).
    Format(Box<Expr>, Box<Expr>, Option<Box<Expr>>),
    /// `a op b`
    Binary(BinOp, Box<Expr>, Box<Expr>),
}

/// What a statement is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StmtKind {
    /// The empty statement: `;`, `then ;`, `others:;`.
    Empty,
    /// `x := e`
    Assign(Expr, Expr),
    /// `f(x)` or `f`, a procedure call.
    Call(String, Vec<Expr>),
    /// `begin ... end`
    Compound(Vec<Stmt>),
    /// `if c then s` or `if c then s else s`
    If(Expr, Box<Stmt>, Option<Box<Stmt>>),
    /// `while c do s`
    While(Expr, Box<Stmt>),
    /// `repeat s; ... until c`
    Repeat(Vec<Stmt>, Expr),
    /// `for v := a to b do s`, or `downto`
    For {
        /// The loop variable.
        var: String,
        /// The first value.
        from: Expr,
        /// The last value.
        to: Expr,
        /// Whether the loop counts down.
        down: bool,
        /// The body.
        body: Box<Stmt>,
    },
    /// `case e of c: s; ... end`
    Case {
        /// The expression the arms select on.
        selector: Expr,
        /// The arms, each with the constants that reach it.
        arms: Vec<(Vec<Expr>, Stmt)>,
        /// The `others` arm, which is the default.
        others: Option<Box<Stmt>>,
    },
    /// `with r do s`
    With(Expr, Box<Stmt>),
    /// `goto n`
    Goto(u32),
    /// `n: s`, a statement label.
    Label(u32, Box<Stmt>),
}

/// A statement and the WEB module it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stmt {
    /// The module, for the `// web <n>` comment the emitter writes.
    pub module: u32,
    /// What it is.
    pub kind: StmtKind,
}

impl Stmt {
    /// Every statement in the tree, the compound and the arms included.
    #[must_use]
    pub fn count(&self) -> usize {
        let mut n = 0;
        self.walk(&mut n);
        n
    }

    fn walk(&self, n: &mut usize) {
        *n += 1;
        match &self.kind {
            StmtKind::Empty | StmtKind::Assign(..) | StmtKind::Call(..) | StmtKind::Goto(_) => {}
            StmtKind::Compound(body) | StmtKind::Repeat(body, _) => {
                for stmt in body {
                    stmt.walk(n);
                }
            }
            StmtKind::If(_, then, otherwise) => {
                then.walk(n);
                if let Some(otherwise) = otherwise {
                    otherwise.walk(n);
                }
            }
            StmtKind::While(_, body) | StmtKind::For { body, .. } | StmtKind::With(_, body) => {
                body.walk(n);
            }
            StmtKind::Case { arms, others, .. } => {
                for (_, stmt) in arms {
                    stmt.walk(n);
                }
                if let Some(others) = others {
                    others.walk(n);
                }
            }
            StmtKind::Label(_, stmt) => stmt.walk(n),
        }
    }
}

/// One routine, with the routines it declares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Routine {
    /// The name, as `tangle` spells it.
    pub name: String,
    /// The WEB module the header is in.
    pub module: u32,
    /// Whether the header is followed by `forward;`, so the body is elsewhere.
    pub forward: bool,
    /// The body, absent for a `forward`.
    pub body: Option<Stmt>,
    /// The routines declared inside this one.
    pub nested: Vec<Routine>,
}

/// The whole program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    /// Every routine the program declares, outermost first.
    pub routines: Vec<Routine>,
    /// The body after the last declaration.
    pub body: Stmt,
}

/// Parse `tex.p`, or any program `tangle` writes.
pub fn program(tokens: &[Token]) -> Result<Program, Error> {
    Parser { tokens, at: 0 }.program()
}

/// Parse one `begin ... end` block, for tests and for callers that already
/// know where a body starts.
pub fn block(tokens: &[Token]) -> Result<Stmt, Error> {
    Parser { tokens, at: 0 }.compound()
}

/// Parse one statement.
pub fn statement(tokens: &[Token]) -> Result<Stmt, Error> {
    Parser { tokens, at: 0 }.statement()
}

struct Parser<'a> {
    tokens: &'a [Token],
    at: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&'a Token> {
        self.tokens.get(self.at)
    }

    fn peek_at(&self, n: usize) -> Option<&'a Token> {
        self.tokens.get(self.at + n)
    }

    fn bump(&mut self) -> Option<&'a Token> {
        let token = self.tokens.get(self.at);
        self.at += 1;
        token
    }

    /// The module of the token the parser is looking at, or of the last one
    /// when the input has run out.
    fn module(&self) -> u32 {
        match self.peek() {
            Some(token) => token.module,
            None => self.tokens.last().map_or(0, |token| token.module),
        }
    }

    fn line(&self) -> u32 {
        match self.peek() {
            Some(token) => token.line,
            None => self.tokens.last().map_or(0, |token| token.line),
        }
    }

    fn error(&self, message: impl Into<String>) -> Error {
        Error {
            line: self.line(),
            message: message.into(),
        }
    }

    fn ident(&self) -> Option<&'a str> {
        self.peek().and_then(Token::ident)
    }

    fn sym(&self, sym: Sym) -> bool {
        self.peek().is_some_and(|token| token.is(sym))
    }

    fn eat_sym(&mut self, sym: Sym) -> bool {
        if self.sym(sym) {
            self.at += 1;
            return true;
        }
        false
    }

    fn expect_sym(&mut self, sym: Sym) -> Result<(), Error> {
        if self.eat_sym(sym) {
            return Ok(());
        }
        Err(self.error(format!("expected '{}'", sym.text())))
    }

    fn eat_ident(&mut self, name: &str) -> bool {
        if self.ident() == Some(name) {
            self.at += 1;
            return true;
        }
        false
    }

    fn expect_ident(&mut self, name: &str) -> Result<(), Error> {
        if self.eat_ident(name) {
            return Ok(());
        }
        Err(self.error(format!("expected '{name}'")))
    }

    fn expect_name(&mut self) -> Result<String, Error> {
        match self.ident() {
            Some(name) => {
                let name = name.to_string();
                self.at += 1;
                Ok(name)
            }
            None => Err(self.error("expected a name")),
        }
    }

    // -------------------------------------------------------- the program

    fn program(&mut self) -> Result<Program, Error> {
        self.expect_ident("program")?;
        self.expect_name()?;
        self.expect_sym(Sym::Semi)?;
        let mut routines = Vec::new();
        loop {
            match self.ident() {
                Some("label" | "const" | "type" | "var") => self.skip_section()?,
                Some("procedure" | "function") => routines.push(self.routine()?),
                Some("begin") => break,
                _ => return Err(self.error("expected a declaration or 'begin'")),
            }
        }
        let body = self.compound()?;
        self.expect_sym(Sym::Dot)?;
        Ok(Program { routines, body })
    }

    /// Skip a `label`, `const`, `type` or `var` section.
    ///
    /// The section ends at the next one, or at the first `begin`.  The scan
    /// has to know about `record ... end`, because a record's fields end with
    /// `;` at the section's own level.
    fn skip_section(&mut self) -> Result<(), Error> {
        self.bump();
        let mut parens = 0i32;
        let mut records = 0i32;
        let mut after_semi = true;
        while let Some(token) = self.peek() {
            if let Some(name) = token.ident() {
                match name {
                    "record" => records += 1,
                    "end" if records > 0 => records -= 1,
                    "label" | "const" | "type" | "var" | "procedure" | "function" | "begin"
                        if records == 0 && parens == 0 && after_semi =>
                    {
                        return Ok(());
                    }
                    _ => {}
                }
            }
            match token.kind {
                Kind::Sym(Sym::LParen | Sym::LBracket) => parens += 1,
                Kind::Sym(Sym::RParen | Sym::RBracket) => parens -= 1,
                _ => {}
            }
            after_semi = token.is(Sym::Semi) && parens == 0 && records == 0;
            self.at += 1;
        }
        Err(self.error("the declaration section never ends"))
    }

    fn routine(&mut self) -> Result<Routine, Error> {
        let module = self.module();
        if !self.eat_ident("procedure") {
            self.expect_ident("function")?;
        }
        let name = self.expect_name()?;
        if self.sym(Sym::LParen) {
            self.skip_balanced(Sym::LParen, Sym::RParen)?;
        }
        // A function's result type: `function f(x: t): boolean;`.
        if self.eat_sym(Sym::Colon) {
            self.expect_name()?;
        }
        self.expect_sym(Sym::Semi)?;
        if self.eat_ident("forward") {
            self.expect_sym(Sym::Semi)?;
            return Ok(Routine {
                name,
                module,
                forward: true,
                body: None,
                nested: Vec::new(),
            });
        }
        let mut nested = Vec::new();
        loop {
            match self.ident() {
                Some("label" | "const" | "type" | "var") => self.skip_section()?,
                Some("procedure" | "function") => nested.push(self.routine()?),
                Some("begin") => break,
                _ => return Err(self.error("expected a declaration or 'begin'")),
            }
        }
        let body = self.compound()?;
        self.expect_sym(Sym::Semi)?;
        Ok(Routine {
            name,
            module,
            forward: false,
            body: Some(body),
            nested,
        })
    }

    fn skip_balanced(&mut self, open: Sym, close: Sym) -> Result<(), Error> {
        let mut depth = 0i32;
        loop {
            if self.eat_sym(open) {
                depth += 1;
                continue;
            }
            if self.eat_sym(close) {
                depth -= 1;
                if depth == 0 {
                    return Ok(());
                }
                continue;
            }
            if self.bump().is_none() {
                return Err(self.error("the parentheses never close"));
            }
        }
    }

    // ------------------------------------------------------- statements

    fn compound(&mut self) -> Result<Stmt, Error> {
        let module = self.module();
        self.expect_ident("begin")?;
        let mut body = Vec::new();
        loop {
            if self.eat_ident("end") {
                break;
            }
            if self.eat_sym(Sym::Semi) {
                continue;
            }
            body.push(self.statement()?);
            if self.eat_sym(Sym::Semi) || self.ident() == Some("end") {
                continue;
            }
            return Err(self.error("expected ';' or 'end'"));
        }
        Ok(Stmt {
            module,
            kind: StmtKind::Compound(body),
        })
    }

    fn statement(&mut self) -> Result<Stmt, Error> {
        let module = self.module();
        let kind = match self.ident() {
            Some("begin") => return self.compound(),
            Some("if") => {
                self.bump();
                let cond = self.expression()?;
                self.expect_ident("then")?;
                let then = Box::new(self.statement()?);
                let otherwise = if self.eat_ident("else") {
                    Some(Box::new(self.statement()?))
                } else {
                    None
                };
                StmtKind::If(cond, then, otherwise)
            }
            Some("while") => {
                self.bump();
                let cond = self.expression()?;
                self.expect_ident("do")?;
                StmtKind::While(cond, Box::new(self.statement()?))
            }
            Some("repeat") => {
                self.bump();
                let mut body = Vec::new();
                while !self.eat_ident("until") {
                    if self.eat_sym(Sym::Semi) {
                        continue;
                    }
                    body.push(self.statement()?);
                    if self.eat_sym(Sym::Semi) || self.ident() == Some("until") {
                        continue;
                    }
                    return Err(self.error("expected ';' or 'until'"));
                }
                StmtKind::Repeat(body, self.expression()?)
            }
            Some("for") => {
                self.bump();
                let var = self.expect_name()?;
                self.expect_sym(Sym::Assign)?;
                let from = self.expression()?;
                let down = if self.eat_ident("downto") {
                    true
                } else {
                    self.expect_ident("to")?;
                    false
                };
                let to = self.expression()?;
                self.expect_ident("do")?;
                StmtKind::For {
                    var,
                    from,
                    to,
                    down,
                    body: Box::new(self.statement()?),
                }
            }
            Some("case") => self.case()?,
            Some("with") => {
                self.bump();
                let record = self.expression()?;
                self.expect_ident("do")?;
                StmtKind::With(record, Box::new(self.statement()?))
            }
            Some("goto") => {
                self.bump();
                StmtKind::Goto(self.number()?)
            }
            // An empty statement: `then ;`, `others:;`, `begin ;`.
            Some("end" | "until" | "else") => {
                return Ok(Stmt {
                    module,
                    kind: StmtKind::Empty,
                })
            }
            _ if self.sym(Sym::Semi) => {
                return Ok(Stmt {
                    module,
                    kind: StmtKind::Empty,
                })
            }
            // A statement label: `10: s`.
            _ if self.label() => {
                let number = self.number()?;
                self.expect_sym(Sym::Colon)?;
                StmtKind::Label(number, Box::new(self.statement()?))
            }
            _ => {
                let target = self.designator()?;
                if self.eat_sym(Sym::Assign) {
                    let value = self.expression()?;
                    StmtKind::Assign(target, value)
                } else {
                    match target {
                        Expr::Name(name) => StmtKind::Call(name, Vec::new()),
                        Expr::Call(name, args) => StmtKind::Call(name, args),
                        _ => return Err(self.error("expected ':='")),
                    }
                }
            }
        };
        Ok(Stmt { module, kind })
    }

    /// Whether the parser is at `number :`, which starts a statement label.
    fn label(&self) -> bool {
        matches!(self.peek().map(|token| &token.kind), Some(Kind::Int(_)))
            && self.peek_at(1).is_some_and(|token| token.is(Sym::Colon))
    }

    fn number(&mut self) -> Result<u32, Error> {
        match self.peek().map(|token| &token.kind) {
            Some(Kind::Int(n)) => {
                self.at += 1;
                u32::try_from(*n).map_err(|_| self.error("a label is not a byte count"))
            }
            _ => Err(self.error("expected a number")),
        }
    }

    fn case(&mut self) -> Result<StmtKind, Error> {
        self.expect_ident("case")?;
        let selector = self.expression()?;
        self.expect_ident("of")?;
        let mut arms = Vec::new();
        let mut others = None;
        loop {
            if self.eat_ident("end") {
                break;
            }
            if self.eat_ident("others") {
                self.expect_sym(Sym::Colon)?;
                others = Some(Box::new(self.statement()?));
            } else {
                let mut labels = Vec::new();
                loop {
                    labels.push(self.constant()?);
                    if !self.eat_sym(Sym::Comma) {
                        break;
                    }
                }
                self.expect_sym(Sym::Colon)?;
                arms.push((labels, self.statement()?));
            }
            if !self.eat_sym(Sym::Semi) && self.ident() != Some("end") {
                return Err(self.error("expected ';' or 'end'"));
            }
        }
        Ok(StmtKind::Case {
            selector,
            arms,
            others,
        })
    }

    /// A case label: a constant, not an expression.
    fn constant(&mut self) -> Result<Expr, Error> {
        match self.peek().map(|token| &token.kind) {
            Some(Kind::Int(n)) => {
                self.at += 1;
                Ok(Expr::Int(*n))
            }
            Some(Kind::Str(s)) => {
                self.at += 1;
                Ok(Expr::Str(s.clone()))
            }
            Some(Kind::Real(text)) => {
                self.at += 1;
                Ok(Expr::Real(text.clone()))
            }
            Some(Kind::Ident(name)) => {
                self.at += 1;
                Ok(Expr::Name(name.clone()))
            }
            _ => Err(self.error("expected a case label")),
        }
    }

    // ------------------------------------------------------ expressions

    fn expression(&mut self) -> Result<Expr, Error> {
        let mut left = self.simple()?;
        while let Some(op) = self.relation() {
            self.bump();
            let right = self.simple()?;
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn relation(&self) -> Option<BinOp> {
        match self.peek()?.kind {
            Kind::Sym(Sym::Eq) => Some(BinOp::Eq),
            Kind::Sym(Sym::Ne) => Some(BinOp::Ne),
            Kind::Sym(Sym::Lt) => Some(BinOp::Lt),
            Kind::Sym(Sym::Gt) => Some(BinOp::Gt),
            Kind::Sym(Sym::Le) => Some(BinOp::Le),
            Kind::Sym(Sym::Ge) => Some(BinOp::Ge),
            Kind::Ident(ref name) if name == "in" => Some(BinOp::In),
            _ => None,
        }
    }

    fn simple(&mut self) -> Result<Expr, Error> {
        let mut left = if self.eat_sym(Sym::Plus) {
            self.term()?
        } else if self.eat_sym(Sym::Minus) {
            Expr::Unary(UnOp::Neg, Box::new(self.term()?))
        } else {
            self.term()?
        };
        loop {
            let op = if self.eat_sym(Sym::Plus) {
                BinOp::Add
            } else if self.eat_sym(Sym::Minus) {
                BinOp::Sub
            } else if self.eat_ident("or") {
                BinOp::Or
            } else {
                break;
            };
            let right = self.term()?;
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn term(&mut self) -> Result<Expr, Error> {
        let mut left = self.factor()?;
        loop {
            let op = if self.eat_sym(Sym::Star) {
                BinOp::Mul
            } else if self.eat_sym(Sym::Slash) {
                BinOp::Div
            } else if self.eat_ident("div") {
                BinOp::DivInt
            } else if self.eat_ident("mod") {
                BinOp::Mod
            } else if self.eat_ident("and") {
                BinOp::And
            } else {
                break;
            };
            let right = self.factor()?;
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn factor(&mut self) -> Result<Expr, Error> {
        if self.eat_ident("not") {
            return Ok(Expr::Unary(UnOp::Not, Box::new(self.factor()?)));
        }
        if self.eat_sym(Sym::Minus) {
            return Ok(Expr::Unary(UnOp::Neg, Box::new(self.factor()?)));
        }
        if self.eat_sym(Sym::LParen) {
            let inner = self.expression()?;
            self.expect_sym(Sym::RParen)?;
            return Ok(inner);
        }
        match self.peek().map(|token| &token.kind) {
            Some(Kind::Int(n)) => {
                self.at += 1;
                Ok(Expr::Int(*n))
            }
            Some(Kind::Str(s)) => {
                self.at += 1;
                Ok(Expr::Str(s.clone()))
            }
            Some(Kind::Real(text)) => {
                self.at += 1;
                Ok(Expr::Real(text.clone()))
            }
            Some(Kind::Ident(_)) => self.designator(),
            _ => Err(self.error("expected an expression")),
        }
    }

    /// One argument of a call: an expression, and for `write` the optional
    /// `: width : decimals` that follows it.
    fn argument(&mut self) -> Result<Expr, Error> {
        let value = self.expression()?;
        if !self.eat_sym(Sym::Colon) {
            return Ok(value);
        }
        let width = self.expression()?;
        let decimals = if self.eat_sym(Sym::Colon) {
            Some(Box::new(self.expression()?))
        } else {
            None
        };
        Ok(Expr::Format(Box::new(value), Box::new(width), decimals))
    }

    /// A name with its selectors: `a.b[i]^`.
    fn designator(&mut self) -> Result<Expr, Error> {
        let name = self.expect_name()?;
        let mut expr = Expr::Name(name);
        loop {
            if self.eat_sym(Sym::LBracket) {
                let mut indices = Vec::new();
                loop {
                    indices.push(self.expression()?);
                    if !self.eat_sym(Sym::Comma) {
                        break;
                    }
                }
                self.expect_sym(Sym::RBracket)?;
                expr = Expr::Index(Box::new(expr), indices);
            } else if self.eat_sym(Sym::Dot) {
                let field = self.expect_name()?;
                expr = Expr::Field(Box::new(expr), field);
            } else if self.eat_sym(Sym::Caret) {
                expr = Expr::Deref(Box::new(expr));
            } else if self.sym(Sym::LParen) {
                let Expr::Name(name) = expr else {
                    return Err(self.error("only a name can be called"));
                };
                self.bump();
                let mut args = Vec::new();
                if !self.sym(Sym::RParen) {
                    loop {
                        args.push(self.argument()?);
                        if !self.eat_sym(Sym::Comma) {
                            break;
                        }
                    }
                }
                self.expect_sym(Sym::RParen)?;
                expr = Expr::Call(name, args);
            } else {
                break;
            }
        }
        Ok(expr)
    }
}
