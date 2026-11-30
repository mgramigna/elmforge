//! UCUM unit validation in the core (ADR 0011).
//!
//! [`check`] reads a unit in UCUM's case-sensitive form against the UCUM 2.2 tables in
//! `generated.rs`, which `tools/ucum-gen/generate.ts` writes from the pinned `ucum-essence.xml`:
//!
//! ```text
//! main-term  ::= "/" term | term
//! term       ::= component (("." | "/") component)*
//! component  ::= annotatable annotation? | factor annotation? | annotation | "(" term ")"
//! annotatable::= simple-unit exponent?
//! simple-unit::= atom | prefix metric-atom
//! exponent   ::= ("+" | "-")? digits
//! factor     ::= digits
//! annotation ::= "{" (ASCII 33..126 but "{" and "}")+ "}"
//! ```
//!
//! A factor may carry an annotation (`1{c}`), as the UCUM functional tests have it. A unit is
//! 7-bit printable ASCII with no whitespace; `^` and `µ` are never accepted, since the
//! case-sensitive form writes powers of ten as `10*` and micro as `u`. A special unit, such as
//! `Cel` or `[pH]`, takes part in no product, quotient, or power (UCUM §22.1). The result says
//! whether the unit contains an arbitrary unit, such as `[IU]`. Nothing is converted: that is
//! the engine's job. Calendar-duration keywords are not UCUM and never reach here.

mod generated;

use std::fmt;

/// A base unit or unit from the essence file, by its case-sensitive code.
#[derive(Debug)]
pub(crate) struct Atom {
    pub(crate) code: &'static str,
    /// Whether it takes a prefix.
    pub(crate) metric: bool,
    /// Whether it is a special unit, defined by a function rather than a ratio (UCUM §22.1).
    pub(crate) special: bool,
    /// Whether it is an arbitrary unit, defined by its measurement procedure (UCUM §29).
    pub(crate) arbitrary: bool,
}

/// What a valid unit is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct UnitInfo {
    /// Whether some part of it is an arbitrary unit.
    pub(crate) arbitrary: bool,
}

/// Why a unit is not valid UCUM.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UnitError {
    Empty,
    /// A character UCUM never allows, at this byte offset.
    Character(char, usize),
    /// A symbol that is not a unit, a prefixed metric unit, or a number.
    UnknownSymbol(String),
    /// A prefix on a unit that takes none, such as `k[in_i]`.
    PrefixOnNonMetric {
        prefix: String,
        unit: String,
    },
    /// A number run into a unit, such as `12h`.
    NumberBeforeUnit(String),
    /// A special unit in a product, quotient, or power.
    SpecialInExpression(String),
    EmptyAnnotation,
    /// The text expected here, and what was found instead (`None` at the end).
    Expected(&'static str, Option<char>),
    /// Parentheses nested more than [`MAX_NESTING`] deep.
    TooDeep,
}

/// The deepest parenthesis nesting [`check`] reads; deeper units are rejected, never recursed.
const MAX_NESTING: u32 = 32;

impl fmt::Display for UnitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("the unit is empty"),
            Self::Character(' ' | '\t' | '\n' | '\r', _) => {
                f.write_str("a unit cannot contain whitespace")
            }
            Self::Character('^', _) => {
                f.write_str("UCUM's case-sensitive form writes a power of ten as `10*`, not `10^`")
            }
            Self::Character('µ', _) => {
                f.write_str("UCUM's case-sensitive form writes micro as `u`, not `µ`")
            }
            Self::Character(c, _) => write!(f, "`{c}` cannot appear in a unit"),
            Self::UnknownSymbol(symbol) => write!(f, "`{symbol}` is not a UCUM unit"),
            Self::PrefixOnNonMetric { prefix, unit } => {
                write!(
                    f,
                    "`{unit}` is not a metric unit, so it takes no prefix `{prefix}`"
                )
            }
            Self::NumberBeforeUnit(symbol) => write!(
                f,
                "`{symbol}` runs a number into a unit; multiply them with `.`, as in `2.h`"
            ),
            Self::SpecialInExpression(unit) => write!(
                f,
                "`{unit}` is a special unit, so it cannot be multiplied, divided, or raised to a \
                 power"
            ),
            Self::EmptyAnnotation => f.write_str("an annotation `{}` cannot be empty"),
            Self::Expected(expected, Some(found)) => {
                write!(f, "expected {expected}, found `{found}`")
            }
            Self::Expected(expected, None) => write!(f, "expected {expected} at the end"),
            Self::TooDeep => write!(f, "parentheses nest more than {MAX_NESTING} deep"),
        }
    }
}

