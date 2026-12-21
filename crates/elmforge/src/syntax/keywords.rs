//! The keyword table: every word literal of the CQL grammar, with the identifier tier it belongs
//! to and the Language Version that introduced it (ADR 0002, ADR 0010).
//!
//! The lists come from the HL7 1.5.3 `cql.g4` rules `keyword`, `reservedWord`,
//! `keywordIdentifier`, `functionIdentifier`, and `typeNameIdentifier`, plus the 2.0 additions.
//! The lexer turns a word into a keyword only when the compile's Language Version has it; the
//! parser decides by position whether a keyword may serve as a name.

use crate::LanguageVersion;

/// Where a keyword may still be used as a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tier {
    /// `reservedWord`: only as a function name (`functionIdentifier`).
    Reserved,
    /// `keywordIdentifier`: anywhere the grammar takes a `referentialIdentifier`.
    Identifier,
    /// In no identifier list at all, not even `functionIdentifier`.
    Never,
}

macro_rules! keywords {
    ($($variant:ident = $text:literal, $tier:ident, $since:ident;)*) => {
        /// One keyword token. Multi-word keywords are single tokens.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub(crate) enum Keyword {
            $($variant,)*
        }

        impl Keyword {
            /// Every keyword, in table order.
            pub(crate) const ALL: &'static [Self] = &[$(Self::$variant,)*];

            /// The keyword as written, with exactly one space between words.
            pub(crate) fn text(self) -> &'static str {
                match self {
                    $(Self::$variant => $text,)*
                }
            }

            pub(crate) fn tier(self) -> Tier {
                match self {
                    $(Self::$variant => Tier::$tier,)*
                }
            }

            /// The Language Version that made this word a keyword.
            pub(crate) fn since(self) -> LanguageVersion {
                match self {
                    $(Self::$variant => LanguageVersion::$since,)*
                }
            }

            fn lookup(word: &str) -> Option<Self> {
                match word {
                    $($text => Some(Self::$variant),)*
                    _ => None,
                }
            }
        }
    };
}

