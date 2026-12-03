//! A checked Library's interface: what a Library that includes it can see (ADR 0009).
//!
//! The interface outlives the Library's Checked Trees, which are dropped once it is checked. It
//! records every declaration, private ones too, so an access to one can be reported as private
//! rather than missing. A declaration that failed is recorded as such, so references to it fail
//! silently in the includer (ADR 0007).

use std::collections::{HashMap, HashSet};

use crate::check::{RefKind, SpecificContext};
use crate::syntax::ast::Access;
use crate::types::TypeId;

#[derive(Debug, Default)]
pub(crate) struct Interface {
    members: HashMap<String, Member>,
    functions: HashMap<String, Vec<FunctionSig>>,
    failed_functions: HashSet<String>,
    /// Whether every function may be called with fluent syntax, even one not declared `fluent`.
    pub(crate) allow_fluent: bool,
}

/// One named declaration other than a function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Member {
    Declared {
        kind: RefKind,
        /// The error type when the declaration failed.
        ty: TypeId,
        access: Access,
        /// The context an expression is in, unless that is Unfiltered.
        context: Option<SpecificContext>,
    },
    /// A declaration that failed to parse or that Elmforge cannot compile yet.
    Failed,
}

/// One function overload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FunctionSig {
    pub(crate) params: Vec<TypeId>,
    /// The error type when the function failed.
    pub(crate) result: TypeId,
    pub(crate) fluent: bool,
    pub(crate) access: Access,
}

impl Interface {
    pub(crate) fn new(allow_fluent: bool) -> Self {
        Self {
            allow_fluent,
            ..Self::default()
        }
    }

    /// Records a declaration; the first of several with one name keeps it.
    pub(crate) fn declare(&mut self, name: &str, member: Member) {
        self.members.entry(name.to_owned()).or_insert(member);
    }

    pub(crate) fn declare_function(&mut self, name: &str, sig: FunctionSig) {
        self.functions.entry(name.to_owned()).or_default().push(sig);
    }

    pub(crate) fn fail_function(&mut self, name: &str) {
        self.failed_functions.insert(name.to_owned());
    }

    pub(crate) fn member(&self, name: &str) -> Option<Member> {
        self.members.get(name).cloned()
    }

    /// The overloads named `name`, in source order.
    pub(crate) fn functions(&self, name: &str) -> &[FunctionSig] {
        self.functions.get(name).map_or(&[], Vec::as_slice)
    }

    /// Whether a function named `name` failed, so a call that matches nothing is not reported.
    pub(crate) fn has_failed_function(&self, name: &str) -> bool {
        self.failed_functions.contains(name)
    }
}
