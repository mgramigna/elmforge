//! Parameter constraints (CQL 2.0): an expression definition tagged `@constraint` must hold for
//! the Library to be used (03-developersguide#parameter-constraints).
//!
//! The compiler checks the declaration and leaves its tags in the ELM for the engine, which
//! evaluates it. The body is a Boolean that has access to the Library's own parameters only: no
//! other declaration, included Library, or retrieve, so no data access directly or through
//! another definition. Nothing is evaluated here, so a constraint that is always `false` or
//! `null` compiles.
//!
//! - `@constraint` is `error` or `warning`, once, on an expression definition.
//! - `@message`, if given, has the text to report, once.
//! - `@constraintScope`, if given, is `parameter`, once.
//!
//! `@message` and `@constraintScope` are for a declaration with `@constraint`. On any other they
//! are warned about and stay ordinary tags, since neither changes what a consumer does. Under 1.5
//! all three are ordinary tags.

use super::{Checker, Constant, Tree};
use crate::LanguageVersion;
use crate::diagnostic::{Code, Diagnostic};
use crate::source::TextRange;
use crate::syntax::Tag;
use crate::syntax::ast::{self, DefinitionKind};
use crate::types::TypeId;

const CONSTRAINT: &str = "constraint";
const MESSAGE: &str = "message";
const SCOPE: &str = "constraintScope";

impl Checker<'_> {
    /// Whether the expression definition at `range` is a parameter constraint.
    pub(super) fn is_constraint(&self, range: TextRange) -> bool {
        self.version >= LanguageVersion::V2_0
            && self
                .library
                .tags
                .get(&range.start)
                .is_some_and(|tags| tags.iter().any(|tag| tag.name == CONSTRAINT))
    }

    /// The body of a parameter constraint: a Boolean over this Library's parameters.
    #[inline(never)]
    pub(super) fn constraint_body(&mut self, def: &ast::ExpressionDef) -> Tree {
        self.constant = Some(Constant::Constraint);
        let tree = self.tree(&def.body, Some((TypeId::BOOLEAN, "a parameter constraint")));
        self.constant = None;
        tree
    }

    /// Checks the constraint tags of every declaration, in source order within each kind.
    pub(super) fn constraint_tags(&mut self) {
        let library = self.library;
        if self.version < LanguageVersion::V2_0 || library.tags.is_empty() {
            return;
        }
        let header = library.header.iter().map(|header| header.range);
        let directives = library.directives.iter().map(|directive| directive.range);
        let usings = library.usings.iter().map(|using| using.range);
        let includes = library.includes.iter().map(|include| include.range);
        let contexts = library.contexts.iter().map(|context| context.range);
        let context_defs = library.context_defs.iter().map(|context| context.range);
        for range in directives
            .chain(header)
            .chain(usings)
            .chain(includes)
            .chain(contexts)
            .chain(context_defs)
        {
            self.declaration_tags(range, range, false);
        }
        for definition in &library.definitions {
            let expression = match &definition.kind {
                DefinitionKind::Expression(_) => true,
                // A context's tags are its declaration's; a failed declaration has been reported.
                DefinitionKind::Context(..)
                | DefinitionKind::Failed
                | DefinitionKind::FailedFunction => continue,
                _ => false,
            };
            self.declaration_tags(definition.kind.range(), definition.name.range, expression);
        }
        for ty in &library.types {
            self.declaration_tags(ty.range, ty.name.range, false);
            for (name, _) in &ty.elements {
                self.declaration_tags(name.range, name.range, false);
            }
        }
    }

    /// Checks the constraint tags of the declaration at `range`. A tag that is not found in the
    /// source is reported at `fallback`.
    fn declaration_tags(&mut self, range: TextRange, fallback: TextRange, expression: bool) {
        let Some(tags) = self.library.tags.get(&range.start) else {
            return;
        };
        let named = |name: &'static str| tags.iter().filter(move |tag| tag.name == name);
        let Some(constraint) = named(CONSTRAINT).next() else {
            for tag in named(MESSAGE).chain(named(SCOPE)) {
                self.diagnostics.push(
                    Diagnostic::warning(
                        Code::ConstraintTagIgnored,
                        tag.range.unwrap_or(fallback).in_source(self.source),
                        format!("`@{}` has no effect without `@constraint`", tag.name),
                    )
                    .with_note(
                        "it stays an ordinary tag; add `@constraint: error` or `@constraint: \
                         warning` to an expression definition to make it a parameter constraint",
                    ),
                );
            }
            return;
        };
        if !expression {
            self.invalid_tag(
                constraint,
                fallback,
                "`@constraint` applies only to an expression definition",
                "write the constraint as `define <name>: <Boolean expression>`",
            );
            return;
        }
        if !matches!(constraint.value.as_deref(), Some("error" | "warning")) {
            self.invalid_tag(
                constraint,
                fallback,
                "`@constraint` must be `error` or `warning`",
                found(constraint),
            );
        }
        for tag in named(MESSAGE).take(1).filter(|tag| tag.value.is_none()) {
            self.invalid_tag(
                tag,
                fallback,
                "`@message` needs the text to report when the constraint is violated",
                "write it as `@message: <text>`, or leave the tag out",
            );
        }
        for tag in named(SCOPE).take(1) {
            if tag.value.as_deref() != Some("parameter") {
                self.invalid_tag(
                    tag,
                    fallback,
                    "`@constraintScope` must be `parameter`",
                    found(tag),
                );
            }
        }
        for name in [CONSTRAINT, MESSAGE, SCOPE] {
            let mut same = named(name);
            let Some(first) = same.next() else {
                continue;
            };
            for tag in same {
                let diagnostic = Diagnostic::error(
                    Code::ConstraintInvalid,
                    tag.range.unwrap_or(fallback).in_source(self.source),
                    format!("`@{name}` is given more than once"),
                );
                self.diagnostics.push(match first.range {
                    Some(first) => {
                        diagnostic.with_label(first.in_source(self.source), "first given here")
                    }
                    None => diagnostic,
                });
            }
        }
    }

    #[cold]
    fn invalid_tag(
        &mut self,
        tag: &Tag,
        fallback: TextRange,
        message: &str,
        note: impl Into<String>,
    ) {
        self.diagnostics.push(
            Diagnostic::error(
                Code::ConstraintInvalid,
                tag.range.unwrap_or(fallback).in_source(self.source),
                message,
            )
            .with_note(note),
        );
    }
}

/// A note with the value a tag has.
fn found(tag: &Tag) -> String {
    match &tag.value {
        Some(value) => format!("found `{value}`"),
        None => "the tag has no value".to_owned(),
    }
}