/// Checks `unit` against UCUM 2.2's case-sensitive grammar and tables.
pub(crate) fn check(unit: &str) -> Result<UnitInfo, UnitError> {
    if unit.is_empty() {
        return Err(UnitError::Empty);
    }
    if let Some((offset, c)) = unit
        .char_indices()
        .find(|&(_, c)| !c.is_ascii_graphic() || c == '^')
    {
        return Err(UnitError::Character(c, offset));
    }
    let mut parser = Parser {
        text: unit.as_bytes(),
        pos: 0,
        depth: 0,
        components: 0,
        operators: 0,
        special: None,
        arbitrary: false,
    };
    if parser.peek() == Some(b'/') {
        parser.pos += 1;
        parser.operators += 1;
    }
    parser.term()?;
    if let Some(c) = parser.peek() {
        return Err(UnitError::Expected("`.` or `/`", Some(char::from(c))));
    }
    if let Some(special) = parser.special
        && (parser.components > 1 || parser.operators > 0)
    {
        return Err(UnitError::SpecialInExpression(special));
    }
    Ok(UnitInfo {
        arbitrary: parser.arbitrary,
    })
}

struct Parser<'a> {
    text: &'a [u8],
    pos: usize,
    depth: u32,
    /// Components other than parenthesized groups.
    components: u32,
    /// Products, quotients, and powers.
    operators: u32,
    /// The first special unit, if any.
    special: Option<String>,
    arbitrary: bool,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<u8> {
        self.text.get(self.pos).copied()
    }

    fn term(&mut self) -> Result<(), UnitError> {
        loop {
            self.component()?;
            match self.peek() {
                Some(b'.' | b'/') => {
                    self.pos += 1;
                    self.operators += 1;
                }
                _ => return Ok(()),
            }
        }
    }

    fn component(&mut self) -> Result<(), UnitError> {
        match self.peek() {
            Some(b'(') => {
                if self.depth >= MAX_NESTING {
                    return Err(UnitError::TooDeep);
                }
                self.pos += 1;
                self.depth += 1;
                self.term()?;
                self.depth -= 1;
                if self.peek() != Some(b')') {
                    return Err(UnitError::Expected("`)`", self.peek().map(char::from)));
                }
                self.pos += 1;
                Ok(())
            }
            Some(b'{') => {
                self.components += 1;
                self.annotation()
            }
            Some(b'.' | b'/' | b')' | b'}') | None => Err(UnitError::Expected(
                "a unit, a number, or an annotation",
                self.peek().map(char::from),
            )),
            Some(_) => {
                self.components += 1;
                let symbol = self.symbol()?;
                self.simple_unit(symbol)?;
                if self.peek() == Some(b'{') {
                    self.annotation()?;
                }
                Ok(())
            }
        }
    }

    /// `{…}`, with at least one character inside.
    fn annotation(&mut self) -> Result<(), UnitError> {
        let start = self.pos + 1;
        let Some(length) = self.text[start..].iter().position(|&b| b == b'}') else {
            return Err(UnitError::Expected("`}`", None));
        };
        if length == 0 {
            return Err(UnitError::EmptyAnnotation);
        }
        if let Some(&c) = self.text[start..start + length]
            .iter()
            .find(|&&b| b == b'{')
        {
            return Err(UnitError::Character(char::from(c), start));
        }
        self.pos = start + length + 1;
        Ok(())
    }

    /// The symbol here: everything up to the next operator, parenthesis, or annotation outside
    /// square brackets, which may hold any of them (`B[10.nV]`).
    fn symbol(&mut self) -> Result<&'a str, UnitError> {
        let start = self.pos;
        let mut brackets = 0u32;
        while let Some(c) = self.peek() {
            match c {
                b'[' => brackets += 1,
                b']' if brackets == 0 => return Err(UnitError::Character(']', self.pos)),
                b']' => brackets -= 1,
                b'.' | b'/' | b'(' | b')' | b'{' | b'}' if brackets == 0 => break,
                _ => {}
            }
            self.pos += 1;
        }
        if brackets > 0 {
            return Err(UnitError::Expected("`]`", None));
        }
        // Only printable ASCII is left, so any byte range is valid UTF-8.
        let text: &'a [u8] = self.text;
        std::str::from_utf8(&text[start..self.pos]).map_err(|_| UnitError::Expected("a unit", None))
    }

    /// A factor, or a simple unit with an optional exponent.
    fn simple_unit(&mut self, symbol: &str) -> Result<(), UnitError> {
        if symbol.bytes().all(|b| b.is_ascii_digit()) {
            return Ok(());
        }
        // No unit code ends in a digit, so trailing digits are always an exponent.
        let digits = symbol.len() - symbol.bytes().rev().take_while(u8::is_ascii_digit).count();
        let stem = match &symbol[..digits] {
            stem if digits < symbol.len() => {
                self.operators += 1;
                stem.strip_suffix(['+', '-']).unwrap_or(stem)
            }
            stem => stem,
        };
        let atom = resolve(stem).map_err(|error| match error {
            UnitError::UnknownSymbol(_) if symbol.as_bytes()[0].is_ascii_digit() => {
                UnitError::NumberBeforeUnit(symbol.to_owned())
            }
            error => error,
        })?;
        self.arbitrary |= atom.arbitrary;
        if atom.special && self.special.is_none() {
            self.special = Some(symbol.to_owned());
        }
        Ok(())
    }
}

