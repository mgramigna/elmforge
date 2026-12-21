//! Contexts: what each `context` declaration names, references between contexts, and the age
//! functions, which take the birth date of the context's subject.
//!
//! Models declare the contexts there are, `Unfiltered` apart (02-authorsguide#context). In the
//! Unfiltered context, a reference to an expression in a specific one is evaluated for every
//! subject: a list of its values, or its own type when that is a list. A specific context may refer
//! to itself and to Unfiltered, but not to another specific one (02-authorsguide#retrieve-context).
//! The translator takes any class type for a context, and lets any context refer to any other.

use std::sync::Arc;

use super::{CheckedKind, Checker, NodeId, NodeKind, RefKind};
use crate::bind::Binding;
use crate::catalog::OperatorName;
use crate::diagnostic::{Code, Diagnostic};
use crate::model::Loaded;
use crate::resolve::{self, Choice};
use crate::source::TextRange;
use crate::syntax::ast::{self, DefinitionKind, PathStep, Precision};
use crate::types::TypeId;

/// A context other than Unfiltered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SpecificContext {
    /// The name without a model.
    name: Arc<str>,
    /// The type of its subject; the error type when the declaration failed.
    subject: TypeId,
}

impl SpecificContext {
    /// Whether a definition in this context may refer to one in `other`. A failed context has
    /// been reported.
    fn reaches(&self, other: &Self) -> bool {
        self == other || self.subject == TypeId::ERROR || other.subject == TypeId::ERROR
    }
}

/// `AgeIn<precision>s[At]`, or `CalculateAgeIn<precision>s[At]`, which is given the birth date.
#[derive(Debug, Clone, Copy)]
pub(super) struct AgeFunction {
    precision: Precision,
    /// Whether the birth date is the first argument.
    calculate: bool,
    /// Whether the date to calculate the age at is an argument.
    at: bool,
}

impl AgeFunction {
    /// The age function called `name` (09-b-cqlreference#age and the next three).
    pub(super) fn named(name: &str) -> Option<Self> {
        let (calculate, rest) = match name.strip_prefix("CalculateAgeIn") {
            Some(rest) => (true, rest),
            None => (false, name.strip_prefix("AgeIn")?),
        };
        let (at, precision) = match rest.strip_suffix("At") {
            Some(precision) => (true, precision),
            None => (false, rest),
        };
        let precision = match precision {
            "Years" => Precision::Year,
            "Months" => Precision::Month,
            "Weeks" => Precision::Week,
            "Days" => Precision::Day,
            "Hours" => Precision::Hour,
            "Minutes" => Precision::Minute,
            "Seconds" => Precision::Second,
            _ => return None,
        };
        Some(Self {
            precision,
            calculate,
            at,
        })
    }

    /// Its overloads. Ages in hours and smaller units need a `DateTime`.
    fn signatures(self) -> Vec<Vec<TypeId>> {
        let operands = usize::from(self.calculate) + usize::from(self.at);
        if operands == 0 {
            return vec![Vec::new()];
        }
        let time = matches!(
            self.precision,
            Precision::Hour | Precision::Minute | Precision::Second
        );
        let types: &[TypeId] = if time {
            &[TypeId::DATE_TIME]
        } else {
            &[TypeId::DATE, TypeId::DATE_TIME]
        };
        types.iter().map(|&ty| vec![ty; operands]).collect()
    }

    /// The type of birth date it takes without an argument of that type: a Date for `AgeInYears`
    /// and `AgeInMonths`, else a `DateTime` (09-b-cqlreference#age).
    fn birth_date_type(self) -> TypeId {
        match self.precision {
            Precision::Year | Precision::Month => TypeId::DATE,
            _ => TypeId::DATE_TIME,
        }
    }
}