keywords! {
    After = "after", Reserved, V1_5;
    Aggregate = "aggregate", Reserved, V1_5;
    All = "all", Reserved, V1_5;
    And = "and", Reserved, V1_5;
    As = "as", Reserved, V1_5;
    Asc = "asc", Identifier, V1_5;
    Ascending = "ascending", Identifier, V1_5;
    Before = "before", Reserved, V1_5;
    Between = "between", Reserved, V1_5;
    By = "by", Identifier, V1_5;
    Called = "called", Identifier, V1_5;
    Case = "case", Reserved, V1_5;
    Cast = "cast", Reserved, V1_5;
    Choice = "Choice", Never, V1_5;
    CodeLower = "code", Identifier, V1_5;
    Code = "Code", Reserved, V1_5;
    Codesystem = "codesystem", Identifier, V1_5;
    Codesystems = "codesystems", Identifier, V1_5;
    Collapse = "collapse", Reserved, V1_5;
    ConceptLower = "concept", Identifier, V1_5;
    Concept = "Concept", Reserved, V1_5;
    Contains = "contains", Identifier, V1_5;
    Context = "context", Identifier, V1_5;
    Convert = "convert", Reserved, V1_5;
    Date = "date", Identifier, V1_5;
    Day = "day", Reserved, V1_5;
    Days = "days", Reserved, V1_5;
    Default = "default", Identifier, V1_5;
    Define = "define", Identifier, V1_5;
    Desc = "desc", Identifier, V1_5;
    Descending = "descending", Identifier, V1_5;
    Difference = "difference", Reserved, V1_5;
    Display = "display", Identifier, V1_5;
    Distinct = "distinct", Reserved, V1_5;
    Div = "div", Identifier, V1_5;
    Duration = "duration", Reserved, V1_5;
    During = "during", Reserved, V1_5;
    Else = "else", Reserved, V1_5;
    End = "end", Identifier, V1_5;
    Ends = "ends", Identifier, V1_5;
    Except = "except", Identifier, V1_5;
    Exists = "exists", Reserved, V1_5;
    Expand = "expand", Reserved, V1_5;
    External = "external", Never, V1_5;
    False = "false", Reserved, V1_5;
    Flatten = "flatten", Reserved, V1_5;
    Fluent = "fluent", Identifier, V1_5;
    From = "from", Reserved, V1_5;
    Function = "function", Identifier, V1_5;
    Hour = "hour", Reserved, V1_5;
    Hours = "hours", Reserved, V1_5;
    If = "if", Reserved, V1_5;
    Implies = "implies", Identifier, V1_5;
    In = "in", Reserved, V1_5;
    Include = "include", Identifier, V1_5;
    IncludedIn = "included in", Reserved, V1_5;
    Includes = "includes", Identifier, V1_5;
    Intersect = "intersect", Identifier, V1_5;
    Interval = "Interval", Reserved, V1_5;
    Is = "is", Reserved, V1_5;
    LessThan = "less than", Never, V1_5;
    Let = "let", Reserved, V1_5;
    Library = "library", Identifier, V1_5;
    List = "List", Reserved, V1_5;
    Maximum = "maximum", Reserved, V1_5;
    Meets = "meets", Identifier, V1_5;
    Millisecond = "millisecond", Reserved, V1_5;
    Milliseconds = "milliseconds", Reserved, V1_5;
    Minimum = "minimum", Reserved, V1_5;
    Minute = "minute", Reserved, V1_5;
    Minutes = "minutes", Reserved, V1_5;
    Mod = "mod", Identifier, V1_5;
    Month = "month", Reserved, V1_5;
    Months = "months", Reserved, V1_5;
    MoreThan = "more than", Never, V1_5;
    Not = "not", Reserved, V1_5;
    Null = "null", Reserved, V1_5;
    Occurs = "occurs", Reserved, V1_5;
    Of = "of", Reserved, V1_5;
    // `on or` and `or on` are reserved words that are not function names either.
    OnOr = "on or", Never, V1_5;
    Or = "or", Reserved, V1_5;
    OrAfter = "or after", Identifier, V1_5;
    OrBefore = "or before", Identifier, V1_5;
    OrLess = "or less", Identifier, V1_5;
    OrMore = "or more", Identifier, V1_5;
    OrOn = "or on", Never, V1_5;
    Overlaps = "overlaps", Identifier, V1_5;
    Parameter = "parameter", Identifier, V1_5;
    Per = "per", Reserved, V1_5;
    Point = "point", Reserved, V1_5;
    Predecessor = "predecessor", Identifier, V1_5;
    Private = "private", Identifier, V1_5;
    Properly = "properly", Reserved, V1_5;
    Public = "public", Identifier, V1_5;
    Return = "return", Reserved, V1_5;
    Returns = "returns", Never, V1_5;
    Same = "same", Reserved, V1_5;
    Second = "second", Reserved, V1_5;
    Seconds = "seconds", Reserved, V1_5;
    Singleton = "singleton", Reserved, V1_5;
    Sort = "sort", Reserved, V1_5;
    Start = "start", Identifier, V1_5;
    Starting = "starting", Identifier, V1_5;
    Starts = "starts", Identifier, V1_5;
    Successor = "successor", Identifier, V1_5;
    SuchThat = "such that", Reserved, V1_5;
    Then = "then", Reserved, V1_5;
    Time = "time", Identifier, V1_5;
    Timezoneoffset = "timezoneoffset", Identifier, V1_5;
    To = "to", Reserved, V1_5;
    True = "true", Reserved, V1_5;
    Tuple = "Tuple", Reserved, V1_5;
    Union = "union", Identifier, V1_5;
    Using = "using", Identifier, V1_5;
    Valueset = "valueset", Identifier, V1_5;
    Version = "version", Identifier, V1_5;
    Week = "week", Reserved, V1_5;
    Weeks = "weeks", Reserved, V1_5;
    When = "when", Reserved, V1_5;
    Where = "where", Identifier, V1_5;
    Width = "width", Identifier, V1_5;
    With = "with", Reserved, V1_5;
    Within = "within", Reserved, V1_5;
    Without = "without", Reserved, V1_5;
    Xor = "xor", Identifier, V1_5;
    Year = "year", Reserved, V1_5;
    Years = "years", Reserved, V1_5;
    // CQL 2.0 keyword identifiers. Under 1.5 these words are plain identifiers (ADR 0010).
    Bind = "bind", Identifier, V2_0;
    Conversion = "conversion", Identifier, V2_0;
    Explicit = "explicit", Identifier, V2_0;
    Extends = "extends", Identifier, V2_0;
    IdentifierKw = "identifier", Identifier, V2_0;
    Implicit = "implicit", Identifier, V2_0;
    Key = "key", Identifier, V2_0;
    Label = "label", Identifier, V2_0;
    Path = "path", Identifier, V2_0;
    Primary = "primary", Identifier, V2_0;
    Related = "related", Identifier, V2_0;
    Retrievable = "retrievable", Identifier, V2_0;
    Type = "type", Identifier, V2_0;
    // 2.0 makes `ordered` a keyword without putting it in any identifier list but
    // `functionIdentifier`.
    Ordered = "ordered", Reserved, V2_0;
}