/// The atom `stem` names, with or without a prefix.
fn resolve(stem: &str) -> Result<&'static Atom, UnitError> {
    if let Some(atom) = atom(stem) {
        return Ok(atom);
    }
    let mut non_metric = None;
    for prefix in &generated::PREFIXES {
        let Some(rest) = stem.strip_prefix(prefix).filter(|rest| !rest.is_empty()) else {
            continue;
        };
        match atom(rest) {
            Some(atom) if atom.metric => return Ok(atom),
            Some(_) if non_metric.is_none() => non_metric = Some((*prefix, rest)),
            _ => {}
        }
    }
    Err(match non_metric {
        Some((prefix, unit)) => UnitError::PrefixOnNonMetric {
            prefix: prefix.to_owned(),
            unit: unit.to_owned(),
        },
        None => UnitError::UnknownSymbol(stem.to_owned()),
    })
}

fn atom(code: &str) -> Option<&'static Atom> {
    let atoms = &generated::ATOMS;
    atoms
        .binary_search_by(|atom| atom.code.as_bytes().cmp(code.as_bytes()))
        .ok()
        .map(|index| &atoms[index])
}

#[cfg(test)]
mod tests {
    use super::{UnitError, UnitInfo, check};

    const PLAIN: Result<UnitInfo, UnitError> = Ok(UnitInfo { arbitrary: false });

    #[test]
    fn reads_the_case_sensitive_grammar() {
        for unit in [
            "m",
            "mg",
            "dam",
            "/m",
            "10*3/uL",
            "10*-3",
            "10*+3",
            "m3.kg-1.s-2",
            "4.[pi].10*-7.N/A2",
            "g.m/m2{hb}",
            "{a}.rad2{b}",
            "1{c}",
            "{e}",
            "mmol/(8.h.kg)",
            "dyn.s/(cm5.m2)",
            "cm[H2O]",
            "dB[10.nV]",
            "[in_i]",
            "1",
            "%",
        ] {
            assert_eq!(check(unit), PLAIN, "{unit}");
        }
    }