impl Checker<'_> {
    /// Finds what each `context` declaration names, reporting each name that fails once.
    pub(super) fn resolve_contexts(&mut self) {
        let mut failed: Vec<String> = Vec::new();
        for context in &self.library.contexts {
            let subject = if context.is_unfiltered() {
                None
            } else if failed.contains(&context.text()) {
                Some(TypeId::ERROR)
            } else {
                Some(self.subject(context))
            };
            if subject == Some(TypeId::ERROR) {
                failed.push(context.text());
            }
            self.contexts.push(subject.map(|subject| SpecificContext {
                name: context.name.value.as_str().into(),
                subject,
            }));
        }
    }

    /// The type of the subject that a Model used declares for `context`; the error type once
    /// reported.
    fn subject(&mut self, context: &ast::Context) -> TypeId {
        let name = &context.name.value;
        let qualifier = context.model.as_ref();
        // The qualifier is the local name of a model used: its alias, if it has one.
        if self.version == crate::LanguageVersion::V2_0
            && let Some(model) = qualifier
            && model.value != "System"
            && !self
                .models_in_effect()
                .any(|(using, _)| using.local_name().value == model.value)
        {
            self.diagnostics.push(
                Diagnostic::error(
                    Code::UnresolvedName,
                    model.range.in_source(self.source),
                    format!("no model named `{}` is declared", model.value),
                )
                .with_note(format!("declare it with `using {}`", model.value)),
            );
            return TypeId::ERROR;
        }
        let mut found: Vec<TypeId> = Vec::new();
        for (using, loaded) in self.models_in_effect() {
            if qualifier.is_some_and(|wanted| wanted.value != using.local_name().value) {
                continue;
            }
            let Loaded::Model(model) = loaded else {
                continue;
            };
            if let Some(subject) = model.context(name).map(|context| context.subject)
                && !found.contains(&subject)
            {
                found.push(subject);
            }
        }
        let diagnostic = match found.as_slice() {
            &[subject] => return subject,
            // The context may be one of a model that failed to load.
            [] if self.failed_using(context.model.as_ref()) => return TypeId::ERROR,
            [] => Diagnostic::error(
                Code::UnresolvedName,
                context.name.range.in_source(self.source),
                format!("no model used declares a context named `{name}`"),
            ),
            _ => Diagnostic::error(
                Code::AmbiguousTypeName,
                context.name.range.in_source(self.source),
                format!("the context name `{name}` is ambiguous"),
            ),
        };
        self.diagnostics.push(diagnostic);
        TypeId::ERROR
    }

    /// The definition of the subject of the context at `index`.
    pub(super) fn context(&self, index: usize) -> (TypeId, Option<CheckedKind>) {
        let context = self.contexts.get(index).and_then(Option::as_ref);
        let subject = context.map_or(TypeId::ERROR, |context| context.subject);
        if subject == TypeId::ERROR {
            return (TypeId::ERROR, None);
        }
        let model = self.types.model(subject);
        let template = model.and_then(|model| model.type_at(subject)?.identifier.clone());
        (subject, Some(CheckedKind::Context { template }))
    }

    /// The specific context that the definition being checked is in.
    fn current_context(&self) -> Option<&SpecificContext> {
        let &(index, _) = self.in_progress.last()?;
        let context = self.library.context_index_of(index)?;
        self.contexts.get(context)?.as_ref()
    }

    /// The specific context that the expression defined at `index` is in.
    pub(super) fn context_of_member(&self, index: usize) -> Option<&SpecificContext> {
        let context = match self.library.definitions.get(index)?.kind {
            DefinitionKind::Expression(_) => self.library.context_index_of(index)?,
            DefinitionKind::Context(context, _) => context,
            _ => return None,
        };
        self.contexts.get(context)?.as_ref()
    }

    /// The type of a reference, at `range`, to the definition at `target`, which has type `ty`.
    #[inline(never)]
    pub(super) fn local_in_context(
        &mut self,
        target: usize,
        ty: TypeId,
        range: TextRange,
    ) -> TypeId {
        let context = self.context_of_member(target).cloned();
        self.in_context(context.as_ref(), ty, range)
    }

    /// The type of a reference, at `range`, to an expression of type `ty` in the specific context
    /// `to`, or in Unfiltered; the error type once reported.
    #[inline(never)]
    pub(super) fn in_context(
        &mut self,
        to: Option<&SpecificContext>,
        ty: TypeId,
        range: TextRange,
    ) -> TypeId {
        let Some(to) = to.filter(|_| ty != TypeId::ERROR) else {
            return ty;
        };
        match self.current_context() {
            None if self.types.element(ty).is_some() => ty,
            None => self.types.list(ty),
            Some(from) if from.reaches(to) => ty,
            Some(from) => {
                let diagnostic = Diagnostic::error(
                    Code::ContextMismatch,
                    range.in_source(self.source),
                    format!(
                        "an expression in the {} context cannot refer to one in the {} context",
                        from.name, to.name
                    ),
                )
                .with_note("only the Unfiltered context may refer to other contexts");
                self.diagnostics.push(diagnostic);
                TypeId::ERROR
            }
        }
    }

    /// A call of an age function: `CalculateAge` or `CalculateAgeAt` with its precision.
    #[inline(never)]
    pub(super) fn age(
        &mut self,
        function: AgeFunction,
        mut args: Vec<NodeId>,
        call: &ast::Call,
    ) -> (NodeKind, TypeId) {
        let error = (NodeKind::Error, TypeId::ERROR);
        let signatures = function.signatures();
        let types: Vec<TypeId> = args.iter().map(|&id| self.ty(id)).collect();
        let overloads: Vec<&[TypeId]> = signatures.iter().map(Vec::as_slice).collect();
        let chosen = match resolve::resolve_signatures(self.env(), &overloads, &types) {
            Choice::Resolved(chosen) => chosen,
            choice => {
                self.report_age_call(&choice, &signatures, &types, &call.name);
                return error;
            }
        };
        let params = overloads[chosen.index];
        for ((arg, &conversion), &param) in args.iter_mut().zip(&chosen.conversions).zip(params) {
            *arg = self.convert(*arg, conversion, param);
        }
        if !function.calculate {
            let Some(birth_date) = self.birth_date(&call.name) else {
                return error;
            };
            let param = params.first().copied();
            let target = param.unwrap_or_else(|| function.birth_date_type());
            let birth_date = self.converted(birth_date, target, "the birth date");
            args.insert(0, birth_date);
        }
        let name = if function.at {
            OperatorName::CalculateAgeAt
        } else {
            OperatorName::CalculateAge
        };
        let checked = self.operator(name, args, call.range);
        super::with_precision(checked, Some(function.precision))
    }

    #[cold]
    #[inline(never)]
    fn report_age_call(
        &mut self,
        choice: &Choice,
        signatures: &[Vec<TypeId>],
        args: &[TypeId],
        name: &ast::Text,
    ) {
        let shown = self.shown(args);
        let name_text = &name.value;
        let (code, message, verb) = if matches!(choice, Choice::Ambiguous(_)) {
            (
                Code::AmbiguousCall,
                format!("the call to {name_text} with ({shown}) is ambiguous"),
                "matches",
            )
        } else {
            (
                Code::NoMatchingOverload,
                format!("no overload of {name_text} takes ({shown})"),
                "is a candidate",
            )
        };
        let mut diagnostic = Diagnostic::error(code, name.range.in_source(self.source), message);
        for signature in signatures {
            diagnostic =
                diagnostic.with_note(format!("{name_text}({}) {verb}", self.shown(signature)));
        }
        self.diagnostics.push(diagnostic);
    }

    /// The birth date of the current context's subject, as its Model Info names it, for a call of
    /// `function`; `None` once reported. It is read as one property, as the translator has it.
    fn birth_date(&mut self, function: &ast::Text) -> Option<NodeId> {
        let range = function.range;
        let Some((context, path)) = self.birth_date_path() else {
            let message = match self.current_context() {
                Some(context) if context.subject == TypeId::ERROR => return None,
                Some(context) => format!(
                    "`{}` needs a birth date, which the {} context has none of",
                    function.value, context.name
                ),
                None => format!(
                    "`{}` needs a birth date, which the Unfiltered context has none of",
                    function.value
                ),
            };
            self.diagnostics.push(Diagnostic::error(
                Code::BirthDateUnavailable,
                range.in_source(self.source),
                message,
            ));
            return None;
        };
        let name = ast::Text {
            value: context.name.to_string(),
            range,
        };
        if let Some(constant) = self.constant {
            self.report_non_constant(constant, &name, RefKind::Expression);
            return None;
        }
        let ty = self.path_type(context.subject, &path_steps(&path, range))?;
        let kind = NodeKind::Ref {
            kind: RefKind::Expression,
            name: name.value,
            library: None,
        };
        let subject = self.push_synthesized(kind, context.subject, range);
        let kind = NodeKind::Element {
            source: super::ElementOf::Node(subject),
            path,
        };
        Some(self.push_synthesized(kind, ty, range))
    }

    /// The current context and its birth date's path, when its name is that of its subject's
    /// definition.
    fn birth_date_path(&self) -> Option<(SpecificContext, String)> {
        let context = self.current_context()?;
        let path = self
            .models
            .iter()
            .find_map(|model| {
                model
                    .context(&context.name)
                    .filter(|c| c.subject == context.subject)
            })?
            .birth_date
            .clone()?;
        let Some(Binding::Definition(target)) = self.bound.lookup(&context.name) else {
            return None;
        };
        (matches!(
            self.library.definitions.get(target)?.kind,
            DefinitionKind::Context(..)
        ) && self.context_of_member(target) == Some(context))
        .then(|| (context.clone(), path))
    }
}

/// The steps of a path in a Model Info, each at `range`.
pub(super) fn path_steps(path: &str, range: TextRange) -> Vec<PathStep> {
    path.split('.')
        .map(|name| {
            PathStep::Element(ast::Text {
                value: name.to_owned(),
                range,
            })
        })
        .collect()
}
