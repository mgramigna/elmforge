//! Recursive descent over the token stream (ADR 0002).
//!
//! It parses the Library header, `using` and `include` declarations, parameter and terminology
//! declarations with named and `List<…>` type specifiers, and expression definitions whose bodies
//! are literals (Long, Quantity, Ratio, Date, `DateTime`, and Time literals included), references, parentheses, function calls,
//! member and indexer suffixes, list selectors, `if` and `case`, `is [not] null|true|false`,
//! `is`, `as`, and `cast` with a named or `List<…>` type, `convert … to`, the logical,
//! comparison, equality, arithmetic, and `&` operators, `between`, prefix `+` and `-`,
//! `predecessor of` and `successor of`, `minimum` and `maximum` of a named type, tuple and
//! instance selectors, queries, and `$this`, `$index`, and `$total`. Valid CQL
//! beyond that is reported as [`Code::Unsupported`], never as a syntax error, and a declaration
//! Elmforge cannot compile yet still registers its name so references to it fail silently.
//!
//! Expressions use precedence climbing over the grammar's two tiers, `expression` and
//! `expressionTerm`, whose alternatives ANTLR ranks by their order: earlier binds tighter, and
//! every binary operator is left-associative. Every `expressionTerm` operator binds tighter than
//! every `expression` operator, and an `expression`-tier result can never be the left operand
//! of a term-tier operator, nor can `not` start a term-tier operand. The operand of a prefix
//! `not` takes only the suffixes `is …` and `as …` and term-tier operators. The operand of a
//! prefix `+`, `-`, `predecessor of`, or `successor of` takes no binary operator at all, because
//! the grammar ranks those alternatives above `^`, `*`, and `+`. The trailing
//! expressions of `if` and `case` are full expressions, so they are greedy.
//!
//! A query is an `expression`-tier alternative: a query source (a name, a dotted name, or a
//! parenthesized expression) followed by an alias, or `from` and one or more aliased sources.
//! Its clause expressions are greedy too, so `where` takes a whole `and` chain; a `,` continues a
//! `let` clause only before another `<name>:`, and a sort key is an `expressionTerm`.
//!
//! A syntax error makes its definition syntax-failed and resynchronizes at the next top-level
//! declaration, so each definition reports at most one syntax error and the others are still
//! checked. Expression nesting is capped at [`NESTING_LIMIT`] levels (ADR 0009).

use super::ast::{
    Access, AggregateClause, AliasedSource, AsType, Between, Binary, BinaryOp, Call, Case,
    CaseItem, CodeComparator, CodeDef, CodePath, CodeSystemDef, Component, ComponentFrom,
    ConceptDef, ConceptSelector, Context, ContextRelationship, ContextTypeDef, ConversionDef,
    Convert, ConvertTarget, Definition, DefinitionKind, Digits, Directive, DurationBetween,
    DurationOf, ElementSelector, Expr, ExpressionDef, FunctionDef, If, Include, Inclusion, Indexed,
    InstanceSelector, IntervalSelector, IsType, LetItem, Library, LibraryHeader, ListSelector,
    Literal, LiteralKind, Member, Offset, OffsetQualifier, OperandDef, ParameterDef, Paren,
    PathStep, Per, PhraseBound, Precision, QualifiedName, QuantityLiteral, QuantityOffset, Query,
    QueryResult, Relation, Relationship, Retrieve, ReturnClause, SameRelation, SetAggregate,
    SetModifier, Side, Sort, SortBy, SortDirection, SortItem, Special, TemporalKind,
    TemporalLiteral, TerminologyFilter, Test, TestKind, Text, Timing, TimingPhrase, TupleSelector,
    TypeDef, TypeExtent, TypeSpec, Unary, UnaryOp, Unit, Using, ValueSetDef, dotted_names,
};
use super::keywords::{Keyword, Tier};
use super::lexer::{Punct, Token, TokenKind, lex, unquote};
use crate::LanguageVersion;
use crate::diagnostic::{Code, Diagnostic, Suggestion};
use crate::source::{SourceId, TextRange};

/// The deepest expression nesting Elmforge accepts, counting the definition body as level 1.
pub(crate) const NESTING_LIMIT: u32 = 256;

/// The parser's output: the syntax tree, every token with trivia, and syntax Diagnostics.
#[derive(Debug)]
pub(crate) struct Parse {
    pub(crate) library: Library,
    pub(crate) tokens: Vec<Token>,
    pub(crate) diagnostics: Vec<Diagnostic>,
}

/// Parses `text`, which must be at most `u32::MAX` bytes long.
pub(crate) fn parse(text: &str, source: &SourceId, version: LanguageVersion) -> Parse {
    let (tokens, diagnostics) = lex(text, source, version);
    let significant = tokens
        .iter()
        .copied()
        .filter(|token| !token.kind.is_trivia() && token.kind != TokenKind::Unknown)
        .collect();
    let end = u32::try_from(text.len()).unwrap_or(u32::MAX);
    let mut parser = Parser {
        text,
        source,
        version,
        tokens: significant,
        pos: 0,
        eof: TextRange::new(end, end),
        depth: 0,
        queries_allowed: false,
        diagnostics,
    };
    let mut library = parser.library();
    library.tags = super::tags::read(&library, text, version);
    let mut diagnostics = parser.diagnostics;
    diagnostics.sort_by_key(|d| (d.span.start, d.span.end));
    Parse {
        library,
        tokens,
        diagnostics,
    }
}

/// Reads `text`, the value of a tag at `range`, as a path of elements; `None` when it is none.
pub(crate) fn tag_path(text: &str, range: TextRange, version: LanguageVersion) -> Option<CodePath> {
    let source = SourceId::new("");
    let (tokens, diagnostics) = lex(text, &source, version);
    let mut parser = Parser {
        text,
        source: &source,
        version,
        tokens: tokens
            .into_iter()
            .filter(|token| !token.kind.is_trivia())
            .collect(),
        pos: 0,
        eof: TextRange::default(),
        depth: 0,
        queries_allowed: false,
        diagnostics,
    };
    let path = parser.code_path_steps()?;
    (parser.current().is_none() && parser.diagnostics.is_empty()).then(|| path.at(range))
}

/// How tightly the operand of a prefix `not` binds: it takes the `is` and `as` suffixes and
/// term-tier operators, and no other `expression`-tier operator.
const NOT_POWER: u8 = 18;
/// The left binding power of a timing phrase (`timingExpression`), which the grammar ranks
/// between the inequality and equality operators.
const TIMING_POWER: u8 = 11;
/// The left binding power of `in`, `contains`, `~in`, and `~contains` (`membershipExpression`),
/// between equality and `and`.
const MEMBERSHIP_POWER: u8 = 7;
/// The left binding power of `union`, `|`, `intersect`, and `except` (`inFixSetExpression`),
/// between `between` and the inequality operators.
const SET_POWER: u8 = 14;
/// The left binding power of `[properly] between` (`betweenExpression`), whose bounds are terms.
const BETWEEN_POWER: u8 = 15;
/// The left binding power of `as <type>` (the grammar's `typeExpression`).
const AS_POWER: u8 = 19;
/// The left binding power of `is [not] null|true|false` (`booleanExpression`).
const IS_POWER: u8 = 20;
/// The loosest term-tier binding power. A `not` cannot start an operand parsed at or above it.
const TERM_POWER: u8 = 21;
/// The left binding power of `*`, `/`, `div`, and `mod`.
const MULTIPLY_POWER: u8 = 23;
/// The left binding power of `^`.
const POWER_POWER: u8 = 25;
/// How tightly the operand of a prefix `+`, `-`, `predecessor of`, or `successor of` binds:
/// above every binary operator.
const PREFIX_POWER: u8 = 27;

/// A binary operator's left and right binding powers; lower binds looser. Timing phrases, at
/// [`TIMING_POWER`], fill the gap between equality and inequality.
fn binary_operator(kind: TokenKind) -> Option<(BinaryOp, u8, u8)> {
    Some(match kind {
        TokenKind::Keyword(Keyword::Implies) => (BinaryOp::Implies, 1, 2),
        TokenKind::Keyword(Keyword::Or) => (BinaryOp::Or, 3, 4),
        TokenKind::Keyword(Keyword::Xor) => (BinaryOp::Xor, 3, 4),
        TokenKind::Keyword(Keyword::And) => (BinaryOp::And, 5, 6),
        TokenKind::Keyword(Keyword::In) => (BinaryOp::In, MEMBERSHIP_POWER, MEMBERSHIP_POWER + 1),
        TokenKind::Keyword(Keyword::Contains) => {
            (BinaryOp::Contains, MEMBERSHIP_POWER, MEMBERSHIP_POWER + 1)
        }
        TokenKind::Punct(Punct::TildeIn) => (
            BinaryOp::EquivalentIn,
            MEMBERSHIP_POWER,
            MEMBERSHIP_POWER + 1,
        ),
        TokenKind::Punct(Punct::TildeContains) => (
            BinaryOp::EquivalentContains,
            MEMBERSHIP_POWER,
            MEMBERSHIP_POWER + 1,
        ),
        TokenKind::Punct(Punct::Equal) => (BinaryOp::Equal, 9, 10),
        TokenKind::Punct(Punct::Tilde) => (BinaryOp::Equivalent, 9, 10),
        TokenKind::Punct(Punct::NotEqual) => (BinaryOp::NotEqual, 9, 10),
        TokenKind::Punct(Punct::NotEquivalent) => (BinaryOp::NotEquivalent, 9, 10),
        TokenKind::Punct(Punct::Less) => (BinaryOp::Less, 13, 14),
        TokenKind::Keyword(Keyword::Union) | TokenKind::Punct(Punct::Pipe) => {
            (BinaryOp::Union, SET_POWER, SET_POWER + 1)
        }
        TokenKind::Keyword(Keyword::Intersect) => (BinaryOp::Intersect, SET_POWER, SET_POWER + 1),
        TokenKind::Keyword(Keyword::Except) => (BinaryOp::Except, SET_POWER, SET_POWER + 1),
        TokenKind::Punct(Punct::LessEqual) => (BinaryOp::LessOrEqual, 13, 14),
        TokenKind::Punct(Punct::Greater) => (BinaryOp::Greater, 13, 14),
        TokenKind::Punct(Punct::GreaterEqual) => (BinaryOp::GreaterOrEqual, 13, 14),
        TokenKind::Punct(Punct::Plus) => (BinaryOp::Add, TERM_POWER, TERM_POWER + 1),
        TokenKind::Punct(Punct::Minus) => (BinaryOp::Subtract, TERM_POWER, TERM_POWER + 1),
        TokenKind::Punct(Punct::Ampersand) => (BinaryOp::Concatenate, TERM_POWER, TERM_POWER + 1),
        TokenKind::Punct(Punct::Star) => (BinaryOp::Multiply, MULTIPLY_POWER, MULTIPLY_POWER + 1),
        TokenKind::Punct(Punct::Slash) => (BinaryOp::Divide, MULTIPLY_POWER, MULTIPLY_POWER + 1),
        TokenKind::Keyword(Keyword::Div) => (
            BinaryOp::TruncatedDivide,
            MULTIPLY_POWER,
            MULTIPLY_POWER + 1,
        ),
        TokenKind::Keyword(Keyword::Mod) => (BinaryOp::Modulo, MULTIPLY_POWER, MULTIPLY_POWER + 1),
        TokenKind::Punct(Punct::Caret) => (BinaryOp::Power, POWER_POWER, POWER_POWER + 1),
        _ => return None,
    })
}

/// Whether `expr` is an `expressionTerm`, which a term-tier operator may take as its left
/// operand.
fn is_term(expr: &Expr) -> bool {
    match expr {
        Expr::Literal(_)
        | Expr::Name(_)
        | Expr::Paren(_)
        | Expr::Call(_)
        | Expr::List(_)
        | Expr::Interval(_)
        | Expr::SetAggregate(_)
        | Expr::If(_)
        | Expr::Case(_)
        | Expr::Member(_)
        | Expr::Indexed(_)
        | Expr::Component(_)
        | Expr::Convert(_)
        | Expr::DurationOf(_)
        | Expr::Extent(_)
        | Expr::Tuple(_)
        | Expr::Instance(_)
        | Expr::Concept(_)
        | Expr::Special(..) => true,
        Expr::Binary(binary) => matches!(
            binary.op,
            BinaryOp::Add
                | BinaryOp::Subtract
                | BinaryOp::Multiply
                | BinaryOp::Divide
                | BinaryOp::TruncatedDivide
                | BinaryOp::Modulo
                | BinaryOp::Power
                | BinaryOp::Concatenate
        ),
        Expr::Unary(unary) => !matches!(unary.op, UnaryOp::Not | UnaryOp::Exists),
        Expr::Test(_)
        | Expr::Is(_)
        | Expr::As(_)
        | Expr::Between(_)
        | Expr::DurationBetween(_)
        | Expr::Timing(_)
        | Expr::Retrieve(_)
        | Expr::Query(_) => false,
    }
}

/// Whether `expr` can be a query source: a retrieve, the grammar's `qualifiedIdentifierExpression`,
/// or a parenthesized expression.
fn is_query_source(expr: &Expr) -> bool {
    match expr {
        Expr::Retrieve(_) | Expr::Paren(_) | Expr::Name(_) => true,
        Expr::Member(member) => member.args.is_none() && is_query_source(&member.receiver),
        _ => false,
    }
}

/// The sort direction `kind` spells, if any.
fn sort_direction(kind: TokenKind) -> Option<SortDirection> {
    match kind {
        TokenKind::Keyword(Keyword::Asc) => Some(SortDirection::Asc),
        TokenKind::Keyword(Keyword::Ascending) => Some(SortDirection::Ascending),
        TokenKind::Keyword(Keyword::Desc) => Some(SortDirection::Desc),
        TokenKind::Keyword(Keyword::Descending) => Some(SortDirection::Descending),
        _ => None,
    }
}

/// Whether `kind` is a plain `identifier`, as an alias must be.
fn is_identifier(kind: Option<TokenKind>) -> bool {
    matches!(
        kind,
        Some(TokenKind::Identifier | TokenKind::QuotedIdentifier | TokenKind::DelimitedIdentifier)
    )
}

/// Whether `kind` is a calendar-duration keyword, singular or plural (the grammar's
/// `dateTimePrecision` and `pluralDateTimePrecision`), which may stand for a unit.
pub(crate) fn is_calendar_unit(kind: TokenKind) -> bool {
    precision(kind).is_some()
}

/// The precision a singular (`dateTimePrecision`) or plural (`pluralDateTimePrecision`)
/// keyword names, and whether it is plural.
pub(crate) fn precision(kind: TokenKind) -> Option<(Precision, bool)> {
    use Keyword as K;
    let TokenKind::Keyword(keyword) = kind else {
        return None;
    };
    Some(match keyword {
        K::Year => (Precision::Year, false),
        K::Years => (Precision::Year, true),
        K::Month => (Precision::Month, false),
        K::Months => (Precision::Month, true),
        K::Week => (Precision::Week, false),
        K::Weeks => (Precision::Week, true),
        K::Day => (Precision::Day, false),
        K::Days => (Precision::Day, true),
        K::Hour => (Precision::Hour, false),
        K::Hours => (Precision::Hour, true),
        K::Minute => (Precision::Minute, false),
        K::Minutes => (Precision::Minute, true),
        K::Second => (Precision::Second, false),
        K::Seconds => (Precision::Second, true),
        K::Millisecond => (Precision::Millisecond, false),
        K::Milliseconds => (Precision::Millisecond, true),
        _ => return None,
    })
}

/// The `dateTimeComponent` keyword `kind` names, if any.
fn component(kind: TokenKind) -> Option<Component> {
    match kind {
        TokenKind::Keyword(Keyword::Date) => Some(Component::Date),
        TokenKind::Keyword(Keyword::Time) => Some(Component::Time),
        TokenKind::Keyword(Keyword::Timezoneoffset) => Some(Component::TimezoneOffset),
        _ => match precision(kind) {
            Some((precision, false)) => Some(Component::Precision(precision)),
            _ => None,
        },
    }
}

/// Splits a `DATE`, `DATETIME`, or `TIME` token, which the lexer has already matched, into its
/// digit groups. `range` is the token's.
fn temporal_literal(text: &str, range: TextRange, kind: TemporalKind) -> TemporalLiteral {
    let bytes = text.as_bytes();
    let mut at = 1;
    let digits = |from: usize, to: usize| Digits {
        text: text[from..to].to_owned(),
        range: TextRange::new(range.start + offset(from), range.start + offset(to)),
    };
    let run = |from: usize| {
        from + bytes[from..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count()
    };
    let mut components = Vec::new();
    if kind != TemporalKind::Time {
        // A year, then `-month` and `-day` while they are there.
        loop {
            let end = run(at);
            components.push(digits(at, end));
            at = end;
            if bytes.get(at) != Some(&b'-') || components.len() == 3 {
                break;
            }
            at += 1;
        }
    }
    let mut fraction = None;
    if bytes.get(at) == Some(&b'T') {
        at += 1;
        if bytes.get(at).is_some_and(u8::is_ascii_digit) {
            // An hour, then `:minute` and `:second` while they are there, then `.fraction`.
            let first = components.len();
            loop {
                let end = run(at);
                components.push(digits(at, end));
                at = end;
                if bytes.get(at) != Some(&b':') || components.len() - first == 3 {
                    break;
                }
                at += 1;
            }
            if bytes.get(at) == Some(&b'.') {
                let end = run(at + 1);
                fraction = Some(digits(at + 1, end));
                at = end;
            }
        }
    }
    let offset = match bytes.get(at) {
        Some(b'Z') => Some(Offset::Utc),
        Some(&sign @ (b'+' | b'-')) => Some(Offset::Hours {
            negative: sign == b'-',
            hours: digits(at + 1, at + 3),
            minutes: digits(at + 4, at + 6),
            range: TextRange::new(range.start + offset(at), range.end),
        }),
        _ => None,
    };
    TemporalLiteral {
        kind,
        components,
        fraction,
        offset,
    }
}

/// A byte offset within a token, which fits in `u32` because the source does.
fn offset(at: usize) -> u32 {
    u32::try_from(at).unwrap_or(u32::MAX)
}

/// What [`Parser::suffix`] did to the expression so far.
enum Step {
    /// Nothing applies; the expression is complete.
    Stop(Expr),
    /// A suffix or operator applied, with the height of its other operands.
    Applied(Expr, u32),
}

/// A syntax error has been reported; the caller should resynchronize.
struct Reported;

struct Parser<'a> {
    text: &'a str,
    source: &'a SourceId,
    version: LanguageVersion,
    tokens: Vec<Token>,
    pos: usize,
    eof: TextRange,
    /// How many expressions enclose the current position.
    depth: u32,
    /// Whether the term being read may start a query with `from`: it is not the operand of a
    /// term-tier operator. Set just before each term.
    queries_allowed: bool,
    diagnostics: Vec<Diagnostic>,
}

type ComparedPath = (CodePath, CodeComparator);

/// What a retrieve has before its `]`.
struct RetrieveHead {
    start: TextRange,
    /// The related context and its height.
    context: Option<(Expr, u32)>,
    type_name: QualifiedName,
    path: Option<ComparedPath>,
    /// See [`TerminologyFilter::tilde_contains`].
    tilde_contains: Option<TextRange>,
    /// Whether a terminology comes next.
    filtered: bool,
    /// The terminology and its height.
    terminology: Option<(Expr, u32)>,
}