    #[test]
    fn rejects_what_ucum_rejects() {
        assert_eq!(check(""), Err(UnitError::Empty));
        assert_eq!(check(" mg"), Err(UnitError::Character(' ', 0)));
        assert_eq!(check("10^3"), Err(UnitError::Character('^', 2)));
        assert_eq!(check("µg"), Err(UnitError::Character('µ', 0)));
        assert_eq!(
            check("foo"),
            Err(UnitError::UnknownSymbol("foo".to_owned()))
        );
        assert_eq!(
            check("k[in_i]"),
            Err(UnitError::PrefixOnNonMetric {
                prefix: "k".to_owned(),
                unit: "[in_i]".to_owned()
            })
        );
        assert_eq!(
            check("g/12h"),
            Err(UnitError::NumberBeforeUnit("12h".to_owned()))
        );
        assert_eq!(check("{}"), Err(UnitError::EmptyAnnotation));
        assert_eq!(
            check("m/"),
            Err(UnitError::Expected(
                "a unit, a number, or an annotation",
                None
            ))
        );
        assert_eq!(
            check("{a}rad"),
            Err(UnitError::Expected("`.` or `/`", Some('r')))
        );
        assert_eq!(check("(m"), Err(UnitError::Expected("`)`", None)));
        assert_eq!(check("[m"), Err(UnitError::Expected("`]`", None)));
        assert_eq!(check("m]"), Err(UnitError::Character(']', 1)));
        let deep = format!("{}m{}", "(".repeat(40), ")".repeat(40));
        assert_eq!(check(&deep), Err(UnitError::TooDeep));
    }

    #[test]
    fn a_special_unit_stands_alone() {
        for unit in ["Cel", "[degF]", "[pH]", "dB[SPL]", "Cel{body}"] {
            assert_eq!(check(unit), PLAIN, "{unit}");
        }
        for unit in ["Cel/h", "Cel2", "/Cel", "2.Cel", "m.[pH]"] {
            assert!(
                matches!(check(unit), Err(UnitError::SpecialInExpression(_))),
                "{unit}: {:?}",
                check(unit)
            );
        }
    }

    #[test]
    fn reports_arbitrary_units() {
        for unit in ["[IU]", "[iU]/mL", "k[IU]", "[arb'U]"] {
            assert_eq!(check(unit), Ok(UnitInfo { arbitrary: true }), "{unit}");
        }
    }

    /// The validation section of the pinned UCUM functional tests, which `tools/ucum-gen`
    /// downloads into `.cache/ucum/`; skipped when the cache is missing.
    #[test]
    fn passes_the_ucum_functional_validation_tests() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../.cache/ucum/UcumFunctionalTests.xml"
        );
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        let start = text.find("<validation>").unwrap();
        let end = text.find("</validation>").unwrap();
        let attribute = |case: &str, name: &str| -> String {
            let key = format!(" {name}=\"");
            let from = case.find(&key).unwrap() + key.len();
            let value = &case[from..from + case[from..].find('"').unwrap()];
            value
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&quot;", "\"")
                .replace("&apos;", "'")
                .replace("&amp;", "&")
        };
        let mut failures = Vec::new();
        let mut cases = 0;
        for case in text[start..end].split("<case").skip(1) {
            let case = &case[..case.find('>').unwrap()];
            let (id, unit) = (attribute(case, "id"), attribute(case, "unit"));
            let valid = attribute(case, "valid") == "true";
            cases += 1;
            if check(&unit).is_ok() != valid {
                failures.push(format!(
                    "{id} `{unit}`: expected valid={valid}, got {:?}",
                    check(&unit)
                ));
            }
        }
        assert!(cases > 500, "read only {cases} validation cases");
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}
