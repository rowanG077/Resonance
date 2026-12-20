use crate::compiler::{Checked, Location, ScriptKind};
use crate::semantics::CalculatorSpec;
use crate::{authored::StateScope, message::TextEncoding};
use std::collections::BTreeSet;

pub(super) fn parse_integer(text: &str) -> Option<i128> {
    let (negative, digits) = text
        .strip_prefix('-')
        .map_or((false, text), |digits| (true, digits));
    let magnitude = if let Some(hex) = digits
        .strip_prefix("0x")
        .or_else(|| digits.strip_prefix("0X"))
    {
        i128::from_str_radix(hex, 16).ok()?
    } else {
        digits.parse::<i128>().ok()?
    };
    Some(if negative { -magnitude } else { magnitude })
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Kind {
    Word(String),
    Number(String),
    Text(String),
    Bytes(Vec<u8>, TextEncoding),
    Symbol(&'static str),
    Comment(String),
    End,
}
#[derive(Clone, Debug)]
pub(crate) struct Token {
    pub kind: Kind,
    pub at: Location,
}
impl Token {
    pub fn is(&self, text: &str) -> bool {
        match &self.kind {
            Kind::Word(v) => v == text,
            Kind::Symbol(v) => *v == text,
            _ => false,
        }
    }

    fn binding_kind(&self) -> Option<BindingKind> {
        let Kind::Word(word) = &self.kind else {
            return None;
        };
        Some(match word.as_str() {
            "const" | "message" => BindingKind::Constant,
            "asset" => BindingKind::Asset,
            "state" => BindingKind::State(StateScope::Persistent),
            "instance" => BindingKind::State(StateScope::Instance),
            "visit" => BindingKind::State(StateScope::Visit),
            "session" => BindingKind::State(StateScope::Session),
            "encounter" => BindingKind::State(StateScope::Encounter),
            _ => return None,
        })
    }
}

pub(crate) const ESCAPES: [(char, char); 5] = [
    ('n', '\n'),
    ('r', '\r'),
    ('t', '\t'),
    ('"', '"'),
    ('\\', '\\'),
];

fn advance(at: &mut Location, text: &str) {
    for ch in text.chars() {
        if ch == '\n' {
            at.line += 1;
            at.column = 1
        } else {
            at.column += 1
        }
    }
}
pub(crate) fn lex(file: &str, source: &str) -> Checked<Vec<Token>> {
    let mut result = Vec::new();
    let mut at = Location::start(file);
    let mut rest = source;
    while let Some(ch) = rest.chars().next() {
        if ch.is_ascii_whitespace() {
            advance(&mut at, &rest[..1]);
            rest = &rest[1..];
            continue;
        }
        let (kind, length) = if rest.starts_with("//") {
            let length = rest.find('\n').unwrap_or(rest.len());
            (Kind::Comment(rest[..length].into()), length)
        } else if rest.starts_with("/*") {
            let (mut nesting, mut length) = (1, 2);
            while nesting != 0 {
                let tail = &rest[length..];
                at.require(!tail.is_empty(), "unterminated block comment")?;
                if tail.starts_with("/*") {
                    nesting += 1;
                    length += 2;
                } else if tail.starts_with("*/") {
                    nesting -= 1;
                    length += 2;
                } else {
                    length += tail.chars().next().unwrap().len_utf8();
                }
            }
            (Kind::Comment(rest[..length].into()), length)
        } else if ch == '"' || rest.starts_with("j\"") || rest.starts_with("u\"") {
            let encoding = match ch {
                'j' => Some(TextEncoding::ShiftJis),
                'u' => Some(TextEncoding::Utf8),
                _ => None,
            };
            let mut bytes = Vec::new();
            let mut text = String::new();
            let mut chars = rest
                .char_indices()
                .skip(if encoding.is_some() { 2 } else { 1 });
            let length = loop {
                let Some((position, c)) = chars.next() else {
                    return at.reject("unterminated text literal");
                };
                match c {
                    '"' => break position + 1,
                    '\n' | '\r' => return at.reject("use \\n inside a text literal"),
                    '\\' => match chars.next().map(|(_, c)| c) {
                        Some(escape)
                            if let Some((_, literal)) =
                                ESCAPES.iter().find(|(code, _)| *code == escape) =>
                        {
                            text.push(*literal)
                        }
                        Some('0') if encoding.is_some() => text.push('\0'),
                        Some('f') if encoding.is_some() => text.push('\x0c'),
                        Some('x') if encoding.is_some() => {
                            // A byte escape bypasses the encoder, even for an
                            // invalid lead byte or a noncanonical encoding.
                            encode_text(&at, &text, &mut bytes, encoding.unwrap())?;
                            text.clear();
                            let mut digit = || {
                                chars
                                    .next()
                                    .and_then(|(_, c)| c.to_digit(16))
                                    .ok_or_else(|| at.error("expected two hex digits after \\x"))
                            };
                            bytes.push((digit()? * 16 + digit()?) as u8);
                        }
                        _ => return at.reject("unsupported text escape"),
                    },
                    other => text.push(other),
                }
            };
            if let Some(encoding) = encoding {
                encode_text(&at, &text, &mut bytes, encoding)?;
                (Kind::Bytes(bytes, encoding), length)
            } else {
                (Kind::Text(text), length)
            }
        } else if ch.is_ascii_alphanumeric() || ch == '_' {
            let word_length = |s: &str| {
                s.bytes()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == b'_')
                    .count()
            };
            let mut length = word_length(rest);
            let kind = if ch.is_ascii_digit() {
                let fraction = &rest[length..];
                if fraction.starts_with('.') && !fraction.starts_with("..") {
                    length += 1 + word_length(&fraction[1..]);
                }
                Kind::Number
            } else {
                Kind::Word
            };
            (kind(rest[..length].into()), length)
        } else if let Some(symbol) = [
            "<<=", ">>=", "::", "->", "=>", "==", "!=", "<=", ">=", "&&", "||", "<<", ">>", "..",
            "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "++", "--", "{", "}", "[", "]", "(",
            ")", ",", ";", ":", ".", "=", "+", "-", "*", "/", "%", "!", "<", ">", "|", "&", "^",
            "~",
        ]
        .into_iter()
        .find(|v| rest.starts_with(v))
        {
            (Kind::Symbol(symbol), symbol.len())
        } else {
            return at.reject("expected ASCII identifier or punctuation");
        };
        result.push(Token {
            kind,
            at: at.clone(),
        });
        advance(&mut at, &rest[..length]);
        rest = &rest[length..];
    }
    result.push(Token {
        kind: Kind::End,
        at,
    });
    Ok(result)
}

fn encode_text(at: &Location, text: &str, bytes: &mut Vec<u8>, encoding: TextEncoding) -> Checked {
    if encoding == TextEncoding::Utf8 {
        bytes.extend_from_slice(text.as_bytes());
        return Ok(());
    }
    let (encoded, _, errors) = encoding_rs::SHIFT_JIS.encode(text);
    at.require(!errors, "text cannot be represented in Shift-JIS")?;
    bytes.extend_from_slice(&encoded);
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TypeRef {
    Named(String),
    List(Box<TypeRef>),
    Map(Box<TypeRef>),
    Array(Box<TypeRef>, u16),
    Optional(Box<TypeRef>),
    Task(Option<Box<TypeRef>>),
    Screen(String, Box<TypeRef>, Box<TypeRef>),
}
#[derive(Clone, Debug)]
pub(crate) struct Expr {
    pub kind: Expression,
    pub at: Location,
}
#[derive(Clone, Debug)]
pub(crate) enum Expression {
    Number(String),
    Text(String),
    Name(String),
    Bool(bool),
    Unary(&'static str, Box<Expr>),
    Binary(&'static str, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
    Await(Box<Expr>),
    Spawn(String, Vec<Expr>),
    Index(Box<Expr>, Box<Expr>),
    Field(Box<Expr>, String),
    Array(Vec<Expr>),
    Record(String, Vec<(String, Expr)>),
}
#[derive(Clone, Debug)]
pub(crate) struct Statement {
    pub kind: StatementKind,
    pub at: Location,
}
#[derive(Clone, Debug)]
pub(crate) enum StatementKind {
    Let(String, bool, Option<TypeRef>, Expr),
    Assign(Expr, &'static str, Expr),
    Expression(Expr),
    Return(Option<Expr>),
    If(Expr, Vec<Statement>, Vec<Statement>),
    While(Expr, Vec<Statement>),
    For(String, Expr, Option<Expr>, Vec<Statement>),
    Match(Expr, Vec<(Pattern, Vec<Statement>)>),
    Block(Vec<Statement>),
    Defer(Vec<Statement>),
    Break,
    Continue,
}
#[derive(Clone, Debug)]
pub(crate) enum Pattern {
    Wildcard,
    Bool(bool),
    Integer(String),
    Text(String),
    Variant(String, Vec<String>),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BindingKind {
    Constant,
    Asset,
    State(StateScope),
}

type Parameters = Vec<(String, TypeRef)>;

// A declaration owns its name, visibility and diagnostic site. Keep the module's
// typed lists and the name resolver's traversal in the same declaration order.
macro_rules! declarations {
    ($($list:ident: $item:ident($($field:ident: $ty:ty),+);)+) => {
        $(
            #[derive(Clone,Debug)]
            pub(crate) struct $item {
                pub name: String,
                pub public: bool,
                pub at: Location,
                $(pub $field: $ty,)+
            }
            impl $item {
                fn new(name: String, public: bool, at: Location, $($field: $ty),+) -> Self {
                    Self {name, public, at, $($field),+}
                }
            }
        )+
        #[derive(Clone,Debug)]
        pub(crate) struct Module {
            pub kind: ScriptKind,
            pub imports: Vec<(String, Location)>,
            $(pub $list: Vec<$item>,)+
        }
        impl Module {
            fn new(kind:ScriptKind)->Self {
                Self {kind, imports: Vec::new(), $($list: Vec::new(),)+}
            }
            pub(crate) fn declarations(&self) -> impl Iterator<Item = (&str, bool, &Location)> {
                std::iter::empty()
                    $(.chain(self.$list.iter().map(|item| (item.name.as_str(), item.public, &item.at))))+
            }
        }
    };
}

declarations! {
    records: Record(fields: Parameters);
    enums: Enumeration(variants: Vec<(String, Vec<TypeRef>, i32)>);
    bindings: Binding(kind: BindingKind, ty: Option<TypeRef>, value: Expr);
    functions: Function(task: bool, parameters: Parameters, result: Option<TypeRef>, body: Vec<Statement>);
    messages: Message(parameters: Parameters, text: String);
}

pub(crate) fn parse(file: &str, source: &str) -> Checked<Module> {
    let tokens = lex(file, source)?;
    let mut input = Cursor::new(&tokens);
    let kind = input.header()?;
    input.module(kind, false)
}

/// Both grammars consume significant tokens from the original lexer output.
/// Formatting still has access to comments and unsplit shift operators.
#[derive(Clone, Copy)]
pub(crate) struct Cursor<'a> {
    remaining: &'a [Token],
    // A type may consume just the first character of a right shift.
    closing_angle: bool,
}
impl<'a> Cursor<'a> {
    pub(crate) fn new(tokens: &'a [Token]) -> Self {
        let mut remaining = tokens;
        while matches!(remaining[0].kind, Kind::Comment(_)) {
            remaining = &remaining[1..];
        }
        Self {
            remaining,
            closing_angle: false,
        }
    }
    pub(crate) fn token(&self) -> &'a Token {
        &self.remaining[0]
    }
    pub(crate) fn at(&self) -> &'a Location {
        &self.token().at
    }
    fn ahead(&self, distance: usize) -> Option<&Token> {
        self.remaining
            .iter()
            .filter(|t| !matches!(t.kind, Kind::Comment(_)))
            .nth(distance)
    }
    pub(crate) fn ahead_is(&self, distance: usize, value: &str) -> bool {
        self.ahead(distance).is_some_and(|t| t.is(value))
    }
    pub(crate) fn ahead_number(&self) -> bool {
        self.ahead(1)
            .is_some_and(|t| matches!(t.kind, Kind::Number(_)))
    }
    pub(crate) fn advance(&mut self) {
        *self = Self::new(&self.remaining[1..]);
    }
    pub(crate) fn take(&mut self, value: &str) -> bool {
        let found = if self.closing_angle {
            value == ">"
        } else {
            self.token().is(value)
        };
        if found {
            self.advance();
        }
        found
    }
    pub(crate) fn done(&self) -> bool {
        matches!(self.token().kind, Kind::End)
    }
    fn operator<T>(&mut self, select: impl FnOnce(&str) -> Option<T>) -> Option<T> {
        if self.closing_angle {
            return None;
        }
        let Kind::Symbol(symbol) = self.token().kind else {
            return None;
        };
        let op = select(symbol)?;
        self.advance();
        Some(op)
    }
    pub(crate) fn unary(&mut self, postfix: bool) -> Option<CalculatorSpec> {
        self.operator(|symbol| CalculatorSpec::unary(symbol, postfix))
    }
    /// Both grammars use the original VM's precedence. Only scenarios admit assignment as an expression.
    pub(crate) fn infix(&mut self, minimum: u8) -> Option<(u8, CalculatorSpec)> {
        self.operator(|symbol| {
            let (prec, op) = CalculatorSpec::infix(symbol)?;
            (prec >= minimum).then_some((prec + u8::from(prec != 1), op))
        })
    }
    /// Consume the first matching keyword or operator, leaving operands untouched.
    pub(crate) fn one_of<'s>(&mut self, choices: &[&'s str]) -> Option<&'s str> {
        choices.iter().copied().find(|word| self.take(word))
    }
    pub(crate) fn expect(&mut self, value: &str) -> Checked {
        if self.take(value) {
            Ok(())
        } else {
            self.at().reject(format!("expected '{value}'"))
        }
    }
    /// Borrow names for the duration of a scenario assembly. The authored
    /// AST owns its names since parsed modules outlive the token buffer.
    pub(crate) fn identifier(&mut self) -> Checked<&'a str> {
        let Kind::Word(name) = &self.token().kind else {
            return self.at().reject("expected identifier");
        };
        self.advance();
        Ok(name)
    }
    fn name(&mut self) -> Checked<String> {
        self.identifier().map(str::to_owned)
    }
    pub(crate) fn path(&mut self) -> Checked<String> {
        let mut result = self.name()?;
        while self.take("::") {
            result.push_str("::");
            result.push_str(self.identifier()?);
        }
        Ok(result)
    }
    fn header(&mut self) -> Checked<ScriptKind> {
        if !self.take("script") {
            return self.at().reject(
                "expected 'script field;', 'script menu;', 'script model;', 'script library;', \
                 'script assets;' or 'script scenario;'. The script declaration must precede \
                 imports and definitions",
            );
        }
        let at = self.at();
        let kind =
            match self.name()?.as_str() {
                "assets" => ScriptKind::Assets,
                "field" => ScriptKind::Field,
                "menu" => ScriptKind::Menu,
                "model" => ScriptKind::Model,
                "library" => ScriptKind::Library,
                "scenario" => ScriptKind::Scenario,
                _ => return at.reject(
                    "unknown script kind. Expected field, menu, model, library, assets or scenario",
                ),
            };
        self.expect(";")?;
        Ok(kind)
    }
    /// A scenario continues from the common header using its own bytecode grammar.
    pub(crate) fn authored_entry(&mut self) -> Checked<Option<Module>> {
        let kind = self.header()?;
        if kind == ScriptKind::Scenario {
            Ok(None)
        } else {
            self.module(kind, false).map(Some)
        }
    }
    /// All authored comma-separated lists permit one trailing comma.
    fn list<T>(
        &mut self,
        end: &str,
        mut item: impl FnMut(&mut Self) -> Checked<T>,
    ) -> Checked<Vec<T>> {
        let mut items = Vec::new();
        while !self.take(end) {
            items.push(item(self)?);
            if !self.take(",") {
                self.expect(end)?;
                break;
            }
        }
        Ok(items)
    }

    fn optional<T>(
        &mut self,
        marker: &str,
        parse: impl FnOnce(&mut Self) -> Checked<T>,
    ) -> Checked<Option<T>> {
        self.take(marker).then(|| parse(self)).transpose()
    }
    fn integer(&mut self, error: &str) -> Checked<String> {
        let negative = self.take("-");
        let Kind::Number(n) = &self.token().kind else {
            return self.at().reject(error);
        };
        let value = if negative { format!("-{n}") } else { n.clone() };
        self.advance();
        Ok(value)
    }

    fn named<T>(&mut self, value: impl FnOnce(&mut Self) -> Checked<T>) -> Checked<(String, T)> {
        let name = self.name()?;
        self.expect(":")?;
        Ok((name, value(self)?))
    }
    fn parameter(&mut self) -> Checked<(String, TypeRef)> {
        self.named(Self::ty)
    }
    fn values(&mut self, end: &str) -> Checked<Vec<Expr>> {
        self.list(end, |p| p.expr(0))
    }
    fn payload<T>(&mut self, parse: impl FnMut(&mut Self) -> Checked<T>) -> Checked<Vec<T>> {
        if self.take("(") {
            self.list(")", parse)
        } else {
            Ok(vec![])
        }
    }
    fn ty(&mut self) -> Checked<TypeRef> {
        if self.take("[") {
            let item = self.ty()?;
            self.expect(";")?;
            let Kind::Number(length) = &self.token().kind else {
                return self.at().reject("expected fixed array length");
            };
            let length = length
                .parse::<u16>()
                .map_err(|_| self.at().error("array length must fit u16"))?;
            self.advance();
            self.expect("]")?;
            return Ok(TypeRef::Array(Box::new(item), length));
        }
        let name = self.path()?;
        if name == "Task" && !self.token().is("<") {
            return Ok(TypeRef::Task(None));
        }
        if !(matches!(name.as_str(), "List" | "Map" | "Option" | "Task")
            || name.rsplit("::").next() == Some("Screen"))
            || !self.take("<")
        {
            return Ok(TypeRef::Named(name));
        }
        let inner = Box::new(self.ty()?);
        let ty = match name.as_str() {
            "List" => TypeRef::List(inner),
            "Map" => TypeRef::Map(inner),
            "Option" => TypeRef::Optional(inner),
            "Task" => TypeRef::Task(Some(inner)),
            _ => {
                self.expect(",")?;
                TypeRef::Screen(name, inner, Box::new(self.ty()?))
            }
        };
        if !self.closing_angle && self.token().is(">>") {
            self.closing_angle = true;
        } else {
            self.expect(">")?;
        }
        Ok(ty)
    }
    pub(crate) fn message_declarations(&mut self) -> Checked {
        self.module(ScriptKind::Library, true).map(drop)
    }
    fn module(&mut self, kind: ScriptKind, messages_only: bool) -> Checked<Module> {
        let mut module = Module::new(kind);
        while !self.done() {
            let at = self.at().clone();
            if self.token().is("script") {
                return at.reject("script kind may only be declared once, at the top of the file");
            }
            let public = self.take("pub");
            if messages_only && !self.token().is("message") {
                return at.reject("only message declarations are allowed in a translation");
            }
            if self.take("use") {
                at.require(!public, "imports cannot be public")?;
                module.imports.push((self.path()?, at));
                self.expect(";")?;
            } else if let Some(kind) = self.token().binding_kind() {
                let message = self.token().is("message");
                self.advance();
                let name = self.name()?;
                if message && self.take("(") {
                    let parameters = self.list(")", Self::parameter)?;
                    self.expect("=")?;
                    let Kind::Text(text) = self.token().kind.clone() else {
                        return self.at().reject("message template requires a text literal");
                    };
                    self.advance();
                    self.expect(";")?;
                    module
                        .messages
                        .push(Message::new(name, public, at, parameters, text));
                    continue;
                }
                let ty = self
                    .optional(":", Self::ty)?
                    .or_else(|| message.then(|| TypeRef::Named("Message".into())));
                if kind != BindingKind::Constant && ty.is_none() {
                    return at.reject("asset and state declarations require a type");
                }
                self.expect("=")?;
                let value = self.expr(0)?;
                if messages_only
                    && (!matches!(value.kind, Expression::Text(_))
                        || !matches!(&ty, Some(TypeRef::Named(name)) if name == "Message"))
                {
                    return at.reject("translated message requires a text literal of type Message");
                }
                self.expect(";")?;
                module.bindings.push(Binding::new(
                    name,
                    public,
                    value.at.clone(),
                    kind,
                    ty,
                    value,
                ));
            } else if self.take("struct") {
                let name = self.name()?;
                self.expect("{")?;
                let fields = self.list("}", Self::parameter)?;
                module.records.push(Record::new(name, public, at, fields));
            } else if self.take("enum") {
                let name = self.name()?;
                self.expect("{")?;
                // Number every variant before a scenario selects its fieldless constants.
                let mut next = Some(0i32);
                let mut tags = BTreeSet::new();
                let variants = self.list("}", |input| {
                    let name = input.name()?;
                    let payload = input.payload(Self::ty)?;
                    let tag = if input.take("=") {
                        let literal = input.integer("expected integer discriminant")?;
                        parse_integer(&literal.replace('_', ""))
                            .and_then(|value| i32::try_from(value).ok())
                            .ok_or_else(|| at.error("enum discriminant must be an i32"))?
                    } else {
                        next.ok_or_else(|| at.error("enum discriminant overflows i32"))?
                    };
                    at.require(tags.insert(tag), "duplicate enum discriminant")?;
                    next = tag.checked_add(1);
                    Ok((name, payload, tag))
                })?;
                let names: BTreeSet<_> = variants.iter().map(|(name, _, _)| name).collect();
                at.require(names.len() == variants.len(), "duplicate enum variant")?;
                module
                    .enums
                    .push(Enumeration::new(name, public, at, variants));
            } else {
                let task = self.take("task");
                if !task {
                    self.expect("fn")?;
                }
                let name = self.name()?;
                self.expect("(")?;
                let parameters = self.list(")", Self::parameter)?;
                let result = self.optional("->", Self::ty)?;
                let body = self.block()?;
                module.functions.push(Function::new(
                    name, public, at, task, parameters, result, body,
                ));
            }
        }
        Ok(module)
    }
    fn block(&mut self) -> Checked<Vec<Statement>> {
        self.expect("{")?;
        let mut statements = Vec::new();
        while !self.take("}") {
            statements.push(self.statement()?);
        }
        Ok(statements)
    }
    fn statement(&mut self) -> Checked<Statement> {
        let at = self.at().clone();
        use StatementKind::*;
        let kind = if self.take("defer") {
            Defer(self.block()?)
        } else if self.token().is("{") {
            Block(self.block()?)
        } else if self.take("if") {
            let test = self.expr(0)?;
            let yes = self.block()?;
            let no = if self.take("else") {
                if self.token().is("if") {
                    vec![self.statement()?]
                } else {
                    self.block()?
                }
            } else {
                Vec::new()
            };
            If(test, yes, no)
        } else if self.take("while") {
            let test = self.expr(0)?;
            While(test, self.block()?)
        } else if self.take("for") {
            let name = self.name()?;
            self.expect("in")?;
            let start = self.expr(0)?;
            let end = self.optional("..", |p| p.expr(0))?;
            For(name, start, end, self.block()?)
        } else if self.take("match") {
            let value = self.expr(0)?;
            self.expect("{")?;
            let arms = self.list("}", |input| {
                let pattern = if input.take("_") {
                    Pattern::Wildcard
                } else if input.take("true") {
                    Pattern::Bool(true)
                } else if input.take("false") {
                    Pattern::Bool(false)
                } else if input.token().is("-") || matches!(input.token().kind, Kind::Number(_)) {
                    Pattern::Integer(input.integer("expected integer pattern")?)
                } else if let Kind::Text(text) = input.token().kind.clone() {
                    input.advance();
                    Pattern::Text(text)
                } else {
                    let name = input.path()?;
                    let bindings = input.payload(Self::name)?;
                    Pattern::Variant(name, bindings)
                };
                input.expect("=>")?;
                Ok((pattern, input.block()?))
            })?;
            Match(value, arms)
        } else {
            let simple = if self.take("let") {
                let mutable = self.take("mut");
                let name = self.name()?;
                let ty = self.optional(":", Self::ty)?;
                self.expect("=")?;
                Let(name, mutable, ty, self.expr(0)?)
            } else if self.take("return") {
                Return((!self.token().is(";")).then(|| self.expr(0)).transpose()?)
            } else if self.take("break") {
                Break
            } else if self.take("continue") {
                Continue
            } else {
                let expr = self.expr(0)?;
                match self.one_of(&["=", "+=", "-=", "*=", "/="]) {
                    Some(op) => Assign(expr, op, self.expr(0)?),
                    None => Expression(expr),
                }
            };
            self.expect(";")?;
            simple
        };
        Ok(Statement { kind, at })
    }
    fn expr(&mut self, minimum: u8) -> Checked<Expr> {
        use Expression::*;
        let mut left = self.atom()?;
        loop {
            let at = left.at.clone();
            let kind = if self.take("[") {
                let index = self.expr(0)?;
                self.expect("]")?;
                Index(Box::new(left), Box::new(index))
            } else if self.take(".") {
                Field(Box::new(left), self.name()?)
            } else {
                let Some((right, op)) = self.infix(minimum.max(2)) else {
                    break;
                };
                Binary(op.symbol, Box::new(left), Box::new(self.expr(right)?))
            };
            left = Expr { at, kind };
        }
        Ok(left)
    }

    fn atom(&mut self) -> Checked<Expr> {
        use Expression::*;
        let at = self.at().clone();
        let kind = match &self.token().kind {
            Kind::Number(value) => {
                self.advance();
                Number(value.clone())
            }
            Kind::Text(value) => {
                self.advance();
                Text(value.clone())
            }
            Kind::Symbol(op @ ("-" | "!" | "~")) => {
                self.advance();
                Unary(op, Box::new(self.expr(12)?))
            }
            _ if self.take("(") => {
                let expr = self.expr(0)?;
                self.expect(")")?;
                return Ok(expr);
            }
            _ if self.take("[") => Array(self.values("]")?),
            _ if self.take("await") => Await(Box::new(self.expr(12)?)),
            _ if self.take("spawn") => {
                let name = self.path()?;
                self.expect("(")?;
                Spawn(name, self.values(")")?)
            }
            Kind::Word(_) => {
                let name = self.path()?;
                if matches!(name.as_str(), "true" | "false") {
                    Bool(name == "true")
                } else if self.take("(") {
                    Call(name, self.values(")")?)
                } else if self.token().is("{") && self.ahead_is(2, ":") {
                    self.advance();
                    Record(name, self.list("}", |p| p.named(|p| p.expr(0)))?)
                } else {
                    Name(name)
                }
            }
            _ => return at.reject("expected expression"),
        };
        Ok(Expr { at, kind })
    }
}