impl Parser<'_> {
    fn library(&mut self) -> Library {
        let mut library = Library::default();
        self.directives(&mut library);
        if self.at(Keyword::Library) {
            match self.header() {
                Ok(header) => library.header = Some(header),
                Err(Reported) => self.resync(),
            }
        }
        let mut first_statement: Option<TextRange> = None;
        while let Some(token) = self.current() {
            let TokenKind::Keyword(keyword) = token.kind else {
                if token.kind == TokenKind::Punct(Punct::Hash) {
                    self.misplaced_directive();
                    continue;
                }
                self.unexpected("a declaration");
                self.skip_declaration();
                continue;
            };
            match keyword {
                Keyword::Using | Keyword::Include => {
                    if first_statement.is_some() {
                        self.out_of_order(token, keyword);
                    }
                    let result = if keyword == Keyword::Using {
                        self.using().map(|using| library.usings.push(using))
                    } else {
                        self.include().map(|include| library.includes.push(include))
                    };
                    if result.is_err() {
                        self.resync();
                    }
                }
                Keyword::Define => {
                    first_statement.get_or_insert(token.range);
                    self.define(&mut library);
                }
                Keyword::Context => {
                    first_statement.get_or_insert(token.range);
                    if self.context(&mut library).is_err() {
                        self.resync();
                    }
                }
                Keyword::Codesystem
                | Keyword::Valueset
                | Keyword::CodeLower
                | Keyword::ConceptLower
                | Keyword::Parameter
                | Keyword::Private
                | Keyword::Public => self.declaration(&mut library, first_statement.is_some()),
                _ => {
                    self.unexpected("a declaration");
                    self.skip_declaration();
                }
            }
        }
        library
    }

    /// The directives at the start of the Library. Before 2.0, each gets a version Diagnostic and
    /// is dropped, but it is still read, so that the declarations after it parse (ADR 0010).
    // spec: 03-developersguide#directives
    fn directives(&mut self, library: &mut Library) {
        while let Some(hash) = self.current()
            && hash.kind == TokenKind::Punct(Punct::Hash)
        {
            let reported = self.diagnostics.len();
            let directive = self.directive();
            if directive.is_err() {
                while self.current().is_some() && !self.at_directive_end() {
                    self.pos += 1;
                }
            }
            if self.version == LanguageVersion::V1_5 {
                // Whatever the directive holds, it is one Diagnostic.
                self.diagnostics.truncate(reported);
                self.language_version_required(self.since(hash.range), "a directive");
            } else if let Ok(directive) = directive {
                library.directives.push(directive);
            }
        }
    }

    /// `#<name> [: '<value>']`, up to the next directive or declaration.
    ///
    /// The published grammar allows only a string value, but the Developer's Guide also writes
    /// `#DefaultComparisonPrecision: minutes`, and puts words after the precision that say how it
    /// applies to included Libraries. That one directive takes a bare word and those words too.
    fn directive(&mut self) -> Result<Directive, Reported> {
        let start = self.bump_range();
        let mut directive = Directive {
            name: self.identifier("a directive name")?,
            value: None,
            inclusion: None,
            range: start,
        };
        if self.at_punct(Punct::Colon) {
            self.pos += 1;
            directive.value = Some(if directive.is_default_precision() {
                let value = self.precision_value()?;
                directive.inclusion = self.inclusion_behavior();
                value
            } else {
                self.string("a string value")?
            });
        }
        directive.range = self.since(start);
        if self.current().is_none() || self.at_directive_end() {
            Ok(directive)
        } else {
            Err(self.unexpected("another directive or a declaration"))
        }
    }

    /// The precision of a `DefaultComparisonPrecision`, as a string or a bare word, consumed.
    fn precision_value(&mut self) -> Result<Text, Reported> {
        match self.current() {
            Some(token)
                if token.kind == TokenKind::Identifier || precision(token.kind).is_some() =>
            {
                self.pos += 1;
                Ok(self.text_of(token))
            }
            _ => self.string("a precision such as `'minute'`"),
        }
    }

    /// `default included libraries`, or with `override` or `check`, consumed, if it is here.
    fn inclusion_behavior(&mut self) -> Option<(Inclusion, TextRange)> {
        let word = |ahead: usize| {
            let token = self.tokens.get(self.pos + ahead)?;
            Some(token.range.slice(self.text))
        };
        let start = self.current()?.range;
        let inclusion = Inclusion::named(word(0)?)?;
        let here = word(1) == Some("included") && word(2) == Some("libraries");
        here.then(|| {
            self.pos += 3;
            (inclusion, self.since(start))
        })
    }

    /// Whether the next directive or a declaration starts here.
    fn at_directive_end(&self) -> bool {
        self.at_punct(Punct::Hash) || self.at(Keyword::Library) || self.at_declaration_start()
    }

    /// Reports the `#` here, after a declaration, and skips the directive it starts.
    fn misplaced_directive(&mut self) {
        let hash = self.bump_range();
        let Some(name) = self.plain_name() else {
            self.pos -= 1;
            self.unexpected("a declaration");
            self.skip_declaration();
            return;
        };
        self.diagnostics.push(Diagnostic::error(
            Code::UnexpectedToken,
            hash.cover(name.range).in_source(self.source),
            "a directive must come before the `library` declaration and every other declaration",
        ));
        self.resync();
    }

    /// `context [<model>.]<name>`. The first one of each name but `Unfiltered` also generates the
    /// definition of its subject.
    fn context(&mut self, library: &mut Library) -> Result<(), Reported> {
        let start = self.bump_range();
        let first = self.identifier("a context name")?;
        let (model, name) = if self.at_punct(Punct::Dot) {
            self.pos += 1;
            (Some(first), self.identifier("a context name")?)
        } else {
            (None, first)
        };
        let context = Context {
            model,
            range: start.cover(name.range),
            before: library.definitions.len(),
            name,
        };
        let index = library.contexts.len();
        let repeated = library
            .contexts
            .iter()
            .any(|other| other.name.value == context.name.value);
        if !context.is_unfiltered() && !repeated {
            library.definitions.push(Definition {
                name: context.name.clone(),
                kind: DefinitionKind::Context(index, context.range),
            });
        }
        library.contexts.push(context);
        Ok(())
    }

    fn out_of_order(&mut self, token: Token, keyword: Keyword) {
        self.diagnostics.push(Diagnostic::error(
            Code::UnexpectedToken,
            token.range.in_source(self.source),
            format!(
                "`{}` declarations must come before every `define` and `context`",
                keyword.text()
            ),
        ));
    }

    fn header(&mut self) -> Result<LibraryHeader, Reported> {
        let start = self.bump_range();
        let name = self.qualified_name()?;
        let version = self.version()?;
        let end = version.as_ref().map_or(name.range, |v| v.range);
        Ok(LibraryHeader {
            name,
            version,
            range: start.cover(end),
        })
    }

    /// `using [<namespace>.]<model> [version '<version>'] [called <alias>]`. Before 2.0, a
    /// namespace or an alias gets a version Diagnostic, but the declaration is still read, so that
    /// the dependency scan and later references see the model the author meant (ADR 0010).
    fn using(&mut self) -> Result<Using, Reported> {
        let start = self.bump_range();
        let name = self.qualified_name_of("a model name")?;
        if self.version == LanguageVersion::V1_5 && !name.qualifiers.is_empty() {
            self.language_version_required(name.range, "a model namespace");
        }
        let version = self.version()?;
        let alias = if self.at(Keyword::Called) {
            let called = self.bump_range();
            let alias = self.identifier("a local name")?;
            if self.version == LanguageVersion::V1_5 {
                self.language_version_required(called.cover(alias.range), "a model alias");
            }
            Some(alias)
        } else {
            None
        };
        let end = alias
            .as_ref()
            .or(version.as_ref())
            .map_or(name.range, |text| text.range);
        Ok(Using {
            namespace: name.namespace(),
            model: name.name,
            version,
            alias,
            range: start.cover(end),
        })
    }

    /// `include <library> [version '<version>'] [called <alias>] [bind <tuple>]`. Before 2.0, a
    /// `bind` clause gets a version Diagnostic and is dropped, but it is still read, so that the
    /// declarations after it parse (ADR 0010).
    // spec: 03-developersguide#parameter-binding
    fn include(&mut self) -> Result<Include, Reported> {
        let start = self.bump_range();
        let library = self.qualified_name()?;
        let version = self.version()?;
        let alias = if self.at(Keyword::Called) {
            self.bump_range();
            Some(self.identifier("a local name")?)
        } else {
            None
        };
        let mut end = alias
            .as_ref()
            .or(version.as_ref())
            .map_or(library.range, |text| text.range);
        let bind = match self.at_bind() {
            Some(keyword) if self.version == LanguageVersion::V1_5 => {
                self.pos += 1;
                // Whatever the clause holds, later syntax or an error, it is one Diagnostic.
                let reported = self.diagnostics.len();
                let clause = if let Ok(tuple) = self.bind_tuple() {
                    tuple.range
                } else {
                    self.resync();
                    let last = self.pos.checked_sub(1).and_then(|at| self.tokens.get(at));
                    last.map_or(keyword, |token| token.range)
                };
                self.diagnostics.truncate(reported);
                self.language_version_required(keyword.cover(clause), "a `bind` clause");
                None
            }
            Some(_) => {
                self.pos += 1;
                let tuple = self.bind_tuple()?;
                end = tuple.range;
                Some(tuple)
            }
            None => None,
        };
        Ok(Include {
            library,
            version,
            alias,
            bind,
            range: start.cover(end),
        })
    }

    /// The tuple selector of a `bind` clause, after `bind`.
    fn bind_tuple(&mut self) -> Result<TupleSelector, Reported> {
        if !self.at(Keyword::Tuple) && !self.at_punct(Punct::LBrace) {
            return Err(self.unexpected("`{`"));
        }
        if let (Expr::Tuple(tuple), _) = self.tuple_selector()? {
            Ok(*tuple)
        } else {
            Err(Reported)
        }
    }

    /// The range of the `bind` that starts an include's bind clause, if one is here. Before 2.0
    /// `bind` is a plain identifier, which no 1.5.3 declaration can start with.
    fn at_bind(&self) -> Option<TextRange> {
        let token = self.current()?;
        let bind = match token.kind {
            TokenKind::Keyword(Keyword::Bind) => true,
            TokenKind::Identifier => {
                self.version == LanguageVersion::V1_5 && token.range.slice(self.text) == "bind"
            }
            _ => false,
        };
        bind.then_some(token.range)
    }

    /// `[access] (parameter | codesystem | valueset | code | concept) <name> …`. A declaration
    /// after the first `define` or `context` is out of order, as the grammar has it, but is still
    /// read. One with a syntax error registers its name as failed.
    fn declaration(&mut self, library: &mut Library, late: bool) {
        let start = self.current().map_or(self.eof, |t| t.range);
        let access = self.access_modifier();
        let keyword = if let Some(Token {
            kind:
                TokenKind::Keyword(
                    keyword @ (Keyword::Codesystem
                    | Keyword::Valueset
                    | Keyword::CodeLower
                    | Keyword::ConceptLower
                    | Keyword::Parameter),
                ),
            range,
        }) = self.current()
        {
            if late {
                self.out_of_order(
                    Token {
                        kind: TokenKind::Keyword(keyword),
                        range,
                    },
                    keyword,
                );
            }
            keyword
        } else {
            self.unexpected("`parameter`, `codesystem`, `valueset`, `code`, or `concept`");
            self.resync();
            return;
        };
        self.pos += 1;
        let Ok(name) = self.identifier("a name") else {
            self.resync();
            return;
        };
        let parsed = match keyword {
            Keyword::Parameter => self.parameter(access, start),
            Keyword::Codesystem => self.code_system(access, start),
            Keyword::Valueset => self.value_set(access, start),
            Keyword::CodeLower => self.code(access, start),
            _ => self.concept(access, start),
        };
        let kind = if let Ok(kind) = parsed.and_then(|kind| self.end_of_definition().map(|()| kind))
        {
            kind
        } else {
            self.resync();
            DefinitionKind::Failed
        };
        library.definitions.push(Definition { name, kind });
    }

    /// `[private | public]`, consumed; public when absent.
    fn access_modifier(&mut self) -> Access {
        if self.at(Keyword::Private) {
            self.pos += 1;
            Access::Private
        } else {
            if self.at(Keyword::Public) {
                self.pos += 1;
            }
            Access::Public
        }
    }

    /// From `start` to the end of the last consumed token.
    fn since(&self, start: TextRange) -> TextRange {
        let end = self
            .pos
            .checked_sub(1)
            .and_then(|index| self.tokens.get(index))
            .map_or(start, |token| token.range);
        start.cover(end)
    }

    /// `[<type>] [default <expression>]` after `parameter <name>`.
    fn parameter(&mut self, access: Access, start: TextRange) -> Result<DefinitionKind, Reported> {
        let type_spec =
            if self.at(Keyword::Default) || self.current().is_none() || self.at_declaration_start()
            {
                None
            } else {
                Some(self.type_spec()?)
            };
        let default = if self.at(Keyword::Default) {
            self.pos += 1;
            Some(self.expression()?)
        } else {
            None
        };
        Ok(DefinitionKind::Parameter(ParameterDef {
            access,
            type_spec,
            default,
            range: self.since(start),
        }))
    }

    /// `: '<id>' [version '<version>']` after `codesystem <name>`.
    fn code_system(
        &mut self,
        access: Access,
        start: TextRange,
    ) -> Result<DefinitionKind, Reported> {
        self.expect(Punct::Colon, "`:`")?;
        let id = self.string("a code system id")?;
        let version = self.version()?;
        Ok(DefinitionKind::CodeSystem(CodeSystemDef {
            access,
            id,
            version,
            range: self.since(start),
        }))
    }

    /// `: '<id>' [version '<version>'] [codesystems { <codesystem>, … }]` after `valueset <name>`.
    fn value_set(&mut self, access: Access, start: TextRange) -> Result<DefinitionKind, Reported> {
        self.expect(Punct::Colon, "`:`")?;
        let id = self.string("a value set id")?;
        let version = self.version()?;
        let code_systems = if self.at(Keyword::Codesystems) {
            self.pos += 1;
            self.expect(Punct::LBrace, "`{`")?;
            self.terminology_names(Punct::RBrace, "`,` or `}`")?
        } else {
            Vec::new()
        };
        Ok(DefinitionKind::ValueSet(ValueSetDef {
            access,
            id,
            version,
            code_systems,
            range: self.since(start),
        }))
    }

    /// `: '<id>' from <codesystem> [display '<display>']` after `code <name>`.
    fn code(&mut self, access: Access, start: TextRange) -> Result<DefinitionKind, Reported> {
        self.expect(Punct::Colon, "`:`")?;
        let id = self.string("a code")?;
        if !self.at(Keyword::From) {
            return Err(self.unexpected("`from`"));
        }
        self.pos += 1;
        let code_system = self.terminology_name()?;
        let display = self.display()?;
        Ok(DefinitionKind::Code(CodeDef {
            access,
            id,
            code_system,
            display,
            range: self.since(start),
        }))
    }

    /// `: { <code>, … } [display '<display>']` after `concept <name>`, or CQL 2.0's `: { }`.
    // spec: 02-authorsguide#concept
    fn concept(&mut self, access: Access, start: TextRange) -> Result<DefinitionKind, Reported> {
        self.expect(Punct::Colon, "`:`")?;
        let open = self.current().map_or(self.eof, |t| t.range);
        self.expect(Punct::LBrace, "`{`")?;
        let codes = if self.at_punct(Punct::RBrace) {
            self.empty_braces(open, "an empty concept declaration")?;
            Vec::new()
        } else {
            self.terminology_names(Punct::RBrace, "`,` or `}`")?
        };
        let display = self.display()?;
        Ok(DefinitionKind::Concept(ConceptDef {
            access,
            codes,
            display,
            range: self.since(start),
        }))
    }

    /// The `}` that follows the `{` at `open`, consumed, closing the empty `what` that CQL 2.0
    /// allows: its range. Before 2.0 the brace pair gets a version Diagnostic instead (ADR 0010).
    fn empty_braces(&mut self, open: TextRange, what: &str) -> Result<TextRange, Reported> {
        let close = self.current().map_or(self.eof, |t| t.range);
        if self.version == LanguageVersion::V1_5 {
            return Err(self.language_version_required(open.cover(close), what));
        }
        self.pos += 1;
        Ok(close)
    }

    /// `[display '<display>']`.
    fn display(&mut self) -> Result<Option<Text>, Reported> {
        if !self.at(Keyword::Display) {
            return Ok(None);
        }
        self.pos += 1;
        self.string("a display string").map(Some)
    }

    /// A STRING token, consumed.
    fn string(&mut self, expected: &str) -> Result<Text, Reported> {
        match self.current() {
            Some(token) if token.kind == TokenKind::String => {
                self.pos += 1;
                Ok(self.text_of(token))
            }
            _ => Err(self.unexpected(expected)),
        }
    }

    /// `[<library> .] <identifier>`, naming a code system or code.
    fn terminology_name(&mut self) -> Result<QualifiedName, Reported> {
        let first = self.identifier("a name")?;
        if !self.at_punct(Punct::Dot) {
            return Ok(QualifiedName {
                range: first.range,
                qualifiers: Vec::new(),
                name: first,
            });
        }
        self.pos += 1;
        let name = self.identifier("a name")?;
        Ok(QualifiedName {
            range: first.range.cover(name.range),
            qualifiers: vec![first],
            name,
        })
    }

    /// Terminology names separated by `,` up to `close`, which is consumed.
    fn terminology_names(
        &mut self,
        close: Punct,
        expected: &str,
    ) -> Result<Vec<QualifiedName>, Reported> {
        let mut names = vec![self.terminology_name()?];
        loop {
            if self.at_punct(Punct::Comma) {
                self.pos += 1;
                names.push(self.terminology_name()?);
            } else if self.at_punct(close) {
                self.pos += 1;
                return Ok(names);
            } else {
                return Err(self.unexpected(expected));
            }
        }
    }

    /// A type specifier: a named type, `List<…>`, `Interval<…>`, `Tuple { … }`, or `Choice<…>`.
    fn type_spec(&mut self) -> Result<TypeSpec, Reported> {
        if self.depth >= NESTING_LIMIT {
            let range = self.current().map_or(self.eof, |t| t.range);
            return Err(self.too_deep(range));
        }
        match self.current() {
            Some(Token {
                kind: TokenKind::Keyword(keyword @ (Keyword::List | Keyword::Interval)),
                range,
            }) => {
                self.pos += 1;
                self.expect(Punct::Less, "`<`")?;
                self.depth += 1;
                let inner = self.type_spec();
                self.depth -= 1;
                let inner = Box::new(inner?);
                if !self.at_punct(Punct::Greater) {
                    return Err(self.unexpected("`>`"));
                }
                let range = range.cover(self.bump_range());
                Ok(if keyword == Keyword::List {
                    TypeSpec::List(inner, range)
                } else {
                    TypeSpec::Interval(inner, range)
                })
            }
            Some(Token {
                kind: TokenKind::Keyword(Keyword::Choice),
                range,
            }) => {
                self.pos += 1;
                self.expect(Punct::Less, "`<`")?;
                self.depth += 1;
                let choices = self.choice_types();
                self.depth -= 1;
                Ok(TypeSpec::Choice(choices?, range.cover(self.bump_range())))
            }
            Some(Token {
                kind: TokenKind::Keyword(Keyword::Tuple),
                range,
            }) => {
                self.pos += 1;
                let open = self.current().map_or(self.eof, |t| t.range);
                self.expect(Punct::LBrace, "`{`")?;
                if self.at_punct(Punct::RBrace) {
                    let close = self.empty_braces(open, "an empty tuple type")?;
                    return Ok(TypeSpec::Tuple(Vec::new(), range.cover(close)));
                }
                self.depth += 1;
                let elements = self.tuple_types();
                self.depth -= 1;
                Ok(TypeSpec::Tuple(elements?, range.cover(self.bump_range())))
            }
            _ => self.type_name().map(TypeSpec::Named),
        }
    }

    /// Type specifiers separated by `,` up to a `>`, which is left.
    fn choice_types(&mut self) -> Result<Vec<TypeSpec>, Reported> {
        let mut choices = vec![self.type_spec()?];
        loop {
            if self.at_punct(Punct::Comma) {
                self.pos += 1;
                choices.push(self.type_spec()?);
            } else if self.at_punct(Punct::Greater) {
                return Ok(choices);
            } else {
                return Err(self.unexpected("`,` or `>`"));
            }
        }
    }

    /// `<name> <type>` elements separated by `,` up to a `}`, which is left.
    fn tuple_types(&mut self) -> Result<Vec<(Text, TypeSpec)>, Reported> {
        let mut elements = Vec::new();
        loop {
            let name = self.referential_name("an element name")?;
            elements.push((name, self.type_spec()?));
            if self.at_punct(Punct::Comma) {
                self.pos += 1;
            } else if self.at_punct(Punct::RBrace) {
                return Ok(elements);
            } else {
                return Err(self.unexpected("`,` or `}`"));
            }
        }
    }

    /// `(<qualifier> .)* <name>`, where the name may also be a keyword identifier or one of the
    /// type-name keywords `Code`, `Concept`, `date`, and `time`.
    fn type_name(&mut self) -> Result<QualifiedName, Reported> {
        let mut parts = Vec::new();
        loop {
            let part = match self.current() {
                Some(
                    token @ Token {
                        kind: TokenKind::Keyword(keyword),
                        ..
                    },
                ) if keyword.is_referential()
                    || matches!(
                        keyword,
                        Keyword::Code | Keyword::Concept | Keyword::Date | Keyword::Time
                    ) =>
                {
                    self.pos += 1;
                    self.text_of(token)
                }
                _ => self.identifier("a type name")?,
            };
            parts.push(part);
            if !self.at_punct(Punct::Dot) {
                break;
            }
            self.pos += 1;
        }
        let range = parts[0].range.cover(parts[parts.len() - 1].range);
        let name = parts.pop().ok_or_else(|| self.internal())?;
        Ok(QualifiedName {
            qualifiers: parts,
            name,
            range,
        })
    }

    /// `define [private|public] <name>: <expression>`.
    fn define(&mut self, library: &mut Library) {
        let start = self.bump_range();
        let access = if self.at(Keyword::Private) {
            self.pos += 1;
            Access::Private
        } else if self.at(Keyword::Public) {
            self.pos += 1;
            Access::Public
        } else {
            Access::Public
        };
        if self.at(Keyword::Fluent) || self.at(Keyword::Function) {
            self.function(library, access, start);
            return;
        }
        if self.at_type_definition() {
            self.type_definition(library, access, start);
            return;
        }
        if self.at_context_definition() {
            self.context_definition(library, start);
            return;
        }
        if self.at_conversion_definition() {
            self.conversion_definition(library, access, start);
            return;
        }
        let Ok(name) = self.identifier("a definition name") else {
            self.resync();
            return;
        };
        let body = self
            .expect(Punct::Colon, "`:`")
            .and_then(|()| self.expression())
            .and_then(|body| self.end_of_definition().map(|()| body));
        let kind = if let Ok(body) = body {
            DefinitionKind::Expression(ExpressionDef {
                access,
                range: start.cover(body.range()),
                body,
            })
        } else {
            self.resync();
            DefinitionKind::Failed
        };
        library.definitions.push(Definition { name, kind });
    }

    /// Whether the `type` of `define [access] type <name>` comes next. `define type: …` is the
    /// expression definition it is in 1.5.3, where `type` is no keyword (ADR 0010).
    fn at_type_definition(&self) -> bool {
        let Some(token) = self.current() else {
            return false;
        };
        let next = self.peek_kind(1);
        match token.kind {
            TokenKind::Keyword(Keyword::Type) => next != Some(TokenKind::Punct(Punct::Colon)),
            TokenKind::Identifier => {
                token.range.slice(self.text) == Keyword::Type.text() && is_identifier(next)
            }
            _ => false,
        }
    }

    /// A class type declaration, after `define [access]`. Before 2.0 it gets a version Diagnostic.
    /// One that fails registers its name, so that references to it fail silently.
    // spec: 03-developersguide#defining-class-types
    #[inline(never)]
    fn type_definition(&mut self, library: &mut Library, access: Access, start: TextRange) {
        let keyword = self.bump_range();
        if self.version < LanguageVersion::V2_0 {
            self.language_version_required(keyword, "a type declaration");
            library.failed_types.extend(self.qualified_name());
            self.resync_type();
            return;
        }
        let Ok(name) = self.qualified_name_of("a type name") else {
            self.resync_type();
            return;
        };
        let after_name = self.pos;
        if let Ok(def) = self.type_rest(access, &name, start) {
            library.types.push(def);
        } else {
            let failed = std::mem::replace(&mut self.pos, after_name);
            self.resync_type_past(failed);
            library.failed_types.push(name);
        }
    }

    /// `[extends <type>] [{ <elements> }] [label <label>] [identifier '<identifier>']`, to the end
    /// of the declaration.
    fn type_rest(
        &mut self,
        access: Access,
        name: &QualifiedName,
        start: TextRange,
    ) -> Result<TypeDef, Reported> {
        let base = if self.at(Keyword::Extends) {
            self.pos += 1;
            Some(self.type_name()?)
        } else {
            None
        };
        let mut braces = None;
        let mut elements = Vec::new();
        if self.at_punct(Punct::LBrace) {
            let open = self.bump_range();
            if self.at_punct(Punct::RBrace) {
                let reported = self.unexpected("an element name");
                if let Some(diagnostic) = self.diagnostics.last_mut() {
                    let note = "a type with no elements of its own is declared without braces";
                    diagnostic.notes.push(note.to_owned());
                }
                return Err(reported);
            }
            elements = self.tuple_types()?;
            braces = Some((open, self.bump_range()));
        }
        let mut label = None;
        if self.at(Keyword::Label) {
            self.pos += 1;
            label = Some(self.identifier("a label")?);
        }
        let mut identifier = None;
        if self.at(Keyword::IdentifierKw) {
            self.pos += 1;
            identifier = Some(self.string("an identifier string")?);
        }
        let retrievable = self.at(Keyword::Retrievable).then(|| self.bump_range());
        let mut code_path = None;
        if self.at(Keyword::Primary) {
            self.pos += 1;
            self.expect_keyword(Keyword::CodeLower)?;
            self.expect_keyword(Keyword::Path)?;
            let path = self.code_path_steps();
            code_path = Some(path.ok_or_else(|| self.unexpected("a code path"))?);
        }
        let mut relationships = Vec::new();
        while self.at(Keyword::Related) {
            relationships.push(self.relationship_clause()?);
        }
        if self.current().is_some() && !self.at_declaration_start() {
            return Err(self.unexpected("the next declaration"));
        }
        Ok(TypeDef {
            access,
            name: name.clone(),
            base,
            braces,
            elements,
            label,
            identifier,
            retrievable,
            code_path,
            relationships,
            range: self.since(start),
        })
    }

    /// `related to <context> by { <element>, … }`.
    // spec: 03-developersguide#defining-contexts
    fn relationship_clause(&mut self) -> Result<ContextRelationship, Reported> {
        let start = self.bump_range();
        self.expect_keyword(Keyword::To)?;
        let context = self.qualified_name_of("a context name")?;
        self.expect_keyword(Keyword::By)?;
        let elements = self.key_elements("a context relationship")?;
        Ok(ContextRelationship {
            context,
            elements,
            range: self.since(start),
        })
    }

    /// `{ <element>, … }`, where each is a path of element names. The grammar lets the last name be
    /// a function's, and the Developer's Guide calls one, but nothing says what the function takes
    /// or gives, so a call is unsupported. `what` has the elements, for that Diagnostic.
    fn key_elements(&mut self, what: &str) -> Result<Vec<CodePath>, Reported> {
        self.expect(Punct::LBrace, "`{`")?;
        let mut elements = Vec::new();
        loop {
            let mut steps = Vec::new();
            let first = self.current().map_or(self.eof, |token| token.range);
            let name = loop {
                let qualifies = self.peek_kind(1) == Some(TokenKind::Punct(Punct::Dot));
                let name = if qualifies {
                    self.referential_name("an element name")?
                } else {
                    self.function_name("an element name")?
                };
                let range = name.range;
                steps.push(PathStep::Element(name));
                if !self.at_punct(Punct::Dot) {
                    break range;
                }
                self.pos += 1;
            };
            if self.at_punct(Punct::LParen) {
                let reported = self.unsupported(name, &format!("{what} by a function"));
                if let Some(diagnostic) = self.diagnostics.last_mut() {
                    let note = "name an element of the type, such as `subject`";
                    diagnostic.notes.push(note.to_owned());
                }
                return Err(reported);
            }
            elements.push(CodePath {
                steps,
                range: first.cover(name),
            });
            if self.at_punct(Punct::RBrace) {
                self.pos += 1;
                return Ok(elements);
            }
            self.expect(Punct::Comma, "`,` or `}`")?;
        }
    }

    /// Whether the `context` of `define context <name>` comes next. `context` is a keyword in 1.5
    /// too, so no definition has the name. A `context` that starts its line after an unfinished
    /// `define` is a declaration of its own, unless `of` follows its name.
    fn at_context_definition(&self) -> bool {
        let Some(token) = self.current() else {
            return false;
        };
        token.kind == TokenKind::Keyword(Keyword::Context)
            && match self.version {
                LanguageVersion::V1_5 => is_identifier(self.peek_kind(1)),
                LanguageVersion::V2_0 => self.peek_kind(1) != Some(TokenKind::Punct(Punct::Colon)),
            }
            && (!self.first_on_line(token.range.start as usize)
                || self.peek_kind(2) == Some(TokenKind::Keyword(Keyword::Of)))
    }

    /// A context declaration, after `define`. Before 2.0 it gets a version Diagnostic. One that
    /// fails registers its name, so that references to it fail silently.
    // spec: 03-developersguide#defining-contexts
    #[inline(never)]
    fn context_definition(&mut self, library: &mut Library, start: TextRange) {
        if self.version >= LanguageVersion::V2_0
            && let Some(before) = self.pos.checked_sub(1).and_then(|at| self.tokens.get(at))
            && matches!(
                before.kind,
                TokenKind::Keyword(Keyword::Public | Keyword::Private)
            )
        {
            self.diagnostics.push(
                Diagnostic::error(
                    Code::UnexpectedToken,
                    before.range.in_source(self.source),
                    "a context declaration has no access modifier",
                )
                .with_note("every Library that includes this one can use its contexts"),
            );
        }
        let keyword = self.bump_range();
        if self.version < LanguageVersion::V2_0 {
            self.language_version_required(keyword, "a context declaration");
            library.failed_contexts.extend(self.plain_name());
            self.resync_type();
            return;
        }
        let Ok(name) = self.identifier("a context name") else {
            self.resync_type();
            return;
        };
        let after_name = self.pos;
        if let Ok((ty, keys)) = self.context_rest() {
            library.context_defs.push(ContextTypeDef {
                name,
                ty,
                keys,
                range: self.since(start),
            });
        } else {
            let failed = std::mem::replace(&mut self.pos, after_name);
            self.resync_type_past(failed);
            library.failed_contexts.push(name);
        }
    }

    /// `of type <type> with key { <element>, … }`, to the end of the declaration.
    fn context_rest(&mut self) -> Result<(QualifiedName, Vec<CodePath>), Reported> {
        self.expect_keyword(Keyword::Of)?;
        self.expect_keyword(Keyword::Type)?;
        let ty = self.type_name()?;
        self.expect_keyword(Keyword::With)?;
        self.expect_keyword(Keyword::Key)?;
        let keys = self.key_elements("a context key")?;
        if self.current().is_some() && !self.at_declaration_start() {
            return Err(self.unexpected("the next declaration"));
        }
        Ok((ty, keys))
    }

    /// Whether the rest of `define [access] (implicit | explicit) conversion` comes next. None of
    /// the words is a keyword in 1.5, where `define implicit: …` is an expression definition. Under
    /// 2.0 one that starts no expression definition is taken for an unfinished conversion.
    fn at_conversion_definition(&self) -> bool {
        let is = |ahead: usize, words: &[Keyword]| {
            self.tokens.get(self.pos + ahead).is_some_and(|token| {
                let text = token.range.slice(self.text);
                matches!(token.kind, TokenKind::Identifier | TokenKind::Keyword(_))
                    && words.iter().any(|word| word.text() == text)
            })
        };
        let modes = [Keyword::Implicit, Keyword::Explicit];
        is(0, &modes) && is(1, &[Keyword::Conversion])
            || self.version >= LanguageVersion::V2_0
                && (is(0, &modes) || is(0, &[Keyword::Conversion]))
                && self.peek_kind(1) != Some(TokenKind::Punct(Punct::Colon))
    }

    /// A conversion declaration, after `define [access]`. Before 2.0 it gets a version Diagnostic.
    // spec: 03-developersguide#defining-conversions
    #[inline(never)]
    fn conversion_definition(&mut self, library: &mut Library, access: Access, start: TextRange) {
        if self.version < LanguageVersion::V2_0 {
            self.pos += 1;
            let keyword = self.bump_range();
            self.language_version_required(keyword, "a conversion declaration");
            self.resync_conversion();
            return;
        }
        match self.conversion_rest(access, start) {
            Ok(def) => library.conversions.push(def),
            Err(Reported) => self.resync_conversion(),
        }
    }

    /// `(implicit | explicit) conversion from <type> to <type> using <function>`, to the end of the
    /// declaration.
    fn conversion_rest(
        &mut self,
        access: Access,
        start: TextRange,
    ) -> Result<ConversionDef, Reported> {
        let implicit = self.at(Keyword::Implicit);
        if !implicit && !self.at(Keyword::Explicit) {
            return Err(self.unexpected("`implicit` or `explicit`"));
        }
        self.pos += 1;
        self.expect_keyword(Keyword::Conversion)?;
        self.expect_keyword(Keyword::From)?;
        let from = self.type_spec()?;
        self.expect_keyword(Keyword::To)?;
        let to = self.type_spec()?;
        self.expect_keyword(Keyword::Using)?;
        let mut qualifiers = Vec::new();
        let name = loop {
            if self.peek_kind(1) != Some(TokenKind::Punct(Punct::Dot)) {
                if self.at_next_declaration() {
                    return Err(self.unexpected("a function name"));
                }
                break self.function_name("a function name")?;
            }
            qualifiers.push(self.referential_name("a Library name")?);
            self.pos += 1;
        };
        if self.current().is_some() && !self.at_declaration_start() {
            return Err(self.unexpected("the next declaration"));
        }
        let first = qualifiers.first().map_or(name.range, |first| first.range);
        Ok(ConversionDef {
            access,
            implicit,
            from,
            to,
            function: QualifiedName {
                range: first.cover(name.range),
                qualifiers,
                name,
            },
            range: self.since(start),
        })
    }

    /// Whether the declaration after an unfinished `using` or `<Library>.` comes next, and not a
    /// function with the name of the keyword that starts one, such as `define`. That name is all of
    /// the rest, so the end of the Library, another declaration, or punctuation follows it.
    fn at_next_declaration(&self) -> bool {
        if !self.at_declaration_start() {
            return false;
        }
        let context = TokenKind::Keyword(Keyword::Context);
        match self.tokens.get(self.pos + 1) {
            None => false,
            // `define context <name> of …`, where both words start a declaration.
            Some(next) if self.at(Keyword::Define) && next.kind == context => {
                self.peek_kind(3) == Some(TokenKind::Keyword(Keyword::Of))
            }
            Some(next) => {
                !matches!(next.kind, TokenKind::Punct(_)) && !self.is_declaration_start(*next)
            }
        }
    }

    /// Skips the rest of a conversion declaration, whose `using` clause starts no declaration. No
    /// `using` may follow a definition.
    fn resync_conversion(&mut self) {
        self.resync();
        if self.at(Keyword::Using) {
            self.skip_declaration();
        }
    }

    /// Skips the rest of a type declaration.
    fn resync_type(&mut self) {
        self.resync_type_past(self.pos);
    }

    /// Skips the rest of a type declaration, at least to token `failed`. An element may be named
    /// by a word that starts a declaration, such as `code`, so inside braces only a `define` that starts
    /// its line ends it. An unfinished clause may have read one as the name it lacks.
    fn resync_type_past(&mut self, mut failed: usize) {
        if let Some(before) = failed.checked_sub(1)
            && let Some(token) = self.tokens.get(before)
            && token.kind == TokenKind::Keyword(Keyword::Define)
            && self.first_on_line(token.range.start as usize)
        {
            failed = before;
        }
        let mut open = 0_u32;
        while let Some(token) = self.current() {
            match token.kind {
                TokenKind::Punct(Punct::LBrace) => open += 1,
                TokenKind::Punct(Punct::RBrace) => open = open.saturating_sub(1),
                _ if self.pos < failed => {}
                TokenKind::Keyword(Keyword::Define)
                    if open > 0 && self.first_on_line(token.range.start as usize) =>
                {
                    return;
                }
                _ if open == 0 && self.is_declaration_start(token) => return,
                _ => {}
            }
            self.pos += 1;
        }
    }

    /// `[fluent] function <name>(<operands>) [returns <type>]: (<body> | external)`, after
    /// `define [access]`.
    fn function(&mut self, library: &mut Library, access: Access, start: TextRange) {
        let fluent = self.at(Keyword::Fluent);
        if fluent {
            self.pos += 1;
        }
        if !self.at(Keyword::Function) {
            self.unexpected("`function`");
            self.resync();
            return;
        }
        self.pos += 1;
        let Ok(name) = self.function_name("a function name") else {
            self.resync();
            return;
        };
        let parsed = self.function_rest(access, fluent, start);
        let kind = if let Ok(def) = parsed.and_then(|def| self.end_of_definition().map(|()| def)) {
            DefinitionKind::Function(def)
        } else {
            self.resync();
            DefinitionKind::FailedFunction
        };
        library.definitions.push(Definition { name, kind });
    }

    fn function_rest(
        &mut self,
        access: Access,
        fluent: bool,
        start: TextRange,
    ) -> Result<FunctionDef, Reported> {
        self.expect(Punct::LParen, "`(`")?;
        let mut operands = Vec::new();
        if !self.at_punct(Punct::RParen) {
            loop {
                let name = self.referential_name("an operand name")?;
                let type_spec = self.type_spec()?;
                operands.push(OperandDef { name, type_spec });
                if self.at_punct(Punct::Comma) {
                    self.pos += 1;
                } else if self.at_punct(Punct::RParen) {
                    break;
                } else {
                    return Err(self.unexpected("`,` or `)`"));
                }
            }
        }
        self.pos += 1;
        let returns = if self.at(Keyword::Returns) {
            self.pos += 1;
            Some(self.type_spec()?)
        } else {
            None
        };
        self.expect(Punct::Colon, "`:`")?;
        let body = if self.at(Keyword::External) {
            self.pos += 1;
            None
        } else {
            Some(self.expression()?)
        };
        Ok(FunctionDef {
            access,
            fluent,
            operands,
            returns,
            body,
            range: self.since(start),
        })
    }

    /// `identifierOrFunctionIdentifier`: an identifier, or any keyword the grammar allows as a
    /// function name.
    fn function_name(&mut self, expected: &str) -> Result<Text, Reported> {
        match self.current() {
            Some(
                token @ Token {
                    kind: TokenKind::Keyword(keyword),
                    ..
                },
            ) if keyword.tier() != Tier::Never => {
                self.pos += 1;
                Ok(self.text_of(token))
            }
            _ => self.identifier(expected),
        }
    }

    /// `referentialIdentifier`: an identifier or a keyword identifier.
    fn referential_name(&mut self, expected: &str) -> Result<Text, Reported> {
        match self.current() {
            Some(
                token @ Token {
                    kind: TokenKind::Keyword(keyword),
                    ..
                },
            ) if keyword.is_referential() => {
                self.pos += 1;
                Ok(self.text_of(token))
            }
            _ => self.identifier(expected),
        }
    }

    /// `.<name>` or `.<name>(<args>)` suffixes after a term, which bind tighter than any
    /// operator.
    fn members(
        &mut self,
        (mut receiver, mut height): (Expr, u32),
        min_power: u8,
    ) -> Result<(Expr, u32), Reported> {
        // A retrieve is not a term, so it takes no suffix.
        if matches!(receiver, Expr::Retrieve(_))
            && (self.at_punct(Punct::Dot) || self.at_punct(Punct::LBracket))
        {
            return Err(self.unexpected("an operator, since a retrieve here needs parentheses"));
        }
        loop {
            if self.at_punct(Punct::LBracket) {
                (receiver, height) = self.index_suffix(receiver, height)?;
                continue;
            }
            if !self.at_punct(Punct::Dot) {
                break;
            }
            let dot = self.bump_range();
            if self.depth + height >= NESTING_LIMIT {
                return Err(self.too_deep(dot));
            }
            // The grammar's `typeNameIdentifier` keywords name a type only before an instance
            // selector's `{`.
            let type_keyword = matches!(
                self.peek_kind(0),
                Some(TokenKind::Keyword(Keyword::Code | Keyword::Concept))
            ) && self.peek_kind(1) == Some(TokenKind::Punct(Punct::LBrace));
            let name = if type_keyword || self.peek_kind(1) == Some(TokenKind::Punct(Punct::LParen))
            {
                self.function_name("a member name")?
            } else {
                self.referential_name("a member name")?
            };
            // `Q.Name { … }`: a qualified type name starts an instance selector.
            if self.at_punct(Punct::LBrace)
                && let Some(qualifiers) = dotted_names(&receiver)
            {
                (receiver, height) = self.qualified_instance_selector(qualifiers, name)?;
                continue;
            }
            let (args, end, args_height) = if self.at_punct(Punct::LParen) {
                self.pos += 1;
                let (args, args_height, close) = self.comma_list(Punct::RParen, "`,` or `)`")?;
                (Some(args), close, args_height)
            } else {
                (None, name.range, 0)
            };
            height = height.max(args_height) + 1;
            receiver = Expr::Member(Box::new(Member {
                range: receiver.range().cover(end),
                receiver,
                name,
                args,
            }));
        }
        // A source followed by an alias starts a query, an `expression`-tier alternative.
        if min_power < TERM_POWER && is_identifier(self.peek_kind(0)) && is_query_source(&receiver)
        {
            return self.query(Some((receiver, height)));
        }
        Ok((receiver, height))
    }

    /// `<operand>[<index>]`, the grammar's `indexedExpressionTerm`.
    #[inline(never)]
    fn index_suffix(&mut self, operand: Expr, height: u32) -> Result<(Expr, u32), Reported> {
        let open = self.bump_range();
        if self.depth + height >= NESTING_LIMIT {
            return Err(self.too_deep(open));
        }
        let (index, index_height) = self.nested(0)?;
        if !self.at_punct(Punct::RBracket) {
            return Err(self.after_expression("`]`"));
        }
        let close = self.bump_range();
        let node = Indexed {
            range: operand.range().cover(close),
            operand,
            index,
        };
        Ok((Expr::Indexed(Box::new(node)), height.max(index_height) + 1))
    }

    /// After a definition body: the next declaration or the end of the Library.
    fn end_of_definition(&mut self) -> Result<(), Reported> {
        if self.current().is_none() || self.at_declaration_start() {
            Ok(())
        } else {
            Err(self.after_expression("the next declaration"))
        }
    }

    fn expression(&mut self) -> Result<Expr, Reported> {
        self.nested(0).map(|(expr, _)| expr)
    }

    /// One level of expression nesting: an expression whose binary operators all bind at least
    /// as tightly as `min_power`, with its height in levels.
    ///
    /// `depth` counts the levels above this one, so an operand recursion cannot pass the limit.
    /// A left-associative chain grows its height without recursing, so each operator checks the
    /// limit again as it pushes the expression so far one level down.
    fn nested(&mut self, min_power: u8) -> Result<(Expr, u32), Reported> {
        if self.depth >= NESTING_LIMIT {
            let range = self.current().map_or(self.eof, |t| t.range);
            return Err(self.too_deep(range));
        }
        self.depth += 1;
        let result = self.operators(min_power);
        self.depth -= 1;
        result
    }

    fn operators(&mut self, min_power: u8) -> Result<(Expr, u32), Reported> {
        let (mut left, mut height) = if self.at(Keyword::Not) && min_power < TERM_POWER {
            self.not(UnaryOp::Not)?
        } else if self.at(Keyword::Exists) && min_power < TERM_POWER {
            self.not(UnaryOp::Exists)?
        } else if self.at(Keyword::Cast) && min_power < TERM_POWER {
            self.cast()?
        } else if let Some(prefix) = self.duration_between_prefix()
            && min_power < TERM_POWER
        {
            self.duration_between(prefix)?
        } else {
            // Member suffixes, and the alias that makes a term a query's source, are read here
            // rather than in `term`, which would add a frame to every level of nesting.
            self.queries_allowed = min_power < TERM_POWER;
            let term = self.term()?;
            self.members(term, min_power)?
        };
        while let Some(token) = self.current() {
            match self.suffix(left, token, min_power)? {
                Step::Stop(expr) => return Ok((expr, height)),
                Step::Applied(expr, other_height) => {
                    left = expr;
                    height = height.max(other_height) + 1;
                }
            }
            if self.depth - 1 + height > NESTING_LIMIT {
                return Err(self.too_deep(token.range));
            }
        }
        Ok((left, height))
    }

    /// Whether `[duration in] <precisions> between` or `difference in <precisions> between`
    /// comes next: its length in tokens, and whether it is a difference.
    fn duration_between_prefix(&self) -> Option<(usize, bool)> {
        let (skip, difference) = if self.at(Keyword::Duration) {
            (2, false)
        } else if self.at(Keyword::Difference) {
            (2, true)
        } else {
            (0, false)
        };
        let introduced = skip == 0 || self.peek_kind(1) == Some(TokenKind::Keyword(Keyword::In));
        let plural = self
            .peek_kind(skip)
            .and_then(precision)
            .is_some_and(|(_, plural)| plural);
        let between = self.peek_kind(skip + 1) == Some(TokenKind::Keyword(Keyword::Between));
        (introduced && plural && between).then_some((skip + 2, difference))
    }

    /// `[duration in] <precisions> between <low> and <high>`, or with `difference in`, whose
    /// bounds are terms, as for `between`.
    #[inline(never)]
    fn duration_between(
        &mut self,
        (tokens, difference): (usize, bool),
    ) -> Result<(Expr, u32), Reported> {
        let start = self.current().map_or(self.eof, |t| t.range);
        let precision = self
            .peek_kind(tokens - 2)
            .and_then(precision)
            .map(|(precision, _)| precision)
            .ok_or_else(|| self.internal())?;
        self.pos += tokens;
        let (low, low_height) = self.nested(TERM_POWER)?;
        if !self.at(Keyword::And) {
            // The bound is a term, and every term-tier suffix is parsed, so only `and` may
            // follow it.
            return Err(self.unexpected("`and`"));
        }
        self.pos += 1;
        let (high, high_height) = self.nested(TERM_POWER)?;
        let node = DurationBetween {
            precision,
            difference,
            range: start.cover(high.range()),
            low,
            high,
        };
        Ok((
            Expr::DurationBetween(Box::new(node)),
            low_height.max(high_height) + 1,
        ))
    }

    /// A prefix `not` or `exists` and its operand, which the grammar ranks alike.
    #[inline(never)]
    fn not(&mut self, op: UnaryOp) -> Result<(Expr, u32), Reported> {
        let start = self.bump_range();
        let (operand, height) = self.nested(NOT_POWER)?;
        let range = start.cover(operand.range());
        let unary = Unary { op, operand, range };
        Ok((Expr::Unary(Box::new(unary)), height + 1))
    }

    /// `cast <operand> as <type>`, a strict `as`. The operand takes the `is` suffix and
    /// term-tier operators, so the `as` that follows is this cast's.
    #[inline(never)]
    fn cast(&mut self) -> Result<(Expr, u32), Reported> {
        let start = self.bump_range();
        let (operand, height) = self.nested(AS_POWER + 1)?;
        if !self.at(Keyword::As) {
            return Err(self.after_expression("`as`"));
        }
        self.pos += 1;
        let type_spec = self.type_spec()?;
        let range = start.cover(type_spec.range());
        let cast = AsType {
            operand,
            type_spec,
            strict: true,
            range,
        };
        Ok((Expr::As(Box::new(cast)), height + 1))
    }

    /// `convert <operand> to (<type> | <unit>)`. A unit is a string or a calendar-duration
    /// keyword.
    #[inline(never)]
    fn convert(&mut self) -> Result<(Expr, u32), Reported> {
        let start = self.bump_range();
        let (operand, height) = self.nested(0)?;
        if !self.at(Keyword::To) {
            return Err(self.after_expression("`to`"));
        }
        self.pos += 1;
        let target = match self.unit() {
            Some(unit) => ConvertTarget::Unit(unit),
            None => ConvertTarget::Type(self.type_spec()?),
        };
        let end = match &target {
            ConvertTarget::Type(spec) => spec.range(),
            ConvertTarget::Unit(unit) => unit.text.range,
        };
        let convert = Convert {
            operand,
            target,
            range: start.cover(end),
        };
        Ok((Expr::Convert(Box::new(convert)), height + 1))
    }

    /// The unit here, consumed, if there is one: a string or a calendar-duration keyword.
    fn unit(&mut self) -> Option<Unit> {
        let token = self.current()?;
        let keyword = is_calendar_unit(token.kind);
        if !keyword && token.kind != TokenKind::String {
            return None;
        }
        self.pos += 1;
        Some(Unit {
            text: self.text_of(token),
            keyword,
        })
    }

    /// The number `token`, consumed, and its unit, if any: a Quantity, or a Ratio term.
    fn quantity(&mut self, token: Token) -> QuantityLiteral {
        self.pos += 1;
        let unit = self.unit();
        QuantityLiteral {
            value: token.range.slice(self.text).to_owned(),
            value_range: token.range,
            range: unit
                .as_ref()
                .map_or(token.range, |unit| token.range.cover(unit.text.range)),
            unit,
        }
    }

    /// A number: a Quantity when a unit follows, a Ratio when `:` follows, else an Integer or a
    /// Decimal. Out of line, so the recursion through `term` stays small.
    #[inline(never)]
    fn number(&mut self, token: Token) -> Result<(Expr, u32), Reported> {
        self.number_literal(token, true)
    }

    /// A number literal at `token`: a Ratio too when `ratio` allows one.
    fn number_literal(&mut self, token: Token, ratio: bool) -> Result<(Expr, u32), Reported> {
        let numerator = self.quantity(token);
        let kind = if ratio && self.at_punct(Punct::Colon) {
            self.pos += 1;
            let denominator = match self.current() {
                Some(token) if token.kind == TokenKind::Number => self.quantity(token),
                _ => return Err(self.unexpected("a number")),
            };
            LiteralKind::Ratio(Box::new([numerator, denominator]))
        } else if numerator.unit.is_some() {
            LiteralKind::Quantity(Box::new(numerator))
        } else if numerator.value.contains('.') {
            LiteralKind::Decimal(numerator.value)
        } else {
            LiteralKind::Integer(numerator.value)
        };
        let range = match &kind {
            LiteralKind::Ratio(terms) => terms[0].range.cover(terms[1].range),
            LiteralKind::Quantity(quantity) => quantity.range,
            _ => token.range,
        };
        Ok((Expr::Literal(Literal { kind, range }), 1))
    }

    /// Applies the suffix or binary operator at `token` to `left`, if one binds at least as
    /// tightly as `min_power`. Out of line, so the recursion through `operators` stays small.
    #[inline(never)]
    fn suffix(&mut self, left: Expr, token: Token, min_power: u8) -> Result<Step, Reported> {
        if token.kind == TokenKind::Keyword(Keyword::Is) && IS_POWER >= min_power {
            Ok(Step::Applied(self.is_suffix(left)?, 0))
        } else if token.kind == TokenKind::Keyword(Keyword::As) && AS_POWER >= min_power {
            Ok(Step::Applied(self.as_suffix(left)?, 0))
        } else if self.at_between() && BETWEEN_POWER >= min_power {
            let (between, bounds_height) = self.between_suffix(left)?;
            Ok(Step::Applied(between, bounds_height))
        } else if TIMING_POWER >= min_power && self.at_timing_phrase() {
            let (timing, right_height) = self.timing_suffix(left)?;
            Ok(Step::Applied(timing, right_height))
        } else if let Some((op, left_power, right_power)) = binary_operator(token.kind)
            && left_power >= min_power
            && (left_power < TERM_POWER || is_term(&left))
        {
            let tilde_contains =
                if op == BinaryOp::Equivalent && self.version == LanguageVersion::V1_5 {
                    self.tilde_membership(token)?
                } else {
                    None
                };
            self.pos += 1;
            let precision = if matches!(
                op,
                BinaryOp::In
                    | BinaryOp::Contains
                    | BinaryOp::EquivalentIn
                    | BinaryOp::EquivalentContains
            ) {
                self.precision_of()
            } else {
                None
            };
            let modifier = if matches!(op, BinaryOp::Union | BinaryOp::Intersect | BinaryOp::Except)
            {
                self.set_modifier(token)?
            } else {
                None
            };
            let (right, right_height) = self.nested(right_power)?;
            let range = left.range().cover(right.range());
            let binary = Expr::Binary(Box::new(Binary {
                op,
                tilde_contains,
                left,
                right,
                precision,
                modifier,
                range,
            }));
            Ok(Step::Applied(binary, right_height))
        } else {
            Ok(Step::Stop(left))
        }
    }

    /// The `all` or `all ordered` after the set operator `operator`, consumed (CQL 2.0).
    ///
    /// `all` and `ordered` are reserved words, which an unqualified call cannot name either, so
    /// neither can start the right operand. Before 2.0, `all` here is a version Diagnostic. An
    /// `ordered` before `all`, or a second modifier, is misplaced.
    // spec: 09-b-cqlreference#union-1, 04-logicalspecification#union
    #[inline(never)]
    fn set_modifier(
        &mut self,
        operator: Token,
    ) -> Result<Option<(SetModifier, TextRange)>, Reported> {
        let Some(first) = self.current() else {
            return Ok(None);
        };
        let is_all = first.kind == TokenKind::Keyword(Keyword::All);
        if self.version == LanguageVersion::V1_5 {
            // `ordered` is a plain identifier before 2.0, but no 1.5 expression continues
            // `ordered all`.
            let ordered = |token: &Token| {
                token.kind == TokenKind::Identifier && token.range.slice(self.text) == "ordered"
            };
            let next = self.tokens.get(self.pos + 1).copied();
            if ordered(&first)
                && next.is_some_and(|next| next.kind == TokenKind::Keyword(Keyword::All))
            {
                return Err(self.misplaced_set_modifier(operator, false));
            }
            if !is_all {
                return Ok(None);
            }
            let range = match next {
                Some(next) if ordered(&next) => first.range.cover(next.range),
                _ => first.range,
            };
            return Err(self.language_version_required(range, "the `all` set operator modifier"));
        }
        let modifier = if is_all {
            self.pos += 1;
            let modifier = match self.current() {
                Some(ordered) if ordered.kind == TokenKind::Keyword(Keyword::Ordered) => {
                    self.pos += 1;
                    (SetModifier::AllOrdered, first.range.cover(ordered.range))
                }
                _ => (SetModifier::All, first.range),
            };
            Some(modifier)
        } else {
            None
        };
        if self.at(Keyword::All) || self.at(Keyword::Ordered) {
            return Err(self.misplaced_set_modifier(operator, modifier.is_some()));
        }
        Ok(modifier)
    }

    /// Reports a set operator modifier out of order (`ordered all`, `ordered` alone) or
    /// repeated (`all all`), at the misplaced word.
    #[cold]
    #[inline(never)]
    fn misplaced_set_modifier(&mut self, operator: Token, after_modifier: bool) -> Reported {
        let range = self.current().map_or(self.eof, |token| token.range);
        let operator = operator.range.slice(self.text);
        let message = if after_modifier {
            format!("`{operator}` takes `all` at most once, optionally followed by `ordered`")
        } else {
            format!("`ordered` must follow `all`: write `{operator} all ordered`")
        };
        self.diagnostics.push(Diagnostic::error(
            Code::UnexpectedToken,
            range.in_source(self.source),
            message,
        ));
        Reported
    }

    /// In 1.5 `in` cannot be a reference. `contains` can be, so let the ordinary
    /// parse proceed unless a list selector rules out the 1.5 instance selector.
    /// Remember an ambiguous call, query source, indexer or signed operand for checking.
    #[inline(never)]
    fn tilde_membership(&mut self, tilde: Token) -> Result<Option<TextRange>, Reported> {
        let Some(next) = self.tokens.get(self.pos + 1).copied() else {
            return Ok(None);
        };
        if next.range.start != tilde.range.end {
            return Ok(None);
        }
        let range = tilde.range.cover(next.range);
        match next.kind {
            TokenKind::Keyword(Keyword::In) => {
                Err(self.language_version_required(range, "the `~in` operator"))
            }
            TokenKind::Keyword(Keyword::Contains) => match self.peek_kind(2) {
                Some(TokenKind::Punct(Punct::LBrace)) if !self.at_tuple_body(3) => {
                    Err(self.language_version_required(range, "the `~contains` operator"))
                }
                Some(TokenKind::Punct(
                    Punct::LParen | Punct::LBracket | Punct::Plus | Punct::Minus,
                )) => Ok(Some(range)),
                kind if is_identifier(kind) => Ok(Some(range)),
                _ => Ok(None),
            },
            _ => Ok(None),
        }
    }

    /// If an operand after `~contains` broke the 1.5 parse, point at the 2.0 operator.
    /// A name may already have been consumed as a query alias before a call or a
    /// term-tier operator made that reading impossible, as in `~contains Abs(x)`.
    fn tilde_contains_failed(&mut self) -> Option<Reported> {
        if self.version != LanguageVersion::V1_5 {
            return None;
        }
        let before = self.tokens.get(..self.pos)?;
        let prefix = match self.current()?.kind {
            TokenKind::Punct(Punct::Percent | Punct::This | Punct::Index | Punct::Total)
            | TokenKind::Number
            | TokenKind::LongNumber
            | TokenKind::String
            | TokenKind::Date
            | TokenKind::DateTime
            | TokenKind::Time => before,
            TokenKind::Keyword(k) if !Self::starts_declaration(k) => before,
            kind if matches!(
                kind,
                TokenKind::Punct(Punct::LParen | Punct::LBracket | Punct::Dot)
            ) || binary_operator(kind).is_some_and(|(_, power, _)| power >= TERM_POWER) =>
            {
                let (alias, prefix) = before.split_last()?;
                is_identifier(Some(alias.kind)).then_some(prefix)?
            }
            _ => return None,
        };
        let [.., tilde, word] = prefix else {
            return None;
        };
        if tilde.kind != TokenKind::Punct(Punct::Tilde)
            || word.kind != TokenKind::Keyword(Keyword::Contains)
            || tilde.range.end != word.range.start
        {
            return None;
        }
        Some(
            self.language_version_required(
                tilde.range.cover(word.range),
                "the `~contains` operator",
            ),
        )
    }

    /// Reports `what`, which only CQL 2.0 has, under an earlier Language Version (ADR 0010).
    #[cold]
    #[inline(never)]
    fn language_version_required(&mut self, range: TextRange, what: &str) -> Reported {
        self.diagnostics.push(Diagnostic::version_required(
            range.in_source(self.source),
            what,
            self.version,
            LanguageVersion::V2_0,
        ));
        Reported
    }

    /// Whether a timing phrase starts here. After an operand, `starts`, `ends`, `meets`, and
    /// `overlaps` always do; `occurs` only before a relation.
    fn at_timing_phrase(&self) -> bool {
        use Keyword as K;
        let keyword = |keyword| self.peek_kind(0) == Some(TokenKind::Keyword(keyword));
        keyword(K::Starts)
            || keyword(K::Ends)
            || keyword(K::Meets)
            || keyword(K::Overlaps)
            || self.at_relation(usize::from(keyword(K::Occurs)))
    }

    /// Whether the relation of a timing phrase, after any `starts`, `ends`, or `occurs`, starts
    /// `ahead` tokens on: `same`, an inclusion, `within`, or a `before`/`after` with any offset.
    fn at_relation(&self, skip: usize) -> bool {
        use Keyword as K;
        let kind = |ahead| self.peek_kind(ahead);
        let keyword = |ahead, keyword| kind(ahead) == Some(TokenKind::Keyword(keyword));
        let relationship = |ahead| {
            keyword(ahead, K::Before) || keyword(ahead, K::After) || keyword(ahead, K::OnOr)
        };
        let inclusion = |ahead| {
            keyword(ahead, K::Includes)
                || keyword(ahead, K::IncludedIn)
                || keyword(ahead, K::During)
                || keyword(ahead, K::Within)
        };
        if keyword(skip, K::Same)
            || inclusion(skip)
            || keyword(skip, K::Properly) && inclusion(skip + 1)
            || relationship(skip)
            || keyword(skip, K::LessThan)
            || keyword(skip, K::MoreThan)
        {
            return true;
        }
        if kind(skip) != Some(TokenKind::Number) {
            return false;
        }
        // `<quantity> [or more | or less] before`, where the unit is optional.
        let mut at = skip + 1;
        if kind(at).is_some_and(|k| is_calendar_unit(k) || k == TokenKind::String) {
            at += 1;
        }
        if keyword(at, K::OrMore) || keyword(at, K::OrLess) {
            at += 1;
        }
        relationship(at)
    }

    /// `<left> <phrase> <right>` for every timing phrase (the grammar's `intervalOperatorPhrase`),
    /// with the right operand's height.
    #[inline(never)]
    fn timing_suffix(&mut self, left: Expr) -> Result<(Expr, u32), Reported> {
        use Keyword as K;
        let phrase_start = self.current().map_or(self.eof, |t| t.range);
        if let Some(phrase) = self.whole_phrase(phrase_start) {
            return self.timing_right(left, phrase);
        }
        let bound = |parser: &mut Self, start: K, end: K, occurs: bool| {
            let found = match parser.current()?.kind {
                TokenKind::Keyword(k) if k == start => PhraseBound::Start,
                TokenKind::Keyword(k) if k == end => PhraseBound::End,
                TokenKind::Keyword(K::Occurs) if occurs => PhraseBound::Occurs,
                _ => return None,
            };
            Some((found, parser.bump_range()))
        };
        let left_bound = bound(self, K::Starts, K::Ends, true);
        let mut precision = None;
        let relation = if let Some((relation, at)) = self.inclusion(left_bound.is_some())? {
            precision = at;
            relation
        } else if self.at(K::Within) || self.at(K::Properly) {
            let proper = self.at(K::Properly);
            self.pos += 1 + usize::from(proper);
            let quantity = match self.current() {
                Some(token) if token.kind == TokenKind::Number => self.quantity(token),
                _ => return Err(self.unexpected("a quantity")),
            };
            if !self.at(K::Of) {
                return Err(self.unexpected("`of`"));
            }
            self.pos += 1;
            Relation::Within { proper, quantity }
        } else if self.at(K::Same) {
            self.pos += 1;
            precision = self.singular_precision();
            let relation = match self.peek_kind(0) {
                Some(TokenKind::Keyword(K::As)) => SameRelation::As,
                Some(TokenKind::Keyword(K::OrBefore)) => SameRelation::OrBefore,
                Some(TokenKind::Keyword(K::OrAfter)) => SameRelation::OrAfter,
                _ => return Err(self.unexpected("`as`, `or before`, or `or after`")),
            };
            self.pos += 1;
            Relation::Same(relation)
        } else {
            let offset = self.quantity_offset()?;
            let mut inclusive = self.at(K::OnOr);
            if inclusive {
                self.pos += 1;
            }
            let before = match self.peek_kind(0) {
                Some(TokenKind::Keyword(K::Before)) => true,
                Some(TokenKind::Keyword(K::After)) => false,
                _ => return Err(self.unexpected("`before` or `after`")),
            };
            self.pos += 1;
            if !inclusive && self.at(K::OrOn) {
                inclusive = true;
                self.pos += 1;
            }
            precision = self.precision_of();
            Relation::BeforeOrAfter {
                before,
                inclusive,
                offset,
            }
        };
        // `start of X` is the right operand, not the phrase's `start`; `included in` and `during`
        // take no `start` or `end`.
        let right_bound = if self.peek_kind(1) == Some(TokenKind::Keyword(K::Of))
            || matches!(relation, Relation::IncludedIn { .. })
        {
            None
        } else {
            bound(self, K::Start, K::End, false)
        };
        let phrase = TimingPhrase {
            left_bound,
            relation,
            precision,
            right_bound,
            range: phrase_start.cover(self.previous_range(phrase_start)),
        };
        self.timing_right(left, phrase)
    }

    /// A phrase that is one keyword and an optional precision, consumed, if one is here:
    /// `meets` or `overlaps`, optionally `before` or `after`, or `starts` or `ends` with no
    /// relation after it.
    fn whole_phrase(&mut self, phrase_start: TextRange) -> Option<TimingPhrase> {
        use Keyword as K;
        let mut relation = match self.peek_kind(0) {
            Some(TokenKind::Keyword(K::Meets)) => Relation::Meets(None),
            Some(TokenKind::Keyword(K::Overlaps)) => Relation::Overlaps(None),
            Some(TokenKind::Keyword(K::Starts)) if !self.at_relation(1) => Relation::Starts,
            Some(TokenKind::Keyword(K::Ends)) if !self.at_relation(1) => Relation::Ends,
            _ => return None,
        };
        self.pos += 1;
        if let Relation::Meets(side) | Relation::Overlaps(side) = &mut relation {
            *side = match self.peek_kind(0) {
                Some(TokenKind::Keyword(K::Before)) => Some(Side::Before),
                Some(TokenKind::Keyword(K::After)) => Some(Side::After),
                _ => None,
            };
            if side.is_some() {
                self.pos += 1;
            }
        }
        let precision = self.precision_of();
        Some(TimingPhrase {
            left_bound: None,
            relation,
            precision,
            right_bound: None,
            range: phrase_start.cover(self.previous_range(phrase_start)),
        })
    }

    /// The range of the token just consumed, or `fallback` at the start.
    fn previous_range(&self, fallback: TextRange) -> TextRange {
        self.pos
            .checked_sub(1)
            .and_then(|at| self.tokens.get(at))
            .map_or(fallback, |t| t.range)
    }

    /// The right operand of a timing phrase, and the timing expression of `left`, `phrase`, and
    /// it, with the right operand's height.
    fn timing_right(&mut self, left: Expr, phrase: TimingPhrase) -> Result<(Expr, u32), Reported> {
        let (right, right_height) = self.nested(TIMING_POWER + 1)?;
        let timing = Timing {
            range: left.range().cover(right.range()),
            left,
            phrase,
            right,
        };
        Ok((Expr::Timing(Box::new(timing)), right_height))
    }

    /// `<precision> of`, consumed, if it is here: the grammar's `dateTimePrecisionSpecifier`.
    fn precision_of(&mut self) -> Option<(Precision, TextRange)> {
        if self.peek_kind(1) != Some(TokenKind::Keyword(Keyword::Of)) {
            return None;
        }
        let precision = self.singular_precision()?;
        self.pos += 1;
        Some(precision)
    }

    /// `[properly] includes`, `[properly] included in`, or `[properly] during`, then an optional
    /// `<precision> of`, consumed, if one is here. Only `included in` and `during` may follow
    /// `starts`, `ends`, or `occurs`, which `bounded` says came first.
    #[expect(
        clippy::type_complexity,
        reason = "the relation and its precision, if the phrase is here"
    )]
    fn inclusion(
        &mut self,
        bounded: bool,
    ) -> Result<Option<(Relation, Option<(Precision, TextRange)>)>, Reported> {
        use Keyword as K;
        let proper = self.at(K::Properly);
        let includes = match self.peek_kind(usize::from(proper)) {
            Some(TokenKind::Keyword(K::Includes)) => true,
            Some(TokenKind::Keyword(K::IncludedIn | K::During)) => false,
            _ => return Ok(None),
        };
        if includes && bounded {
            return Err(self.unexpected("`same`, `before`, `after`, `included in`, or `during`"));
        }
        self.pos += 1 + usize::from(proper);
        let precision = self.precision_of();
        let relation = if includes {
            Relation::Includes { proper }
        } else {
            Relation::IncludedIn { proper }
        };
        Ok(Some((relation, precision)))
    }

    /// The singular precision keyword here, consumed, if there is one.
    fn singular_precision(&mut self) -> Option<(Precision, TextRange)> {
        let token = self.current()?;
        match precision(token.kind) {
            Some((precision, false)) => Some((precision, self.bump_range())),
            _ => None,
        }
    }

    /// `<quantity> [or more | or less]` or `(more than | less than) <quantity>`, if here.
    fn quantity_offset(&mut self) -> Result<Option<QuantityOffset>, Reported> {
        let leading = match self.peek_kind(0) {
            Some(TokenKind::Keyword(Keyword::MoreThan)) => Some(OffsetQualifier::MoreThan),
            Some(TokenKind::Keyword(Keyword::LessThan)) => Some(OffsetQualifier::LessThan),
            _ => None,
        };
        let leading = leading.map(|qualifier| (qualifier, self.bump_range()));
        let token = match self.current() {
            Some(token) if token.kind == TokenKind::Number => token,
            _ if leading.is_some() => return Err(self.unexpected("a quantity")),
            _ => return Ok(None),
        };
        let quantity = self.quantity(token);
        let trailing = match self.peek_kind(0) {
            Some(TokenKind::Keyword(Keyword::OrMore)) if leading.is_none() => {
                Some((OffsetQualifier::OrMore, self.bump_range()))
            }
            Some(TokenKind::Keyword(Keyword::OrLess)) if leading.is_none() => {
                Some((OffsetQualifier::OrLess, self.bump_range()))
            }
            _ => None,
        };
        Ok(Some(QuantityOffset {
            quantity,
            qualifier: leading.or(trailing),
        }))
    }

    /// `<operand> is [not] (null | true | false)`, or `<operand> is <type>`.
    fn is_suffix(&mut self, operand: Expr) -> Result<Expr, Reported> {
        self.pos += 1;
        let negated = self.at(Keyword::Not);
        if negated {
            self.pos += 1;
        }
        let kind = match self.peek_kind(0) {
            Some(TokenKind::Keyword(Keyword::Null)) => TestKind::Null,
            Some(TokenKind::Keyword(Keyword::True)) => TestKind::True,
            Some(TokenKind::Keyword(Keyword::False)) => TestKind::False,
            _ if negated => return Err(self.unexpected("`null`, `true`, or `false`")),
            _ => {
                let type_spec = self.type_spec()?;
                return Ok(Expr::Is(Box::new(IsType {
                    range: operand.range().cover(type_spec.range()),
                    operand,
                    type_spec,
                })));
            }
        };
        let end = self.bump_range();
        Ok(Expr::Test(Box::new(Test {
            range: operand.range().cover(end),
            operand,
            kind,
            negated,
        })))
    }

    /// Whether `between` or `properly between` comes next.
    fn at_between(&self) -> bool {
        self.at(Keyword::Between)
            || (self.at(Keyword::Properly)
                && self.peek_kind(1) == Some(TokenKind::Keyword(Keyword::Between)))
    }

    /// `<operand> [properly] between <low> and <high>`, with the bounds' greatest height.
    fn between_suffix(&mut self, operand: Expr) -> Result<(Expr, u32), Reported> {
        let proper = self.at(Keyword::Properly);
        self.pos += if proper { 2 } else { 1 };
        let (low, low_height) = self.nested(TERM_POWER)?;
        if !self.at(Keyword::And) {
            // The bound is a term, and every term-tier suffix is parsed, so only `and` may
            // follow it.
            return Err(self.unexpected("`and`"));
        }
        self.pos += 1;
        let (high, high_height) = self.nested(TERM_POWER)?;
        let between = Between {
            range: operand.range().cover(high.range()),
            operand,
            low,
            high,
            proper,
        };
        Ok((
            Expr::Between(Box::new(between)),
            low_height.max(high_height),
        ))
    }

    /// `<operand> as <type>`.
    fn as_suffix(&mut self, operand: Expr) -> Result<Expr, Reported> {
        self.pos += 1;
        let type_spec = self.type_spec()?;
        Ok(Expr::As(Box::new(AsType {
            range: operand.range().cover(type_spec.range()),
            operand,
            type_spec,
            strict: false,
        })))
    }

    fn too_deep(&mut self, range: TextRange) -> Reported {
        self.diagnostics.push(
            Diagnostic::error(
                Code::NestingTooDeep,
                range.in_source(self.source),
                format!("expressions may nest at most {NESTING_LIMIT} levels deep"),
            )
            .with_note("move part of this expression into its own definition"),
        );
        Reported
    }

    /// A term without its member suffixes, with its height in levels.
    fn term(&mut self) -> Result<(Expr, u32), Reported> {
        let Some(token) = self.current() else {
            return Err(self.unexpected("an expression"));
        };
        let literal = |kind| {
            Ok((
                Expr::Literal(Literal {
                    kind,
                    range: token.range,
                }),
                1,
            ))
        };
        let text = token.range.slice(self.text);
        if let Some(component) = component(token.kind)
            && self.peek_kind(1) == Some(TokenKind::Keyword(Keyword::From))
        {
            return self.component_from(component);
        }
        if let TokenKind::Keyword(keyword) = token.kind
            && let Some(term) = self.interval_term(keyword)
        {
            return term;
        }
        match token.kind {
            TokenKind::Keyword(Keyword::True) => {
                self.bump_then(literal(LiteralKind::Boolean(true)))
            }
            TokenKind::Keyword(Keyword::False) => {
                self.bump_then(literal(LiteralKind::Boolean(false)))
            }
            TokenKind::Keyword(Keyword::Null) => self.bump_then(literal(LiteralKind::Null)),
            TokenKind::Number => self.number(token),
            TokenKind::String => self.bump_then(literal(LiteralKind::String(unquote(text)))),
            TokenKind::Punct(Punct::LParen) => self.paren(),
            TokenKind::Identifier
            | TokenKind::QuotedIdentifier
            | TokenKind::DelimitedIdentifier => self.name(),
            TokenKind::Keyword(keyword) if keyword.is_referential() => {
                if Self::starts_declaration(keyword) && !self.reference_ends_definition() {
                    return Err(self.unexpected("an expression"));
                }
                let of = self.peek_kind(1) == Some(TokenKind::Keyword(Keyword::Of));
                let op = match keyword {
                    Keyword::Predecessor => UnaryOp::Predecessor,
                    Keyword::Successor => UnaryOp::Successor,
                    Keyword::Start => UnaryOp::Start,
                    Keyword::End => UnaryOp::End,
                    Keyword::Width => UnaryOp::Width,
                    _ => return self.name(),
                };
                if of { self.prefix(op, 2) } else { self.name() }
            }
            TokenKind::LongNumber => {
                let digits = text.trim_end_matches('L').to_owned();
                self.bump_then(literal(LiteralKind::Long(digits)))
            }
            TokenKind::Date | TokenKind::DateTime | TokenKind::Time => {
                let kind = match token.kind {
                    TokenKind::Date => TemporalKind::Date,
                    TokenKind::DateTime => TemporalKind::DateTime,
                    _ => TemporalKind::Time,
                };
                let temporal = temporal_literal(text, token.range, kind);
                self.bump_then(literal(LiteralKind::Temporal(Box::new(temporal))))
            }
            TokenKind::Punct(Punct::LBrace) => self.braces(),
            TokenKind::Keyword(Keyword::List)
                if matches!(
                    self.peek_kind(1),
                    Some(TokenKind::Punct(Punct::Less | Punct::LBrace))
                ) =>
            {
                self.list_selector()
            }
            TokenKind::Keyword(Keyword::Distinct) => self.aggregate(UnaryOp::Distinct),
            TokenKind::Keyword(Keyword::Flatten) => self.aggregate(UnaryOp::Flatten),
            TokenKind::Keyword(Keyword::Singleton)
                if self.peek_kind(1) == Some(TokenKind::Keyword(Keyword::From)) =>
            {
                self.prefix(UnaryOp::SingletonFrom, 2)
            }
            TokenKind::Keyword(Keyword::If) => self.if_then_else(),
            TokenKind::Keyword(Keyword::Case) => self.case(),
            TokenKind::Keyword(Keyword::Convert) => self.convert(),
            TokenKind::Keyword(Keyword::Minimum) => self.type_extent(false),
            TokenKind::Keyword(Keyword::Maximum) => self.type_extent(true),
            TokenKind::Punct(Punct::Minus) => self.prefix(UnaryOp::Negate, 1),
            TokenKind::Punct(Punct::Plus) => self.prefix(UnaryOp::Plus, 1),
            TokenKind::Keyword(keyword) if Self::starts_expression(keyword) => {
                self.keyword_term(keyword, token)
            }
            TokenKind::Punct(Punct::LBracket) => self.retrieve(),
            TokenKind::Punct(Punct::Percent | Punct::This | Punct::Index | Punct::Total) => {
                self.punct_term(token)
            }
            _ => Err(self.unexpected("an expression")),
        }
    }

    /// A prefix operator spelled with `tokens` tokens, then its operand.
    fn prefix(&mut self, op: UnaryOp, tokens: usize) -> Result<(Expr, u32), Reported> {
        let start = self.bump_range();
        self.pos += tokens - 1;
        let (operand, height) = self.nested(PREFIX_POWER)?;
        let unary = Unary {
            op,
            range: start.cover(operand.range()),
            operand,
        };
        Ok((Expr::Unary(Box::new(unary)), height + 1))
    }

    /// `distinct <operand>` or `flatten <operand>`, whose operand is a whole expression, as in
    /// the grammar's `aggregateExpressionTerm`: `distinct X union Y` is `distinct (X union Y)`.
    #[inline(never)]
    fn aggregate(&mut self, op: UnaryOp) -> Result<(Expr, u32), Reported> {
        let start = self.bump_range();
        let (operand, height) = self.nested(0)?;
        let unary = Unary {
            op,
            range: start.cover(operand.range()),
            operand,
        };
        Ok((Expr::Unary(Box::new(unary)), height + 1))
    }

    /// The interval term that `keyword` starts, if it starts one: an interval selector, `point
    /// from`, `duration in … of` or `difference in … of`, `expand`, or `collapse`.
    #[inline(never)]
    fn interval_term(&mut self, keyword: Keyword) -> Option<Result<(Expr, u32), Reported>> {
        let next = |ahead| self.peek_kind(ahead);
        Some(match keyword {
            Keyword::Interval
                if matches!(
                    next(1),
                    Some(TokenKind::Punct(Punct::LBracket | Punct::LParen))
                ) =>
            {
                self.interval_selector()
            }
            Keyword::Point if next(1) == Some(TokenKind::Keyword(Keyword::From)) => {
                self.prefix(UnaryOp::PointFrom, 2)
            }
            Keyword::Duration | Keyword::Difference
                if next(1) == Some(TokenKind::Keyword(Keyword::In))
                    && next(2)
                        .and_then(precision)
                        .is_some_and(|(_, plural)| plural)
                    && next(3) == Some(TokenKind::Keyword(Keyword::Of)) =>
            {
                self.duration_of(keyword == Keyword::Difference)
            }
            Keyword::Expand => self.set_aggregate(false),
            Keyword::Collapse => self.set_aggregate(true),
            _ => return None,
        })
    }

    /// `duration in <precisions> of <operand>` or `difference in <precisions> of <operand>`, whose
    /// operand, like a prefix operator's, is a term.
    #[inline(never)]
    fn duration_of(&mut self, difference: bool) -> Result<(Expr, u32), Reported> {
        let start = self.bump_range();
        let precision = self
            .peek_kind(1)
            .and_then(precision)
            .map(|(precision, _)| precision)
            .ok_or_else(|| self.internal())?;
        self.pos += 3;
        let (operand, height) = self.nested(PREFIX_POWER)?;
        let node = DurationOf {
            precision,
            difference,
            range: start.cover(operand.range()),
            operand,
        };
        Ok((Expr::DurationOf(Box::new(node)), height + 1))
    }

    /// `Interval[<low>, <high>]`, where `(` or `)` makes a bound open.
    #[inline(never)]
    fn interval_selector(&mut self) -> Result<(Expr, u32), Reported> {
        let start = self.bump_range();
        let low_closed = self.at_punct(Punct::LBracket);
        self.pos += 1;
        let (low, low_height) = self.nested(0)?;
        if !self.at_punct(Punct::Comma) {
            return Err(self.after_expression("`,`"));
        }
        self.pos += 1;
        let (high, high_height) = self.nested(0)?;
        let high_closed = match self.peek_kind(0) {
            Some(TokenKind::Punct(Punct::RBracket)) => true,
            Some(TokenKind::Punct(Punct::RParen)) => false,
            _ => return Err(self.after_expression("`]` or `)`")),
        };
        let close = self.bump_range();
        let node = IntervalSelector {
            low,
            low_closed,
            high,
            high_closed,
            range: start.cover(close),
        };
        Ok((
            Expr::Interval(Box::new(node)),
            low_height.max(high_height) + 1,
        ))
    }

    /// `expand <source> [per …]` or `collapse <source> [per …]`, whose source is a whole
    /// expression, as for `distinct`. `per` takes a singular precision keyword or an expression.
    #[inline(never)]
    fn set_aggregate(&mut self, collapse: bool) -> Result<(Expr, u32), Reported> {
        let start = self.bump_range();
        let (source, mut height) = self.nested(0)?;
        let mut end = source.range();
        let per = if self.at(Keyword::Per) {
            self.pos += 1;
            let keyword = self
                .current()
                .filter(|_| self.peek_kind(1) != Some(TokenKind::Keyword(Keyword::From)));
            if let Some((precision, range)) = keyword.and_then(|_| self.singular_precision()) {
                end = range;
                Some(Per::Precision(precision, range))
            } else {
                let (per, per_height) = self.nested(0)?;
                end = per.range();
                height = height.max(per_height);
                Some(Per::Expr(per))
            }
        } else {
            None
        };
        let node = SetAggregate {
            collapse,
            source,
            per,
            range: start.cover(end),
        };
        Ok((Expr::SetAggregate(Box::new(node)), height + 1))
    }

    /// `<component> from <operand>`, whose operand, like a prefix operator's, takes no binary
    /// operator: the grammar ranks `timeUnitExpressionTerm` above `^`, `*`, and `+`.
    #[inline(never)]
    fn component_from(&mut self, component: Component) -> Result<(Expr, u32), Reported> {
        let component_range = self.bump_range();
        self.pos += 1;
        let (operand, height) = self.nested(PREFIX_POWER)?;
        let node = ComponentFrom {
            component,
            component_range,
            range: component_range.cover(operand.range()),
            operand,
        };
        Ok((Expr::Component(Box::new(node)), height + 1))
    }

    /// `minimum <named type>` or `maximum <named type>`.
    fn type_extent(&mut self, maximum: bool) -> Result<(Expr, u32), Reported> {
        let start = self.bump_range();
        let type_name = self.qualified_name()?;
        let extent = TypeExtent {
            maximum,
            range: start.cover(type_name.range),
            type_name,
        };
        Ok((Expr::Extent(Box::new(extent)), 1))
    }

    /// Reserved words that can begin an expression term.
    fn starts_expression(keyword: Keyword) -> bool {
        use Keyword as K;
        matches!(
            keyword,
            K::Expand
                | K::Collapse
                | K::Cast
                | K::Convert
                | K::Minimum
                | K::Maximum
                | K::Interval
                | K::List
                | K::Tuple
                | K::Code
                | K::Concept
                | K::Duration
                | K::Difference
                | K::Singleton
                | K::Point
                | K::From
                | K::Year
                | K::Month
                | K::Week
                | K::Day
                | K::Hour
                | K::Minute
                | K::Second
                | K::Millisecond
        )
    }

    /// A reference to a definition, or a function call: `IDENTIFIER`, a quoted or delimited
    /// identifier, or a keyword identifier, then `( <args> )` for a call.
    fn name(&mut self) -> Result<(Expr, u32), Reported> {
        let token = self.current().ok_or_else(|| self.unexpected("a name"))?;
        self.pos += 1;
        let name = self.text_of(token);
        if self.at_punct(Punct::LBrace) {
            return self.instance_selector(name);
        }
        if !self.at_punct(Punct::LParen) {
            return Ok((Expr::Name(name), 1));
        }
        self.pos += 1;
        let (args, height, close) = self.comma_list(Punct::RParen, "`,` or `)`")?;
        let call = Call {
            range: token.range.cover(close),
            name,
            args,
        };
        Ok((Expr::Call(Box::new(call)), height + 1))
    }

    /// Expressions separated by `,` up to `close`, which is consumed: the expressions, their
    /// greatest height, and the range of `close`.
    fn comma_list(
        &mut self,
        close: Punct,
        expected: &str,
    ) -> Result<(Vec<Expr>, u32, TextRange), Reported> {
        let mut items = Vec::new();
        let mut height = 0;
        if !self.at_punct(close) {
            loop {
                let (item, item_height) = self.nested(0)?;
                items.push(item);
                height = height.max(item_height);
                if self.at_punct(Punct::Comma) {
                    self.pos += 1;
                } else if self.at_punct(close) {
                    break;
                } else {
                    return Err(self.after_expression(expected));
                }
            }
        }
        Ok((items, height, self.bump_range()))
    }

    /// `[List[<T>]] { <element>, ... }`.
    #[inline(never)]
    fn list_selector(&mut self) -> Result<(Expr, u32), Reported> {
        let start = self.current().map_or(self.eof, |t| t.range);
        let element_type = if !self.at(Keyword::List) {
            None
        } else if self.peek_kind(1) == Some(TokenKind::Punct(Punct::Less)) {
            match self.type_spec()? {
                TypeSpec::List(element, _) => Some(*element),
                TypeSpec::Named(_)
                | TypeSpec::Interval(..)
                | TypeSpec::Tuple(..)
                | TypeSpec::Choice(..) => return Err(self.internal()),
            }
        } else {
            self.pos += 1;
            None
        };
        if !self.at_punct(Punct::LBrace) {
            return Err(self.unexpected("`{`"));
        }
        self.pos += 1;
        let (elements, height, close) = self.comma_list(Punct::RBrace, "`,` or `}`")?;
        let list = ListSelector {
            element_type,
            elements,
            range: start.cover(close),
        };
        Ok((Expr::List(Box::new(list)), height + 1))
    }

    /// The expression after a keyword such as `then`, which must come next.
    fn keyword_then_expression(
        &mut self,
        keyword: Keyword,
        expected: &str,
    ) -> Result<(Expr, u32), Reported> {
        if !self.at(keyword) {
            return Err(self.after_expression(expected));
        }
        self.pos += 1;
        self.nested(0)
    }

    /// `if <condition> then <then> else <otherwise>`, with a greedy `else` branch.
    fn if_then_else(&mut self) -> Result<(Expr, u32), Reported> {
        let start = self.bump_range();
        let (condition, condition_height) = self.nested(0)?;
        let (then, then_height) = self.keyword_then_expression(Keyword::Then, "`then`")?;
        let (otherwise, else_height) = self.keyword_then_expression(Keyword::Else, "`else`")?;
        let node = If {
            range: start.cover(otherwise.range()),
            condition,
            then,
            otherwise,
        };
        let height = condition_height.max(then_height).max(else_height);
        Ok((Expr::If(Box::new(node)), height + 1))
    }

    /// `case [<comparand>] (when <when> then <then>)+ else <otherwise> end`.
    fn case(&mut self) -> Result<(Expr, u32), Reported> {
        let start = self.bump_range();
        let mut height = 0;
        let comparand = if self.at(Keyword::When) {
            None
        } else {
            let (comparand, comparand_height) = self.nested(0)?;
            height = comparand_height;
            Some(comparand)
        };
        let mut items = Vec::new();
        while self.at(Keyword::When) || items.is_empty() {
            let when_start = self.current().map_or(self.eof, |t| t.range);
            let (when, when_height) = self.keyword_then_expression(Keyword::When, "`when`")?;
            let (then, then_height) = self.keyword_then_expression(Keyword::Then, "`then`")?;
            height = height.max(when_height).max(then_height);
            items.push(CaseItem {
                range: when_start.cover(then.range()),
                when,
                then,
            });
        }
        let (otherwise, else_height) =
            self.keyword_then_expression(Keyword::Else, "`when` or `else`")?;
        if !self.at(Keyword::End) {
            return Err(self.after_expression("`end`"));
        }
        let end = self.bump_range();
        let node = Case {
            comparand,
            items,
            otherwise,
            range: start.cover(end),
        };
        Ok((Expr::Case(Box::new(node)), height.max(else_height) + 1))
    }

    /// Whether the tokens from `ahead` on start the body of a tuple selector: `:` then `}`, or
    /// a name then `:`.
    fn at_tuple_body(&self, ahead: usize) -> bool {
        let name = match self.peek_kind(ahead) {
            Some(TokenKind::Punct(Punct::Colon)) => {
                return self.peek_kind(ahead + 1) == Some(TokenKind::Punct(Punct::RBrace));
            }
            Some(TokenKind::Keyword(keyword)) => keyword.is_referential(),
            kind => is_identifier(kind),
        };
        name && self.peek_kind(ahead + 1) == Some(TokenKind::Punct(Punct::Colon))
    }

    /// `{ … }`: a tuple selector when a name and `:`, or `:` and `}`, come first, else a list
    /// selector. Out of line, as are [`Self::keyword_term`] and [`Self::punct_term`], so these
    /// terms add nothing to the frame of every level of nesting.
    #[inline(never)]
    fn braces(&mut self) -> Result<(Expr, u32), Reported> {
        if self.at_tuple_body(1) {
            self.tuple_selector()
        } else {
            self.list_selector()
        }
    }

    /// A term starting with `keyword`, at `token`, that no identifier-like term starts with: a
    /// query at `from`, `Tuple { … }`, the empty Concept selector `Concept { }`, or an instance
    /// selector whose type name is a keyword (`Code { … }` or `Concept { … }`).
    #[inline(never)]
    fn keyword_term(&mut self, keyword: Keyword, token: Token) -> Result<(Expr, u32), Reported> {
        let brace = self.peek_kind(1) == Some(TokenKind::Punct(Punct::LBrace));
        match keyword {
            Keyword::From if self.queries_allowed => self.query(None),
            Keyword::Tuple if brace => self.tuple_selector(),
            Keyword::Concept
                if brace && self.peek_kind(2) == Some(TokenKind::Punct(Punct::RBrace)) =>
            {
                self.empty_concept(token.range)
            }
            Keyword::Code | Keyword::Concept if brace => self.name(),
            _ => Err(self.unsupported(token.range, "this expression")),
        }
    }

    /// `$this`, `$index`, or `$total`, at `token`; any other punctuation that starts a term is
    /// valid CQL Elmforge does not compile yet.
    #[inline(never)]
    fn punct_term(&mut self, token: Token) -> Result<(Expr, u32), Reported> {
        let special = match token.kind {
            TokenKind::Punct(Punct::This) => Special::This,
            TokenKind::Punct(Punct::Index) => Special::Index,
            TokenKind::Punct(Punct::Total) => Special::Total,
            _ => return Err(self.unsupported(token.range, "this expression")),
        };
        self.bump_then(Ok((Expr::Special(special, token.range), 1)))
    }

    /// `[<type>]`, `[<type>: <terminology>]`, or `[<type>: <path> <comparator> <terminology>]`, each
    /// with `<context> ->` before the type or without. This frame is on the path of every nested retrieve, so all but the recursion is out of line.
    #[inline(never)]
    fn retrieve(&mut self) -> Result<(Expr, u32), Reported> {
        let mut head = self.retrieve_head()?;
        if head.filtered && !self.terminology_keyword(&mut head) {
            let terminology = self.nested(0);
            return self.finish_retrieve(head, Some(terminology));
        }
        self.finish_retrieve(head, None)
    }

    /// A retrieve up to its terminology.
    #[inline(never)]
    fn retrieve_head(&mut self) -> Result<Box<RetrieveHead>, Reported> {
        if !self.queries_allowed {
            return Err(self.unexpected("a term, where a retrieve needs parentheses"));
        }
        let start = self.bump_range();
        let context = self.related_context()?;
        let type_name = self.type_name()?;
        let filtered = self.at_punct(Punct::Colon);
        let (path, tilde_contains) = if filtered {
            self.pos += 1;
            self.code_path()?
        } else {
            (None, None)
        };
        Ok(Box::new(RetrieveHead {
            start,
            context,
            type_name,
            path,
            tilde_contains,
            filtered,
            terminology: None,
        }))
    }

    /// `<context> ->`, if one is here: a qualified identifier, with its height.
    fn related_context(&mut self) -> Result<Option<(Expr, u32)>, Reported> {
        let mut arrow = 1;
        while self.peek_kind(arrow) == Some(TokenKind::Punct(Punct::Dot)) {
            arrow += 2;
        }
        if self.peek_kind(arrow) != Some(TokenKind::Punct(Punct::Arrow)) {
            return Ok(None);
        }
        let mut context = Expr::Name(self.referential_name("a name")?);
        let mut height = 1;
        while self.at_punct(Punct::Dot) {
            let dot = self.bump_range();
            if self.depth + height >= NESTING_LIMIT {
                return Err(self.too_deep(dot));
            }
            let name = self.referential_name("a name")?;
            height += 1;
            context = Expr::Member(Box::new(Member {
                range: context.range().cover(name.range),
                receiver: context,
                name,
                args: None,
            }));
        }
        self.pos += 1;
        Ok(Some((context, height)))
    }

    /// A retrieve from its `]`, with the `terminology` that `head` does not have yet.
    #[inline(never)]
    fn finish_retrieve(
        &mut self,
        mut head: Box<RetrieveHead>,
        terminology: Option<Result<(Expr, u32), Reported>>,
    ) -> Result<(Expr, u32), Reported> {
        if let Some(terminology) = terminology {
            head.terminology = Some(terminology?);
        }
        if !self.at_punct(Punct::RBracket) {
            return Err(if head.filtered {
                self.after_expression("`]`")
            } else {
                self.unexpected("`:` or `]`")
            });
        }
        let range = head.start.cover(self.bump_range());
        let path = head.path;
        let tilde_contains = head.tilde_contains;
        let mut below = 0;
        let context = head.context.map(|(context, height)| {
            below = height;
            context
        });
        let filter = head.terminology.map(|(terminology, height)| {
            below = below.max(height);
            TerminologyFilter {
                path,
                terminology,
                tilde_contains,
            }
        });
        let retrieve = Retrieve {
            context,
            type_name: head.type_name,
            filter,
            range,
        };
        Ok((Expr::Retrieve(Box::new(retrieve)), below + 1))
    }

    /// Takes a terminology that is a name alone, and returns whether it is. It may be any keyword
    /// identifier, even one that starts a declaration.
    #[inline(never)]
    fn terminology_keyword(&mut self, head: &mut RetrieveHead) -> bool {
        let Some(token) = self.current() else {
            return false;
        };
        let named = matches!(token.kind, TokenKind::Keyword(keyword) if keyword.is_referential())
            && self.peek_kind(1) == Some(TokenKind::Punct(Punct::RBracket));
        if named {
            self.pos += 1;
            head.terminology = Some((Expr::Name(self.text_of(token)), 1));
        }
        named
    }

    /// The code path and comparator here, consumed, if there are both: `code in`, `a.b ~`, or
    /// `a[0] =`, and under 2.0 also `contains`, `~in`, or `~contains`. Without them, the
    /// terminology starts here. `a in day of b` is an expression.
    ///
    /// Under 1.5, `~in` after a path is a version error, and a `~contains` that the 1.5 grammar
    /// can still read as `~` before a name comes back for the checker to decide (ADR 0010).
    fn code_path(&mut self) -> Result<(Option<ComparedPath>, Option<TextRange>), Reported> {
        let start = self.pos;
        let mut tilde_contains = None;
        let mut path = None;
        if let Some(steps) = self.code_path_steps()
            && let Some(token) = self.current()
        {
            let comparator = match token.kind {
                TokenKind::Keyword(Keyword::In) => Some(CodeComparator::In),
                TokenKind::Punct(Punct::Equal) => Some(CodeComparator::Equal),
                TokenKind::Punct(Punct::Tilde) => Some(CodeComparator::Equivalent),
                // The lexer makes `~in` and `~contains` only under 2.0.
                TokenKind::Punct(Punct::TildeIn) => Some(CodeComparator::EquivalentIn),
                TokenKind::Punct(Punct::TildeContains) => Some(CodeComparator::EquivalentContains),
                TokenKind::Keyword(Keyword::Contains) if self.version >= LanguageVersion::V2_0 => {
                    Some(CodeComparator::Contains)
                }
                _ => None,
            };
            if let Some(comparator) = comparator {
                if comparator == CodeComparator::Equivalent && self.version == LanguageVersion::V1_5
                {
                    tilde_contains = self.tilde_membership(token)?;
                }
                self.pos += 1;
                let timing = self.peek_kind(0).and_then(precision).is_some()
                    && self.peek_kind(1) == Some(TokenKind::Keyword(Keyword::Of));
                path = (!timing).then_some((steps, comparator));
            }
        }
        if path.is_none() {
            self.pos = start;
            tilde_contains = None;
        }
        Ok((path, tilde_contains))
    }

    fn code_path_steps(&mut self) -> Option<CodePath> {
        let mut steps = Vec::new();
        let first = self.current()?.range;
        loop {
            let token = self.current()?;
            match token.kind {
                TokenKind::Identifier
                | TokenKind::QuotedIdentifier
                | TokenKind::DelimitedIdentifier => {}
                TokenKind::Keyword(keyword) if keyword.is_referential() => {}
                _ => return None,
            }
            steps.push(PathStep::Element(self.text_of(token)));
            self.pos += 1;
            let mut end = token.range;
            while self.at_punct(Punct::LBracket) {
                let index = *self.tokens.get(self.pos + 1)?;
                if !matches!(index.kind, TokenKind::Number | TokenKind::String)
                    || self.peek_kind(2) != Some(TokenKind::Punct(Punct::RBracket))
                {
                    return None;
                }
                steps.push(PathStep::Index(Text {
                    value: index.range.slice(self.text).to_owned(),
                    range: index.range,
                }));
                self.pos += 2;
                end = self.bump_range();
            }
            if !self.at_punct(Punct::Dot) {
                return Some(CodePath {
                    steps,
                    range: first.cover(end),
                });
            }
            self.pos += 1;
        }
    }

    /// `[Tuple] { <name>: <value>, … }` or `[Tuple] { : }`.
    #[inline(never)]
    fn tuple_selector(&mut self) -> Result<(Expr, u32), Reported> {
        let start = self.current().map_or(self.eof, |t| t.range);
        if self.at(Keyword::Tuple) {
            self.pos += 1;
        }
        let (elements, height, close) = self.element_selectors()?;
        let node = TupleSelector {
            elements,
            range: start.cover(close),
        };
        Ok((Expr::Tuple(Box::new(node)), height + 1))
    }

    /// `Concept { } [display '<display>']`, at `Concept`, whose range is `start` (CQL 2.0). The
    /// grammar's `conceptSelector` takes no element names, so `Concept { : }` stays an instance
    /// selector.
    // spec: 02-authorsguide#concept
    #[inline(never)]
    fn empty_concept(&mut self, start: TextRange) -> Result<(Expr, u32), Reported> {
        self.pos += 1;
        let open = self.bump_range();
        let close = self.empty_braces(open, "an empty Concept selector")?;
        let display = self.display()?;
        let end = display.as_ref().map_or(close, |display| display.range);
        let node = ConceptSelector {
            display,
            range: start.cover(end),
        };
        Ok((Expr::Concept(Box::new(node)), 1))
    }

    /// `<type> { <name>: <value>, … }`, after the type name.
    #[inline(never)]
    fn instance_selector(&mut self, name: Text) -> Result<(Expr, u32), Reported> {
        self.qualified_instance_selector(Vec::new(), name)
    }

    /// `<qualifier>.….<type> { <name>: <value>, … }`, after the type name.
    #[inline(never)]
    fn qualified_instance_selector(
        &mut self,
        qualifiers: Vec<Text>,
        name: Text,
    ) -> Result<(Expr, u32), Reported> {
        let (elements, height, close) = self.element_selectors()?;
        let start = qualifiers.first().map_or(name.range, |first| first.range);
        let node = InstanceSelector {
            range: start.cover(close),
            type_name: QualifiedName {
                qualifiers,
                range: start.cover(name.range),
                name,
            },
            elements,
        };
        Ok((Expr::Instance(Box::new(node)), height + 1))
    }

    /// `{ <name>: <value>, … }` or `{ : }`: the elements, their greatest height, and the range
    /// of the `}`.
    fn element_selectors(&mut self) -> Result<(Vec<ElementSelector>, u32, TextRange), Reported> {
        self.expect(Punct::LBrace, "`{`")?;
        let mut elements = Vec::new();
        let mut height = 0;
        if self.at_punct(Punct::RBrace) {
            return Err(self.empty_selector());
        }
        if self.at_punct(Punct::Colon) {
            self.pos += 1;
            if !self.at_punct(Punct::RBrace) {
                return Err(self.unexpected("`}`"));
            }
            return Ok((elements, height, self.bump_range()));
        }
        loop {
            let name = self.referential_name("an element name")?;
            self.expect(Punct::Colon, "`:`")?;
            let (value, value_height) = self.nested(0)?;
            height = height.max(value_height);
            elements.push(ElementSelector { name, value });
            if self.at_punct(Punct::Comma) {
                self.pos += 1;
            } else if self.at_punct(Punct::RBrace) {
                return Ok((elements, height, self.bump_range()));
            } else {
                return Err(self.after_expression("`,` or `}`"));
            }
        }
    }

    /// A tuple or instance selector's `}` right after its `{`: the grammar spells an empty one
    /// `{ : }`, and only a list selector or the empty Concept selector closes at once.
    #[cold]
    #[inline(never)]
    fn empty_selector(&mut self) -> Reported {
        let reported = self.unexpected("`:` or an element name");
        if let Some(close) = self.current()
            && let Some(diagnostic) = self.diagnostics.last_mut()
        {
            diagnostic
                .notes
                .push("a selector with no elements is written `{ : }`".to_owned());
            diagnostic.suggestions.push(Suggestion {
                span: close.range.in_source(self.source),
                replacement: ":}".to_owned(),
            });
        }
        reported
    }

    /// A query: after its first source when that has been read, else at `from`. Multiple
    /// sources need `from`, so a `,` after an alias otherwise ends the query.
    #[inline(never)]
    fn query(&mut self, first: Option<(Expr, u32)>) -> Result<(Expr, u32), Reported> {
        let mut sources = Vec::new();
        let mut height = 0;
        let start = if let Some((source, source_height)) = first {
            height = source_height;
            let alias = self.identifier("an alias")?;
            let start = source.range();
            sources.push(AliasedSource { source, alias });
            start
        } else {
            let start = self.bump_range();
            loop {
                let (source, source_height) = self.aliased_source()?;
                height = height.max(source_height);
                sources.push(source);
                if !self.at_punct(Punct::Comma) {
                    break;
                }
                self.pos += 1;
            }
            start
        };
        let mut end = sources.last().map_or(start, AliasedSource::range);
        let track = |(expr, expr_height): &(Expr, u32), height: &mut u32, end: &mut TextRange| {
            *height = (*height).max(*expr_height);
            *end = expr.range();
        };
        let lets = self.let_clause(&mut height, &mut end)?;
        let mut relationships = Vec::new();
        while self.at(Keyword::With) || self.at(Keyword::Without) {
            let (relationship, relationship_height) = self.relationship()?;
            height = height.max(relationship_height);
            end = relationship.range;
            relationships.push(relationship);
        }
        let r#where = if self.at(Keyword::Where) {
            self.pos += 1;
            let condition = self.nested(0)?;
            track(&condition, &mut height, &mut end);
            Some(condition.0)
        } else {
            None
        };
        let result = if self.at(Keyword::Return) {
            let clause_start = self.bump_range();
            let distinct = self.all_or_distinct();
            let value = self.nested(0)?;
            track(&value, &mut height, &mut end);
            Some(QueryResult::Return(ReturnClause {
                distinct,
                value: value.0,
                range: clause_start.cover(end),
            }))
        } else if self.at(Keyword::Aggregate) {
            let clause_start = self.bump_range();
            let distinct = self.all_or_distinct();
            let name = self.identifier("a name")?;
            let starting = if self.at(Keyword::Starting) {
                self.pos += 1;
                let starting = self.starting()?;
                height = height.max(starting.1);
                Some(starting.0)
            } else {
                None
            };
            self.expect(Punct::Colon, "`:`")?;
            let value = self.nested(0)?;
            track(&value, &mut height, &mut end);
            Some(QueryResult::Aggregate(AggregateClause {
                distinct,
                name,
                starting,
                value: value.0,
                range: clause_start.cover(end),
            }))
        } else {
            None
        };
        let sort = if self.at(Keyword::Sort) {
            let (sort, sort_height) = self.sort()?;
            height = height.max(sort_height);
            end = sort.range;
            Some(sort)
        } else {
            None
        };
        let query = Query {
            sources,
            lets,
            relationships,
            r#where,
            result,
            sort,
            range: start.cover(end),
        };
        Ok((Expr::Query(Box::new(query)), height + 1))
    }

    /// `let <name>: <value>, …`, if one comes next. Inside a list or a call, a `,` continues the
    /// clause only before another `<name>:`. Updates the query's `height` and `end`.
    fn let_clause(
        &mut self,
        height: &mut u32,
        end: &mut TextRange,
    ) -> Result<Vec<LetItem>, Reported> {
        let mut lets = Vec::new();
        if !self.at(Keyword::Let) {
            return Ok(lets);
        }
        self.pos += 1;
        loop {
            let name = self.identifier("a name")?;
            self.expect(Punct::Colon, "`:`")?;
            let (value, value_height) = self.nested(0)?;
            *height = (*height).max(value_height);
            *end = value.range();
            lets.push(LetItem { name, value });
            let another = self.at_punct(Punct::Comma)
                && is_identifier(self.peek_kind(1))
                && self.peek_kind(2) == Some(TokenKind::Punct(Punct::Colon));
            if !another {
                return Ok(lets);
            }
            self.pos += 1;
        }
    }

    /// `with <source> <alias> such that <condition>`, or `without`, at the keyword.
    fn relationship(&mut self) -> Result<(Relationship, u32), Reported> {
        let without = self.at(Keyword::Without);
        let start = self.bump_range();
        let (source, source_height) = self.aliased_source()?;
        if !self.at(Keyword::SuchThat) {
            return Err(self.unexpected("`such that`"));
        }
        self.pos += 1;
        let (such_that, height) = self.nested(0)?;
        let relationship = Relationship {
            without,
            source,
            range: start.cover(such_that.range()),
            such_that,
        };
        Ok((relationship, height.max(source_height)))
    }

    /// `<source> <alias>`, whose source is a qualified identifier or a parenthesized expression.
    fn aliased_source(&mut self) -> Result<(AliasedSource, u32), Reported> {
        let start = self.pos;
        let (source, height) = if self.at_punct(Punct::LBracket) {
            self.queries_allowed = true;
            self.retrieve()?
        } else {
            self.queries_allowed = false;
            let term = self.term()?;
            self.members(term, TERM_POWER)?
        };
        if !is_query_source(&source) {
            self.pos = start;
            return Err(self
                .unexpected("a query source: a retrieve, a name, or a parenthesized expression"));
        }
        let alias = self.identifier("an alias")?;
        Ok((AliasedSource { source, alias }, height))
    }

    /// `all` or `distinct` after `return` or `aggregate`, consumed.
    fn all_or_distinct(&mut self) -> Option<bool> {
        let distinct = if self.at(Keyword::All) {
            false
        } else if self.at(Keyword::Distinct) {
            true
        } else {
            return None;
        };
        self.pos += 1;
        Some(distinct)
    }

    /// The `starting` value of an aggregate clause: a string, number, or quantity literal, or a
    /// parenthesized expression.
    fn starting(&mut self) -> Result<(Expr, u32), Reported> {
        let start = self.pos;
        // The `:` after a number ends the clause; it never makes a Ratio here.
        self.queries_allowed = false;
        let term = match self.current() {
            Some(token) if token.kind == TokenKind::Number => self.number_literal(token, false)?,
            _ => self.term()?,
        };
        let valid = match &term.0 {
            Expr::Paren(_) => true,
            Expr::Literal(literal) => matches!(
                literal.kind,
                LiteralKind::String(_)
                    | LiteralKind::Integer(_)
                    | LiteralKind::Decimal(_)
                    | LiteralKind::Quantity(_)
            ),
            _ => false,
        };
        if !valid {
            self.pos = start;
            return Err(self.unexpected("a literal or a parenthesized expression"));
        }
        Ok(term)
    }

    /// `sort <direction>` or `sort by <item>, …`, at `sort`.
    fn sort(&mut self) -> Result<(Sort, u32), Reported> {
        let start = self.bump_range();
        if let Some(direction) = self.peek_kind(0).and_then(sort_direction) {
            let range = self.bump_range();
            let sort = Sort {
                by: SortBy::Direction(direction, range),
                range: start.cover(range),
            };
            return Ok((sort, 0));
        }
        if !self.at(Keyword::By) {
            return Err(self.unexpected("`by` or a sort direction"));
        }
        self.pos += 1;
        let mut items = Vec::new();
        let mut height = 0;
        loop {
            let (key, key_height) = self.nested(TERM_POWER)?;
            height = height.max(key_height);
            let mut range = key.range();
            let direction = self.peek_kind(0).and_then(sort_direction);
            if direction.is_some() {
                range = range.cover(self.bump_range());
            }
            items.push(SortItem {
                key,
                direction,
                range,
            });
            if !self.at_punct(Punct::Comma) {
                break;
            }
            self.pos += 1;
        }
        let end = items.last().map_or(start, |item| item.range);
        let sort = Sort {
            by: SortBy::Items(items),
            range: start.cover(end),
        };
        Ok((sort, height))
    }

    /// `( <expression> )`, with its height in levels.
    fn paren(&mut self) -> Result<(Expr, u32), Reported> {
        let open = self.bump_range();
        let (inner, height) = self.nested(0)?;
        if !self.at_punct(Punct::RParen) {
            return Err(self.after_expression("`)`"));
        }
        let close = self.bump_range();
        let paren = Paren {
            inner,
            range: open.cover(close),
        };
        Ok((Expr::Paren(Box::new(paren)), height + 1))
    }

    /// Reports the token after a complete expression that is not `expected`: an operator or
    /// clause Elmforge does not compile yet, or a syntax error.
    fn after_expression(&mut self, expected: &str) -> Reported {
        if let Some(reported) = self.tilde_contains_failed() {
            return reported;
        }
        match self.current() {
            Some(token)
                if !self.is_declaration_start(token)
                    && !matches!(
                        token.kind,
                        TokenKind::Punct(
                            Punct::RParen
                                | Punct::RBracket
                                | Punct::RBrace
                                | Punct::Comma
                                | Punct::Colon
                                | Punct::Hash
                        ) | TokenKind::Number
                            | TokenKind::LongNumber
                            | TokenKind::Date
                            | TokenKind::DateTime
                            | TokenKind::Time
                            | TokenKind::Keyword(
                                Keyword::Returns
                                    | Keyword::External
                                    | Keyword::Choice
                                    | Keyword::Display
                            )
                    ) =>
            {
                self.unsupported(token.range, "this expression")
            }
            _ => self.unexpected(expected),
        }
    }

    /// Whether a keyword identifier that also starts a declaration, read as a reference here,
    /// would end its definition. Otherwise the body is missing and the keyword starts the next
    /// declaration.
    fn reference_ends_definition(&self) -> bool {
        let next = self.pos + 1;
        self.tokens
            .get(next)
            .is_none_or(|&token| self.is_declaration_start(token))
    }

    /// `('version' STRING)?`
    fn version(&mut self) -> Result<Option<Text>, Reported> {
        if !self.at(Keyword::Version) {
            return Ok(None);
        }
        self.bump_range();
        match self.current() {
            Some(token) if token.kind == TokenKind::String => {
                self.pos += 1;
                Ok(Some(self.text_of(token)))
            }
            _ => Err(self.unexpected("a version string")),
        }
    }

    fn qualified_name(&mut self) -> Result<QualifiedName, Reported> {
        self.qualified_name_of("a name")
    }

    /// `(qualifier '.')* identifier`, where `expected` describes each part.
    fn qualified_name_of(&mut self, expected: &str) -> Result<QualifiedName, Reported> {
        let mut parts = vec![self.identifier(expected)?];
        while self.at_punct(Punct::Dot) {
            self.pos += 1;
            parts.push(self.identifier(expected)?);
        }
        let range = parts[0].range.cover(parts[parts.len() - 1].range);
        let name = parts.pop().ok_or_else(|| self.internal())?;
        Ok(QualifiedName {
            qualifiers: parts,
            name,
            range,
        })
    }

    /// The current token as a plain `identifier`, consumed, if it is one.
    fn plain_name(&mut self) -> Option<Text> {
        let token = self.current()?;
        matches!(
            token.kind,
            TokenKind::Identifier | TokenKind::QuotedIdentifier | TokenKind::DelimitedIdentifier
        )
        .then(|| {
            self.pos += 1;
            self.text_of(token)
        })
    }

    /// `IDENTIFIER | DELIMITEDIDENTIFIER | QUOTEDIDENTIFIER`: no keywords at all.
    ///
    /// Under 2.0, a word that 1.5 allowed here but 2.0 made a keyword gets a suggestion to
    /// quote it (ADR 0010).
    fn identifier(&mut self, expected: &str) -> Result<Text, Reported> {
        if let Some(name) = self.plain_name() {
            return Ok(name);
        }
        let reported = self.unexpected(expected);
        if let Some(Token {
            kind: TokenKind::Keyword(keyword),
            range,
        }) = self.current()
            && keyword.since() == LanguageVersion::V2_0
            && self.version >= LanguageVersion::V2_0
            && let Some(diagnostic) = self.diagnostics.last_mut()
        {
            diagnostic.notes.push(format!(
                "`{}` is a keyword in CQL 2.0; quote it to use it as a name",
                keyword.text()
            ));
            diagnostic.suggestions.push(Suggestion {
                span: range.in_source(self.source),
                replacement: format!("\"{}\"", keyword.text()),
            });
        }
        Err(reported)
    }

    fn text_of(&self, token: Token) -> Text {
        let text = token.range.slice(self.text);
        let value = match token.kind {
            TokenKind::QuotedIdentifier | TokenKind::DelimitedIdentifier | TokenKind::String => {
                unquote(text)
            }
            _ => text.to_owned(),
        };
        Text {
            value,
            range: token.range,
        }
    }

    fn current(&self) -> Option<Token> {
        self.tokens.get(self.pos).copied()
    }

    fn peek_kind(&self, ahead: usize) -> Option<TokenKind> {
        self.tokens.get(self.pos + ahead).map(|t| t.kind)
    }

    fn at(&self, keyword: Keyword) -> bool {
        self.peek_kind(0) == Some(TokenKind::Keyword(keyword))
    }

    fn at_punct(&self, punct: Punct) -> bool {
        self.peek_kind(0) == Some(TokenKind::Punct(punct))
    }

    fn expect(&mut self, punct: Punct, expected: &str) -> Result<(), Reported> {
        if self.at_punct(punct) {
            self.pos += 1;
            Ok(())
        } else {
            Err(self.unexpected(expected))
        }
    }

    fn expect_keyword(&mut self, keyword: Keyword) -> Result<(), Reported> {
        if self.at(keyword) {
            self.pos += 1;
            Ok(())
        } else {
            Err(self.unexpected(&format!("`{}`", keyword.text())))
        }
    }

    fn bump_then<T>(&mut self, value: T) -> T {
        self.pos += 1;
        value
    }

    /// Consumes the current token and returns its range.
    fn bump_range(&mut self) -> TextRange {
        let range = self.current().map_or(self.eof, |token| token.range);
        self.pos += 1;
        range
    }

    fn unexpected(&mut self, expected: &str) -> Reported {
        if let Some(reported) = self.tilde_contains_failed() {
            return reported;
        }
        let (range, found) = match self.current() {
            Some(token) => (token.range, format!("`{}`", token.range.slice(self.text))),
            None => (self.eof, "the end of the Library".to_owned()),
        };
        self.diagnostics.push(Diagnostic::error(
            Code::UnexpectedToken,
            range.in_source(self.source),
            format!("expected {expected}, found {found}"),
        ));
        Reported
    }

    fn unsupported(&mut self, range: TextRange, what: &str) -> Reported {
        self.diagnostics.push(Diagnostic::error(
            Code::Unsupported,
            range.in_source(self.source),
            format!("Elmforge cannot compile {what} yet"),
        ));
        Reported
    }

    fn internal(&mut self) -> Reported {
        let range = self.current().map_or(self.eof, |token| token.range);
        self.diagnostics.push(Diagnostic::error(
            Code::Internal,
            range.in_source(self.source),
            "the parser lost track of a name; please report this",
        ));
        Reported
    }

    /// Keywords that start a top-level declaration wherever they appear.
    fn starts_declaration(keyword: Keyword) -> bool {
        matches!(
            keyword,
            Keyword::Using
                | Keyword::Include
                | Keyword::Define
                | Keyword::Context
                | Keyword::Codesystem
                | Keyword::Valueset
                | Keyword::Parameter
        )
    }

    /// Whether `token` starts a top-level declaration or a directive. `code`, `concept`, `private`, and
    /// `public` also occur inside expressions, so they count only first on their line.
    fn is_declaration_start(&self, token: Token) -> bool {
        match token.kind {
            TokenKind::Keyword(keyword) if Self::starts_declaration(keyword) => true,
            TokenKind::Keyword(
                Keyword::CodeLower | Keyword::ConceptLower | Keyword::Private | Keyword::Public,
            )
            // A directive is allowed only at the start of the Library, but one after a definition
            // is not part of it.
            | TokenKind::Punct(Punct::Hash) => self.first_on_line(token.range.start as usize),
            _ => false,
        }
    }

    fn at_declaration_start(&self) -> bool {
        self.current()
            .is_some_and(|token| self.is_declaration_start(token))
    }

    fn first_on_line(&self, offset: usize) -> bool {
        let before = self.text.get(..offset).unwrap_or_default();
        before
            .bytes()
            .rev()
            .find(|b| !matches!(b, b' ' | b'\t' | b'\r'))
            .is_none_or(|b| b == b'\n')
    }

    /// Skips the current token, then everything up to the next declaration.
    fn skip_declaration(&mut self) {
        self.pos += 1;
        self.resync();
    }

    /// Skips to the next token that starts a top-level declaration.
    fn resync(&mut self) {
        while self.current().is_some() && !self.at_declaration_start() {
            self.pos += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{NESTING_LIMIT, parse};
    use crate::LanguageVersion;
    use crate::diagnostic::Code;
    use crate::source::{SourceId, TextRange};
    use crate::syntax::ast::{ConvertTarget, DefinitionKind, Expr, LiteralKind, TypeSpec};

    fn parsed(text: &str) -> super::Parse {
        parse(text, &SourceId::new("t"), LanguageVersion::V1_5)
    }

    fn codes(text: &str) -> Vec<(Code, u32)> {
        parsed(text)
            .diagnostics
            .iter()
            .map(|d| (d.code, d.span.start))
            .collect()
    }

    #[test]
    fn reads_header_usings_and_includes() {
        let text = "library \"My Lib\" version '1.0'\nusing FHIR version '4.0.1'\n\
                    include Common.Helpers version '2' called H";
        let parsed = parsed(text);
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let header = parsed.library.header.unwrap();
        assert_eq!(header.name.name.value, "My Lib");
        assert_eq!(header.version.unwrap().value, "1.0");
        assert_eq!(parsed.library.usings[0].model.value, "FHIR");
        let include = &parsed.library.includes[0];
        assert_eq!(include.library.qualifiers[0].value, "Common");
        assert_eq!(include.library.name.value, "Helpers");
        assert_eq!(include.alias.as_ref().unwrap().value, "H");
    }

    #[test]
    fn keyword_is_not_a_name() {
        assert_eq!(codes("library where"), [(Code::UnexpectedToken, 8)]);
    }

    #[test]
    fn resyncs_at_next_declaration() {
        let parsed = parsed("library A version 1 using B version 2 using C");
        let starts: Vec<u32> = parsed.diagnostics.iter().map(|d| d.span.start).collect();
        assert_eq!(starts, [18, 36]);
        assert_eq!(parsed.library.usings.len(), 1);
    }

    #[test]
    fn reads_definitions() {
        let parsed = parsed("library A define B: 1.50 define private \"C\": (`B`)");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let defs: Vec<_> = parsed
            .library
            .definitions
            .iter()
            .map(|d| match &d.kind {
                DefinitionKind::Expression(def) => Some((d.name.value.as_str(), def)),
                _ => None,
            })
            .collect();
        let [Some(("B", b_def)), Some(("C", c_def))] = defs[..] else {
            unreachable!("{defs:?}")
        };
        assert!(
            matches!(&b_def.body, Expr::Literal(l) if l.kind == LiteralKind::Decimal("1.50".into()))
        );
        assert!(
            matches!(&c_def.body, Expr::Paren(p) if matches!(&p.inner, Expr::Name(n) if n.value == "B"))
        );
        assert_eq!((c_def.range.start, c_def.range.end), (25, 50));
    }

    #[test]
    fn keyword_identifiers_are_references() {
        let parsed = parsed("library A define B: where define C: define");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        assert_eq!(parsed.library.definitions.len(), 2);
    }

    #[test]
    fn missing_body_does_not_swallow_the_next_definition() {
        let parsed = parsed("library A\ndefine B:\ndefine C: 1");
        assert_eq!(
            parsed
                .diagnostics
                .iter()
                .map(|d| (d.code, d.span.start))
                .collect::<Vec<_>>(),
            [(Code::UnexpectedToken, 20)]
        );
        let kinds: Vec<_> = parsed
            .library
            .definitions
            .iter()
            .map(|d| matches!(d.kind, DefinitionKind::Failed))
            .collect();
        assert_eq!(kinds, [true, false]);
    }

    #[test]
    fn reads_tuple_and_choice_type_specifiers() {
        let parsed = parsed(
            "library A parameter P Choice<List<Integer>, String> \
             parameter Q Tuple { a Integer, code Choice<Code, String> }",
        );
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let specs: Vec<_> = parsed
            .library
            .definitions
            .iter()
            .map(|d| match &d.kind {
                DefinitionKind::Parameter(p) => spec(p.type_spec.as_ref().unwrap()),
                other => format!("{other:?}"),
            })
            .collect();
        assert_eq!(
            specs,
            [
                "Choice<List<Integer>, String>",
                "Tuple { a Integer, code Choice<Code, String> }"
            ]
        );
    }

    #[test]
    fn retrieve_code_paths() {
        for (text, expected) in [
            ("[A]", "[A]"),
            ("[M.A: X]", "[A: X]"),
            ("[A: code]", "[A: code]"),
            ("[A: p in X]", "[A: p in X]"),
            ("[A: code.b[0].\"c\" ~ X]", "[A: code.b[0].c ~ X]"),
            ("[A: p = X or Y]", "[A: p = (X or Y)]"),
            ("[A: p in day of X]", "[A: (p in X)]"),
            ("exists [A: X]", "(exists [A: X])"),
            ("[A] union [B]", "([A] union [B])"),
            ("[A -> B]", "[A -> B]"),
            (
                "[L.\"a b\".start -> M.B: p in X]",
                "[l.a b.start -> B: p in X]",
            ),
        ] {
            let shape = shape(&format!("library L define D: {text}"));
            assert_eq!(shape.to_lowercase(), expected.to_lowercase());
        }
    }

    #[test]
    fn the_first_context_of_each_name_generates_a_definition() {
        let parsed = parsed(
            "library A define B: 1 context Patient define C: 2 context Unfiltered define D: 3 \
             context FHIR.Patient define E: 4",
        );
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let library = &parsed.library;
        let contexts: Vec<_> = (0..library.definitions.len())
            .map(|index| {
                let context = library.context_of(index).map(super::Context::text);
                (library.definitions[index].name.value.as_str(), context)
            })
            .collect();
        let named = |name: &str| Some(name.to_owned());
        assert_eq!(
            contexts,
            [
                ("B", None),
                ("Patient", named("Patient")),
                ("C", named("Patient")),
                ("D", named("Unfiltered")),
                ("E", named("FHIR.Patient")),
            ]
        );
    }

    #[test]
    fn reads_parameter_and_terminology_declarations() {
        let parsed = parsed(
            "library A\nprivate parameter P List<List<Integer>> default {}\nparameter Q default 1\n\
             codesystem CS: 'urn:cs' version '1'\nvalueset VS: 'urn:vs' codesystems { CS, L.X }\n\
             public code C: '1' from CS display 'One'\nconcept K: { C } display 'K'\ndefine D: P",
        );
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let kinds: Vec<_> = parsed
            .library
            .definitions
            .iter()
            .map(|d| match &d.kind {
                DefinitionKind::Parameter(p) => format!(
                    "parameter {} {:?} {}",
                    d.name.value,
                    p.access,
                    p.default.is_some()
                ),
                DefinitionKind::CodeSystem(c) => {
                    format!(
                        "codesystem {} {:?}",
                        c.id.value,
                        c.version.as_ref().map(|v| &v.value)
                    )
                }
                DefinitionKind::ValueSet(v) => format!("valueset {}", v.code_systems.len()),
                DefinitionKind::Code(c) => format!(
                    "code {} {}",
                    c.code_system.name.value,
                    c.display.as_ref().map_or("", |d| d.value.as_str())
                ),
                DefinitionKind::Concept(c) => format!("concept {}", c.codes.len()),
                DefinitionKind::Expression(_) => "define".to_owned(),
                DefinitionKind::Function(_) => "function".to_owned(),
                DefinitionKind::Context(..) => "context".to_owned(),
                DefinitionKind::Failed | DefinitionKind::FailedFunction => "failed".to_owned(),
            })
            .collect();
        assert_eq!(
            kinds,
            [
                "parameter P Private true",
                "parameter Q Public true",
                "codesystem urn:cs Some(\"1\")",
                "valueset 2",
                "code CS One",
                "concept 1",
                "define",
            ]
        );
        let DefinitionKind::Parameter(p) = &parsed.library.definitions[0].kind else {
            unreachable!()
        };
        assert_eq!(p.range, TextRange::new(10, 60));
    }

    #[test]
    fn member_suffixes_bind_tighter_than_any_operator() {
        assert_eq!(
            shape("library A define B: -2.f(1) + x.y"),
            "((Negate 2.f(1)) Add x.y)"
        );
        assert_eq!(
            shape("library A define B: (1 + 2).f().g"),
            "(1 Add 2).f().g"
        );
        assert_eq!(shape("library A define B: not x.f()"), "(Not x.f())");
    }

    #[test]
    fn reads_function_definitions() {
        let parsed = parsed(
            "library A\ndefine private fluent function \"f\"(x Integer, \"y\" List<String>) \
             returns Integer: x\ndefine function E() returns Boolean: external\n\
             define function Bad(x): 1\ndefine C: 1",
        );
        assert_eq!(
            parsed
                .diagnostics
                .iter()
                .map(|d| d.code)
                .collect::<Vec<_>>(),
            [Code::UnexpectedToken]
        );
        let defs = &parsed.library.definitions;
        let DefinitionKind::Function(f) = &defs[0].kind else {
            unreachable!("{:?}", defs[0])
        };
        assert!(f.fluent && f.returns.is_some() && f.body.is_some());
        assert_eq!(f.operands.len(), 2);
        let DefinitionKind::Function(e) = &defs[1].kind else {
            unreachable!("{:?}", defs[1])
        };
        assert!(e.body.is_none());
        assert!(matches!(defs[2].kind, DefinitionKind::FailedFunction));
        assert_eq!(defs[2].name.value, "Bad");
        assert!(matches!(defs[3].kind, DefinitionKind::Expression(_)));
    }

    #[test]
    fn a_declaration_after_a_define_is_out_of_order() {
        assert_eq!(
            codes("library A define B: 1 parameter P Integer"),
            [(Code::UnexpectedToken, 22)]
        );
        assert_eq!(
            codes("library A codesystem CS 'urn:cs'"),
            [(Code::UnexpectedToken, 24)]
        );
        assert_eq!(
            codes("library A code C: '1'"),
            [(Code::UnexpectedToken, 21)]
        );
    }

    #[test]
    fn syntax_errors_stay_in_their_definition() {
        assert_eq!(
            codes("library A define B: (1 define C: ) define D: 1"),
            [(Code::UnexpectedToken, 23), (Code::UnexpectedToken, 33)]
        );
    }

    #[test]
    fn nesting_limit() {
        let deep = |levels: usize| {
            let parens = levels - 1;
            format!(
                "library A define B: {}1{}",
                "(".repeat(parens),
                ")".repeat(parens)
            )
        };
        assert!(parsed(&deep(NESTING_LIMIT as usize)).diagnostics.is_empty());
        let too_deep = deep(NESTING_LIMIT as usize + 1);
        let at = u32::try_from(too_deep.find('1').unwrap()).unwrap();
        assert_eq!(codes(&too_deep), [(Code::NestingTooDeep, at)]);
    }

    /// The body of the only definition, written back with full parentheses.
    fn spec(type_spec: &TypeSpec) -> String {
        match type_spec {
            TypeSpec::Named(name) => name.name.value.clone(),
            TypeSpec::List(element, _) => format!("List<{}>", spec(element)),
            TypeSpec::Interval(point, _) => format!("Interval<{}>", spec(point)),
            TypeSpec::Choice(choices, _) => {
                let choices: Vec<String> = choices.iter().map(spec).collect();
                format!("Choice<{}>", choices.join(", "))
            }
            TypeSpec::Tuple(elements, _) => {
                let elements: Vec<String> = elements
                    .iter()
                    .map(|(name, ty)| format!("{} {}", name.value, spec(ty)))
                    .collect();
                format!("Tuple {{ {} }}", elements.join(", "))
            }
        }
    }

    /// `shape` of a literal.
    fn literal_shape(kind: &LiteralKind) -> String {
        match kind {
            LiteralKind::Boolean(value) => value.to_string(),
            LiteralKind::Integer(digits) => digits.clone(),
            LiteralKind::Null => "null".to_owned(),
            LiteralKind::Temporal(temporal) => {
                let parts: Vec<&str> = temporal
                    .components
                    .iter()
                    .chain(&temporal.fraction)
                    .map(|digits| digits.text.as_str())
                    .collect();
                let offset = match &temporal.offset {
                    None => String::new(),
                    Some(super::Offset::Utc) => "Z".to_owned(),
                    Some(super::Offset::Hours {
                        negative,
                        hours,
                        minutes,
                        ..
                    }) => format!(
                        "{}{}:{}",
                        if *negative { "-" } else { "+" },
                        hours.text,
                        minutes.text
                    ),
                };
                format!("{:?}({}){offset}", temporal.kind, parts.join(" "))
            }
            LiteralKind::Quantity(quantity) => format!(
                "{} {}",
                quantity.value,
                quantity
                    .unit
                    .as_ref()
                    .map_or("", |unit| unit.text.value.as_str())
            ),
            _ => "?".to_owned(),
        }
    }

    /// `shape` of a type operator, writing its operand with `write`.
    fn typed(expr: &Expr, write: fn(&Expr) -> String) -> String {
        match expr {
            Expr::As(node) => format!(
                "({}{} as {})",
                if node.strict { "cast " } else { "" },
                write(&node.operand),
                spec(&node.type_spec)
            ),
            Expr::Is(node) => format!("({} is {})", write(&node.operand), spec(&node.type_spec)),
            Expr::Convert(node) => match &node.target {
                ConvertTarget::Type(target) => {
                    format!("(convert {} to {})", write(&node.operand), spec(target))
                }
                ConvertTarget::Unit(unit) => {
                    format!(
                        "(convert {} to '{}')",
                        write(&node.operand),
                        unit.text.value
                    )
                }
            },
            _ => write(expr),
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one arm per expression kind, each writing its shape"
    )]
    fn shape(text: &str) -> String {
        fn write(expr: &Expr) -> String {
            match expr {
                Expr::Literal(literal) => literal_shape(&literal.kind),
                Expr::Name(name) => name.value.clone(),
                Expr::Paren(paren) => write(&paren.inner),
                Expr::Unary(unary) => format!("({:?} {})", unary.op, write(&unary.operand)),
                Expr::Binary(binary) => {
                    format!(
                        "({} {:?} {})",
                        write(&binary.left),
                        binary.op,
                        write(&binary.right)
                    )
                }
                Expr::Call(call) => format!(
                    "{}({})",
                    call.name.value,
                    call.args.iter().map(write).collect::<Vec<_>>().join(", ")
                ),
                Expr::Member(member) => match &member.args {
                    Some(args) => format!(
                        "{}.{}({})",
                        write(&member.receiver),
                        member.name.value,
                        args.iter().map(write).collect::<Vec<_>>().join(", ")
                    ),
                    None => format!("{}.{}", write(&member.receiver), member.name.value),
                },
                Expr::Indexed(node) => format!("{}[{}]", write(&node.operand), write(&node.index)),
                Expr::List(list) => format!(
                    "{}{{{}}}",
                    list.element_type
                        .as_ref()
                        .map_or_else(String::new, |element| format!("List<{}>", spec(element))),
                    list.elements
                        .iter()
                        .map(write)
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                Expr::Interval(node) => format!(
                    "Interval{}{}, {}{}",
                    if node.low_closed { "[" } else { "(" },
                    write(&node.low),
                    write(&node.high),
                    if node.high_closed { "]" } else { ")" }
                ),
                Expr::SetAggregate(node) => format!(
                    "({} {}{})",
                    if node.collapse { "collapse" } else { "expand" },
                    write(&node.source),
                    match &node.per {
                        None => String::new(),
                        Some(super::Per::Precision(precision, _)) => format!(" per {precision:?}"),
                        Some(super::Per::Expr(per)) => format!(" per {}", write(per)),
                    }
                ),
                Expr::If(node) => format!(
                    "(if {} then {} else {})",
                    write(&node.condition),
                    write(&node.then),
                    write(&node.otherwise)
                ),
                Expr::Case(node) => {
                    let items: Vec<String> = node
                        .items
                        .iter()
                        .map(|item| {
                            format!(" when {} then {}", write(&item.when), write(&item.then))
                        })
                        .collect();
                    let comparand = node
                        .comparand
                        .as_ref()
                        .map_or_else(String::new, |c| format!(" {}", write(c)));
                    format!(
                        "(case{comparand}{} else {} end)",
                        items.concat(),
                        write(&node.otherwise)
                    )
                }
                Expr::Test(test) => format!(
                    "({} is{} {:?})",
                    write(&test.operand),
                    if test.negated { " not" } else { "" },
                    test.kind
                ),
                Expr::As(_) | Expr::Is(_) | Expr::Convert(_) => typed(expr, write),
                Expr::Between(node) => format!(
                    "({}{} between {} and {})",
                    write(&node.operand),
                    if node.proper { " properly" } else { "" },
                    write(&node.low),
                    write(&node.high)
                ),
                Expr::Extent(node) => format!(
                    "({} {})",
                    if node.maximum { "maximum" } else { "minimum" },
                    node.type_name.name.value
                ),
                Expr::Component(node) => {
                    format!("({:?} from {})", node.component, write(&node.operand))
                }
                Expr::Timing(node) => {
                    let relation = match &node.phrase.relation {
                        super::Relation::Same(super::SameRelation::As) => "same as",
                        super::Relation::Same(super::SameRelation::OrBefore) => "same or-before",
                        super::Relation::Same(super::SameRelation::OrAfter) => "same or-after",
                        super::Relation::BeforeOrAfter {
                            offset: Some(_), ..
                        } => "offset before",
                        super::Relation::BeforeOrAfter { before: true, .. } => "before",
                        super::Relation::BeforeOrAfter { .. } => "after",
                        super::Relation::Includes { proper: false } => "includes",
                        super::Relation::Includes { proper: true } => "properly includes",
                        super::Relation::IncludedIn { proper: false } => "included in",
                        super::Relation::IncludedIn { proper: true } => "properly included in",
                        super::Relation::Within { proper: false, .. } => "within",
                        super::Relation::Within { proper: true, .. } => "properly within",
                        super::Relation::Meets(None) => "meets",
                        super::Relation::Meets(Some(super::Side::Before)) => "meets before",
                        super::Relation::Meets(Some(super::Side::After)) => "meets after",
                        super::Relation::Overlaps(None) => "overlaps",
                        super::Relation::Overlaps(Some(super::Side::Before)) => "overlaps before",
                        super::Relation::Overlaps(Some(super::Side::After)) => "overlaps after",
                        super::Relation::Starts => "starts",
                        super::Relation::Ends => "ends",
                    };
                    let phrase = &node.phrase;
                    let bound = |bound: Option<(super::PhraseBound, TextRange)>| {
                        bound.map_or_else(String::new, |(bound, _)| format!("{bound:?} "))
                    };
                    let precision = phrase
                        .precision
                        .map_or_else(String::new, |(precision, _)| format!(" {precision:?}"));
                    format!(
                        "({} {}{relation}{precision} {}{})",
                        write(&node.left),
                        bound(phrase.left_bound),
                        bound(phrase.right_bound),
                        write(&node.right)
                    )
                }
                Expr::DurationOf(node) => format!(
                    "({}{:?}s of {})",
                    if node.difference {
                        "difference in "
                    } else {
                        "duration in "
                    },
                    node.precision,
                    write(&node.operand)
                ),
                Expr::DurationBetween(node) => format!(
                    "({}{:?}s between {} and {})",
                    if node.difference {
                        "difference in "
                    } else {
                        ""
                    },
                    node.precision,
                    write(&node.low),
                    write(&node.high)
                ),
                Expr::Tuple(node) => format!("Tuple{}", elements(&node.elements)),
                Expr::Instance(node) => {
                    format!("{}{}", node.type_name.name.value, elements(&node.elements))
                }
                Expr::Concept(node) => node.display.as_ref().map_or_else(
                    || "Concept{}".to_owned(),
                    |display| format!("Concept{{}} display {:?}", display.value),
                ),
                Expr::Special(special, _) => format!("{special:?}"),
                Expr::Query(query) => query_shape(query, write),
                Expr::Retrieve(node) => {
                    let filter = node.filter.as_ref().map_or_else(String::new, |filter| {
                        let path = filter.path.as_ref().map_or_else(String::new, |(path, by)| {
                            format!(" {} {}", path.text(), by.text())
                        });
                        format!(":{path} {}", write(&filter.terminology))
                    });
                    let context = node.context.as_ref();
                    let context = context
                        .map_or_else(String::new, |context| format!("{} -> ", write(context)));
                    format!("[{context}{}{filter}]", node.type_name.name.value)
                }
            }
        }
        fn elements(elements: &[super::ElementSelector]) -> String {
            let elements: Vec<String> = elements
                .iter()
                .map(|e| format!("{}: {}", e.name.value, write(&e.value)))
                .collect();
            format!("{{{}}}", elements.join(", "))
        }
        let parsed = parsed(text);
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        match &parsed.library.definitions[0].kind {
            DefinitionKind::Expression(def) => write(&def.body),
            _ => unreachable!(),
        }
    }

    /// A query as `[<sources> <clauses>]`, each clause tagged by its keyword.
    fn query_shape(query: &super::Query, write: fn(&Expr) -> String) -> String {
        let source = |s: &super::AliasedSource| format!("{} {}", write(&s.source), s.alias.value);
        let mut parts = vec![
            query
                .sources
                .iter()
                .map(source)
                .collect::<Vec<_>>()
                .join(", "),
        ];
        for item in &query.lets {
            parts.push(format!("let {}: {}", item.name.value, write(&item.value)));
        }
        for relationship in &query.relationships {
            parts.push(format!(
                "{} {} such that {}",
                if relationship.without {
                    "without"
                } else {
                    "with"
                },
                source(&relationship.source),
                write(&relationship.such_that)
            ));
        }
        if let Some(condition) = &query.r#where {
            parts.push(format!("where {}", write(condition)));
        }
        match &query.result {
            Some(super::QueryResult::Return(clause)) => {
                parts.push(format!(
                    "return{:?} {}",
                    clause.distinct,
                    write(&clause.value)
                ));
            }
            Some(super::QueryResult::Aggregate(clause)) => parts.push(format!(
                "aggregate{:?} {} starting {}: {}",
                clause.distinct,
                clause.name.value,
                clause
                    .starting
                    .as_ref()
                    .map_or_else(|| "-".to_owned(), write),
                write(&clause.value)
            )),
            None => {}
        }
        match query.sort.as_ref().map(|sort| &sort.by) {
            Some(super::SortBy::Direction(direction, _)) => {
                parts.push(format!("sort {direction:?}"));
            }
            Some(super::SortBy::Items(items)) => parts.push(format!(
                "sort by {}",
                items
                    .iter()
                    .map(|item| format!("{} {:?}", write(&item.key), item.direction))
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
            None => {}
        }
        format!("[{}]", parts.join(" | "))
    }

    #[test]
    fn reads_queries_and_their_clauses() {
        assert_eq!(
            shape("library A define B: ({1, 2}) X let Y: X + 1, Z: Y where Z > 1 return all Z"),
            "[{1, 2} X | let Y: (X Add 1) | let Z: Y | where (Z Greater 1) | returnSome(false) Z]"
        );
        assert_eq!(
            shape(
                "library A define B: from S A, (T) B with U C such that C = A without L.V D such that true"
            ),
            "[S A, T B | with U C such that (C Equal A) | without L.V D such that true]"
        );
        // `starting 1:` is a literal and the clause's `:`, never a Ratio.
        assert_eq!(
            shape("library A define B: S X aggregate distinct R starting 1: R + X"),
            "[S X | aggregateSome(true) R starting 1: (R Add X)]"
        );
        assert_eq!(
            shape("library A define B: S X aggregate R: R"),
            "[S X | aggregateNone R starting -: R]"
        );
        // A sort key is a term: `desc` ends it, and `,` starts the next.
        assert_eq!(
            shape("library A define B: S X sort by a + 1 desc, $this"),
            "[S X | sort by (a Add 1) Some(Desc), This None]"
        );
        assert_eq!(
            shape("library A define B: S X sort ascending"),
            "[S X | sort Ascending]"
        );
    }

    #[test]
    fn a_query_is_an_expression_tier_operand() {
        // The `where` condition is greedy, so `and` belongs to it.
        assert_eq!(
            shape("library A define B: S X where X > 1 and X < 3"),
            "[S X | where ((X Greater 1) And (X Less 3))]"
        );
        assert_eq!(
            shape("library A define B: exists (S X) and true"),
            "((Exists [S X]) And true)"
        );
        // Inside a list, a `,` after a `let` item ends the query unless a name and `:` follow.
        assert_eq!(
            shape("library A define B: { S X let Y: 1, Z: 2, T Q }"),
            "{[S X | let Y: 1 | let Z: 2], [T Q]}"
        );
        assert_eq!(
            shape("library A define B: 1 + (S X return X)"),
            "(1 Add [S X | returnNone X])"
        );
    }

    #[test]
    fn reads_tuple_and_instance_selectors() {
        assert_eq!(
            shape("library A define B: Tuple { a: 1, b: 2 }"),
            "Tuple{a: 1, b: 2}"
        );
        assert_eq!(shape("library A define B: { a: 1 }"), "Tuple{a: 1}");
        assert_eq!(shape("library A define B: { : }"), "Tuple{}");
        assert_eq!(shape("library A define B: { }"), "{}");
        assert_eq!(shape("library A define B: { a }"), "{a}");
        assert_eq!(
            shape("library A define B: Quantity { value: 1, unit: u }.value"),
            "Quantity{value: 1, unit: u}.value"
        );
        assert_eq!(
            shape("library A define B: Code { code: c }"),
            "Code{code: c}"
        );
    }

    #[test]
    fn logical_operators_follow_the_grammar_precedence() {
        assert_eq!(
            shape("library A define B: a and b and c"),
            "((a And b) And c)"
        );
        assert_eq!(shape("library A define B: not a and b"), "((Not a) And b)");
        assert_eq!(
            shape("library A define B: a or b and c implies d xor e"),
            "((a Or (b And c)) Implies (d Xor e))"
        );
        assert_eq!(
            shape("library A define B: a and not not (b or c)"),
            "(a And (Not (Not (b Or c))))"
        );
        // `xor` and `implies` are keyword identifiers, so they are names in operand position.
        assert_eq!(
            shape("library A define B: xor implies implies"),
            "(xor Implies implies)"
        );
    }

    #[test]
    fn a_left_leaning_chain_counts_against_the_nesting_limit() {
        let chain =
            |operators: usize| format!("library A define B: a{}", " and a".repeat(operators));
        // `n` operators nest the first operand `n + 1` levels deep.
        assert!(
            parsed(&chain(NESTING_LIMIT as usize - 1))
                .diagnostics
                .is_empty()
        );
        let too_deep = chain(NESTING_LIMIT as usize);
        let at = u32::try_from(too_deep.rfind("and").unwrap()).unwrap();
        assert_eq!(codes(&too_deep), [(Code::NestingTooDeep, at)]);
    }

    #[test]
    fn version_two_keywords_suggest_quoting() {
        let text = "library A define type: 1";
        assert!(parsed(text).diagnostics.is_empty());
        let parsed = parse(text, &SourceId::new("t"), LanguageVersion::V2_0);
        let diagnostic = &parsed.diagnostics[0];
        assert_eq!(diagnostic.code, Code::UnexpectedToken);
        assert_eq!(diagnostic.suggestions[0].replacement, "\"type\"");
    }

    #[test]
    fn using_after_define_is_out_of_order() {
        assert_eq!(
            codes("library A define B: 1 using C"),
            [(Code::UnexpectedToken, 22)]
        );
    }

    #[test]
    fn comparison_and_arithmetic_follow_the_grammar_precedence() {
        assert_eq!(
            shape("library A define B: 1 + 2 = 3 and 4 > 5 - 6"),
            "(((1 Add 2) Equal 3) And (4 Greater (5 Subtract 6)))"
        );
        // Inequality binds tighter than equality.
        assert_eq!(
            shape("library A define B: a = b < c"),
            "(a Equal (b Less c))"
        );
        // `not` takes term-tier operators and `is`, but not comparisons.
        assert_eq!(shape("library A define B: not a + b"), "(Not (a Add b))");
        assert_eq!(
            shape("library A define B: not a is null"),
            "(Not (a is Null))"
        );
        assert_eq!(shape("library A define B: not a = b"), "((Not a) Equal b)");
        assert_eq!(
            shape("library A define B: a is not true or null as Boolean"),
            "((a is not True) Or (null as Boolean))"
        );
    }

    #[test]
    fn reads_quantities_and_ratios() {
        let literal = |text: &str| {
            let parsed = parsed(&format!("library A define B: {text}"));
            assert!(
                parsed.diagnostics.is_empty(),
                "{text}: {:?}",
                parsed.diagnostics
            );
            match &parsed.library.definitions[0].kind {
                DefinitionKind::Expression(def) => match &def.body {
                    Expr::Literal(literal) => literal.kind.clone(),
                    other => unreachable!("{other:?}"),
                },
                other => unreachable!("{other:?}"),
            }
        };
        let LiteralKind::Quantity(quantity) = literal("5.0 'mg'") else {
            unreachable!("a quantity")
        };
        assert_eq!(quantity.value, "5.0");
        let unit = quantity.unit.as_ref().unwrap();
        assert_eq!((unit.text.value.as_str(), unit.keyword), ("mg", false));
        let LiteralKind::Quantity(quantity) = literal("3 days") else {
            unreachable!("a quantity")
        };
        assert!(quantity.unit.as_ref().unwrap().keyword);
        let LiteralKind::Ratio(terms) = literal("1 'mg':2") else {
            unreachable!("a ratio")
        };
        assert_eq!(terms[0].unit.as_ref().unwrap().text.value, "mg");
        assert!(terms[1].unit.is_none());
        assert_eq!(literal("5"), LiteralKind::Integer("5".to_owned()));
        // A unit binds to its number, tighter than any operator.
        assert_eq!(
            shape("library A define B: -1 'cm' + 2 days"),
            "((Negate 1 cm) Add 2 days)"
        );
        assert_eq!(
            codes("library A define B: 1 'mg':'mL'"),
            [(Code::UnexpectedToken, 27)]
        );
    }

    #[test]
    fn type_operators_follow_the_grammar() {
        // `is` and `as` take any type specifier; `cast` takes the `as` after its operand.
        assert_eq!(
            shape("library A define B: x is List<Integer> and y as Integer = 1"),
            "((x is List<Integer>) And ((y as Integer) Equal 1))"
        );
        assert_eq!(
            shape("library A define B: cast x + 1 as Integer = 2"),
            "((cast (x Add 1) as Integer) Equal 2)"
        );
        // `convert` is a term: its operand runs to `to`, and it takes term-tier operators.
        assert_eq!(
            shape("library A define B: convert x + 1 to String & a"),
            "((convert (x Add 1) to String) Concatenate a)"
        );
        assert_eq!(
            shape("library A define B: convert x to days + convert y to 'mg'"),
            "((convert x to 'days') Add (convert y to 'mg'))"
        );
        assert_eq!(
            codes("library A define B: cast x"),
            [(Code::UnexpectedToken, 26)]
        );
        assert_eq!(
            codes("library A define B: x is not Integer"),
            [(Code::UnexpectedToken, 29)]
        );
    }

    #[test]
    fn concatenation_and_indexers_are_terms() {
        // `&` is additive: left-associative, and looser than `*`.
        assert_eq!(
            shape("library A define B: a & b + c & d * 2"),
            "(((a Concatenate b) Add c) Concatenate (d Multiply 2))"
        );
        // An indexer binds like a member suffix, tighter than every operator.
        assert_eq!(
            shape("library A define B: -a[0 + 1].x[2] & c"),
            "((Negate a[(0 Add 1)].x[2]) Concatenate c)"
        );
        assert_eq!(
            codes("library A define B: a[0"),
            [(Code::UnexpectedToken, 23)]
        );
    }

    #[test]
    fn multiplicative_operators_and_prefixes_bind_tighter_than_addition() {
        assert_eq!(
            shape("library A define B: 1 + 2 * 3 ^ 4 - 5 div 6 mod 7 / 8"),
            "((1 Add (2 Multiply (3 Power 4))) Subtract (((5 TruncatedDivide 6) Modulo 7) \
             Divide 8))"
        );
        // `^` is left-associative, as every binary operator in the grammar is.
        assert_eq!(
            shape("library A define B: 2 ^ 3 ^ 2"),
            "((2 Power 3) Power 2)"
        );
        // A prefix operator takes no binary operator into its operand.
        assert_eq!(
            shape("library A define B: -2 ^ 2 * -x"),
            "(((Negate 2) Power 2) Multiply (Negate x))"
        );
        assert_eq!(
            shape("library A define B: predecessor of 1 + successor of -x"),
            "((Predecessor 1) Add (Successor (Negate x)))"
        );
        assert_eq!(
            shape("library A define B: +-1 is null"),
            "((Plus (Negate 1)) is Null)"
        );
        assert_eq!(
            shape("library A define B: a != b and c !~ d"),
            "((a NotEqual b) And (c NotEquivalent d))"
        );
        assert_eq!(
            shape("library A define B: maximum Integer - minimum System.Decimal"),
            "((maximum Integer) Subtract (minimum Decimal))"
        );
        // `between` binds tighter than comparisons, and its bounds are terms.
        assert_eq!(
            shape("library A define B: x + 1 between 1 + 1 and 3 * 2 = true and y"),
            "((((x Add 1) between (1 Add 1) and (3 Multiply 2)) Equal true) And y)"
        );
        assert_eq!(
            shape("library A define B: not x properly between 1 and 2 < z"),
            "(((Not x) properly between 1 and 2) Less z)"
        );
        // `div`, `mod`, `predecessor`, and `successor` are keyword identifiers.
        assert_eq!(
            shape("library A define B: div mod predecessor"),
            "(div Modulo predecessor)"
        );
        // A prefix operator's operand cannot start with `not`.
        assert_eq!(
            codes("library A define B: -not a"),
            [(Code::UnexpectedToken, 21)]
        );
    }

    #[test]
    fn an_expression_tier_result_is_no_term_operand() {
        // `a is null + 1` cannot parse: `+` needs an expressionTerm on its left.
        assert_eq!(
            codes("library A define B: a is null + 1"),
            [(Code::Unsupported, 30)]
        );
        // Nor can `not` start a term-tier operand.
        assert_eq!(
            codes("library A define B: 1 + not a"),
            [(Code::UnexpectedToken, 24)]
        );
    }

    #[test]
    fn reads_calls_lists_and_conditionals() {
        assert_eq!(
            shape("library A define B: Coalesce({null, 1}, F())"),
            "Coalesce({null, 1}, F())"
        );
        // The `else` branch is greedy.
        assert_eq!(
            shape("library A define B: if a then 1 else 2 + 3 = x"),
            "(if a then 1 else ((2 Add 3) Equal x))"
        );
        assert_eq!(
            shape("library A define B: case x when 1 then 2 else null end"),
            "(case x when 1 then 2 else null end)"
        );
        assert_eq!(
            shape("library A define B: case when a then 1 when b then 2 else 3 end"),
            "(case when a then 1 when b then 2 else 3 end)"
        );
        assert_eq!(
            shape("library A define B: @T05:15:33.5"),
            "Time(05 15 33 5)"
        );
    }

    #[test]
    fn timing_phrases_bind_between_inequality_and_equality() {
        assert_eq!(
            shape("library A define B: X before Y = true"),
            "((X before Y) Equal true)"
        );
        assert_eq!(
            shape("library A define B: X + 1 same day or after Y and Z"),
            "(((X Add 1) same or-after Day Y) And Z)"
        );
        assert_eq!(
            shape("library A define B: X 3 days or more before day of Y"),
            "(X offset before Day Y)"
        );
        // `start of Y` is the right operand, not the phrase's `start`.
        assert_eq!(
            shape("library A define B: X before start of Y"),
            "(X before (Start Y))"
        );
        assert_eq!(
            shape("library A define B: X ends before start Y"),
            "(X End before Start Y)"
        );
        // `starts` with no relation after it is the whole phrase.
        assert_eq!(shape("library A define B: X starts Y"), "(X starts Y)");
        assert_eq!(
            shape("library A define B: X starts day of Y"),
            "(X starts Day Y)"
        );
        assert_eq!(
            shape("library A define B: X starts same as Y"),
            "(X Start same as Y)"
        );
        assert_eq!(
            shape("library A define B: X overlaps after month of Y = true"),
            "((X overlaps after Month Y) Equal true)"
        );
        assert_eq!(
            shape("library A define B: X meets before Y"),
            "(X meets before Y)"
        );
        assert_eq!(
            shape("library A define B: X occurs properly within 3 days of start Y"),
            "(X Occurs properly within Start Y)"
        );
        assert_eq!(
            shape("library A define B: X ends within 1 day of Y"),
            "(X End within Y)"
        );
        assert_eq!(
            shape("library A define B: X includes end Y"),
            "(X includes End Y)"
        );
    }

    #[test]
    fn reads_interval_selectors_and_operators() {
        assert_eq!(
            shape("library A define B: Interval[1, 2 + 3)"),
            "Interval[1, (2 Add 3))"
        );
        assert_eq!(
            shape("library A define B: Interval (null, X]"),
            "Interval(null, X]"
        );
        assert_eq!(
            shape("library A define B: start of X + width of Y"),
            "((Start X) Add (Width Y))"
        );
        assert_eq!(shape("library A define B: point from X"), "(PointFrom X)");
        assert_eq!(
            shape("library A define B: expand X union Y per day"),
            "(expand (X Union Y) per Day)"
        );
        assert_eq!(
            shape("library A define B: collapse X per 2 days"),
            "(collapse X per 2 days)"
        );
        assert_eq!(shape("library A define B: expand X"), "(expand X)");
        assert_eq!(
            shape("library A define B: duration in days of X + 1"),
            "((duration in Days of X) Add 1)"
        );
        assert_eq!(
            shape("library A define B: X as Interval<List<Integer>>"),
            "(X as Interval<List<Integer>>)"
        );
        assert_eq!(
            shape("library A define B: 1 in day of X and Y"),
            "((1 In X) And Y)"
        );
    }

    #[test]
    fn list_operators_follow_the_grammar_precedence() {
        // Membership is looser than equality and tighter than `and`.
        assert_eq!(
            shape("library A define B: a = b in c and d"),
            "(((a Equal b) In c) And d)"
        );
        assert_eq!(shape("library A define B: a contains b"), "(a Contains b)");
        // Set operators are tighter than inequality, looser than `between`, and left-associative.
        assert_eq!(
            shape("library A define B: a < b union c | d"),
            "(a Less ((b Union c) Union d))"
        );
        assert_eq!(
            shape("library A define B: a except b intersect c between 1 and 2"),
            "((a Except b) Intersect (c between 1 and 2))"
        );
        // Inclusion phrases are timing phrases.
        assert_eq!(
            shape("library A define B: a includes b = c properly included in d"),
            "((a includes b) Equal (c properly included in d))"
        );
        assert_eq!(
            shape("library A define B: a properly during b and c during d"),
            "((a properly included in b) And (c included in d))"
        );
        // `exists` ranks with `not`; `distinct` and `flatten` take a whole expression; `singleton
        // from` takes a term.
        assert_eq!(
            shape("library A define B: exists a and not exists b"),
            "((Exists a) And (Not (Exists b)))"
        );
        assert_eq!(
            shape("library A define B: distinct a union b"),
            "(Distinct (a Union b))"
        );
        assert_eq!(
            shape("library A define B: flatten a = b"),
            "(Flatten (a Equal b))"
        );
        assert_eq!(
            shape("library A define B: singleton from a + 1"),
            "((SingletonFrom a) Add 1)"
        );
        assert_eq!(
            shape("library A define B: List<Integer> { 1 } = List { }"),
            "(List<Integer>{1} Equal {})"
        );
        // `exists` is not a term, so an arithmetic operator cannot take it.
        assert_eq!(
            codes("library A define B: 1 + exists a"),
            [(Code::UnexpectedToken, 24)]
        );
        assert_eq!(
            codes("library A define B: a occurs includes b"),
            [(Code::UnexpectedToken, 29)]
        );
    }

    #[test]
    fn duration_and_difference_between_take_term_bounds() {
        assert_eq!(
            shape("library A define B: days between X and Y + 1 > 5"),
            "((Days between X and (Y Add 1)) Greater 5)"
        );
        assert_eq!(
            shape("library A define B: duration in months between X and Y"),
            "(Months between X and Y)"
        );
        assert_eq!(
            shape("library A define B: difference in weeks between X and Y = 0"),
            "((difference in Weeks between X and Y) Equal 0)"
        );
        // A term-tier operand cannot start with it.
        assert_eq!(
            codes("library A define B: 1 + days between X and Y"),
            [(Code::UnexpectedToken, 24)]
        );
    }

    #[test]
    fn component_from_binds_like_a_prefix() {
        assert_eq!(
            shape("library A define B: year from X + 1"),
            "((Precision(Year) from X) Add 1)"
        );
        assert_eq!(
            shape("library A define B: date from X.y is null"),
            "((Date from X.y) is Null)"
        );
        assert_eq!(
            shape("library A define B: timezoneoffset from (X)"),
            "(TimezoneOffset from X)"
        );
        // Without `from`, `date` and `time` are names.
        assert_eq!(shape("library A define B: date"), "date");
    }

    #[test]
    fn splits_temporal_literals_into_their_parts() {
        assert_eq!(shape("library A define B: @2014"), "Date(2014)");
        assert_eq!(shape("library A define B: @2014-02-03"), "Date(2014 02 03)");
        assert_eq!(shape("library A define B: @2014T"), "DateTime(2014)");
        assert_eq!(shape("library A define B: @2014TZ"), "DateTime(2014)Z");
        assert_eq!(
            shape("library A define B: @2014-02-03T04:05:06.7891-05:30"),
            "DateTime(2014 02 03 04 05 06 7891)-05:30"
        );
        assert_eq!(shape("library A define B: @T24"), "Time(24)");
        // `@2020-1-1` backs off to `@2020` minus 1 minus 1.
        assert_eq!(
            shape("library A define B: @2020-1-1"),
            "((Date(2020) Subtract 1) Subtract 1)"
        );
        let parsed = parsed("library A define B: @2014-02-03T04:05:06.789+05:30");
        let temporal = match &parsed.library.definitions[0].kind {
            DefinitionKind::Expression(def) => match &def.body {
                Expr::Literal(literal) => match &literal.kind {
                    LiteralKind::Temporal(temporal) => Some(temporal),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        }
        .expect("a temporal literal");
        let ranges: Vec<_> = temporal.components.iter().map(|d| d.range).collect();
        assert_eq!(ranges[1], TextRange::new(26, 28));
        assert_eq!(ranges[5], TextRange::new(38, 40));
        assert_eq!(
            temporal.fraction.as_ref().map(|d| d.range),
            Some(TextRange::new(41, 44))
        );
        let offset = match &temporal.offset {
            Some(super::Offset::Hours { range, minutes, .. }) => Some((*range, minutes.range)),
            _ => None,
        };
        assert_eq!(
            offset,
            Some((TextRange::new(44, 50), TextRange::new(48, 50)))
        );
    }
}