impl Keyword {
    /// The keyword spelled by `word`, a whole `IDENTIFIER`-shaped word, under `version`.
    pub(crate) fn word(word: &str, version: LanguageVersion) -> Option<Self> {
        Self::lookup(word).filter(|keyword| keyword.since() <= version)
    }

    /// The multi-word keywords whose first word is `first`, under `version`.
    pub(crate) fn phrases_starting(
        first: &str,
        version: LanguageVersion,
    ) -> impl Iterator<Item = (Self, &'static str)> {
        Self::ALL.iter().filter_map(move |&keyword| {
            let (head, rest) = keyword.text().split_once(' ')?;
            (head == first && keyword.since() <= version).then_some((keyword, rest))
        })
    }

    /// Whether this keyword can be the first token of a declaration, the Library's included.
    pub(crate) fn is_declaration(self) -> bool {
        matches!(
            self,
            Self::Library
                | Self::Using
                | Self::Include
                | Self::Codesystem
                | Self::Valueset
                | Self::CodeLower
                | Self::ConceptLower
                | Self::Parameter
                | Self::Private
                | Self::Public
                | Self::Context
                | Self::Define
        )
    }

    /// Whether this keyword may name something the grammar reaches through a
    /// `referentialIdentifier`: a definition reference, a member, or an element name.
    pub(crate) fn is_referential(self) -> bool {
        self.tier() == Tier::Identifier
    }
}

#[cfg(test)]
mod tests {
    use super::{Keyword, Tier};
    use crate::LanguageVersion;

    #[test]
    fn tiers_match_the_grammar_counts() {
        let count = |tier, version| {
            Keyword::ALL
                .iter()
                .filter(|k| k.tier() == tier && k.since() <= version)
                .count()
        };
        // 1.5.3: 71 reserved words (two of them, `on or` and `or on`, not even function names),
        // 51 keyword identifiers, and 5 words in no list.
        assert_eq!(count(Tier::Reserved, LanguageVersion::V1_5), 69);
        assert_eq!(count(Tier::Never, LanguageVersion::V1_5), 7);
        assert_eq!(count(Tier::Identifier, LanguageVersion::V1_5), 51);
        assert_eq!(count(Tier::Identifier, LanguageVersion::V2_0), 64);
    }

    #[test]
    fn version_gates_soft_keywords() {
        assert_eq!(Keyword::word("type", LanguageVersion::V1_5), None);
        assert_eq!(
            Keyword::word("type", LanguageVersion::V2_0),
            Some(Keyword::Type)
        );
        assert_eq!(
            Keyword::word("define", LanguageVersion::V1_5),
            Some(Keyword::Define)
        );
        assert_eq!(
            Keyword::word("or on", LanguageVersion::V1_5),
            Some(Keyword::OrOn)
        );
    }
}
