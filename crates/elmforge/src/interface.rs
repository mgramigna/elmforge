//! A checked Library's interface: what a Library that includes it can see (ADR 0009).
//!
//! The interface outlives the Library's Checked Trees, which are dropped once it is checked. It
//! records every declaration, private ones too, so an access to one can be reported as private
//! rather than missing. A declaration that failed is recorded as such, so references to it fail
//! silently in the includer (ADR 0007).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use crate::check::{RefKind, SpecificContext};
use crate::model::Model;
use crate::syntax::ast::Access;
use crate::types::TypeId;

#[derive(Debug, Default)]
pub(crate) struct Interface {
    pub(crate) library: LibraryIdentity,
    members: HashMap<String, Member>,
    functions: HashMap<String, Vec<FunctionSig>>,
    failed_functions: HashSet<String>,
    /// The class types and contexts it declares (CQL 2.0).
    pub(crate) types: DeclaredTypes,
    /// The conversions it declares (CQL 2.0), in source order.
    pub(crate) conversions: Vec<ConversionSig>,
    /// Whether every function may be called with fluent syntax, even one not declared `fluent`.
    pub(crate) allow_fluent: bool,
}

/// The name and version that a Library declares.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct LibraryIdentity {
    pub(crate) name: String,
    pub(crate) version: Option<String>,
}

/// A function that a conversion names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FunctionId {
    pub(crate) library: LibraryIdentity,
    pub(crate) name: String,
    pub(crate) params: Vec<TypeId>,
}

/// One conversion declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ConversionSig {
    pub(crate) from: TypeId,
    pub(crate) to: TypeId,
    pub(crate) implicit: bool,
    pub(crate) access: Access,
    /// `None` when the declaration failed.
    pub(crate) function: Option<FunctionId>,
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

/// The class types and contexts a Library declares, which make it a model for the Libraries that
/// include it (03-developersguide#multiple-data-models).
#[derive(Debug, Clone, Default)]
pub(crate) struct DeclaredTypes {
    /// `None` when it declares neither a type nor a context, or when every declaration failed.
    pub(crate) model: Option<Arc<Model>>,
    /// By position in the Model: the access level, or `None` once the type's base failed.
    pub(crate) access: Vec<Option<Access>>,
    /// The names of declarations with a syntax error.
    pub(crate) failed: BTreeSet<String>,
    /// The names of the contexts that failed. The Model has the others.
    pub(crate) failed_contexts: BTreeSet<String>,
}

/// What a name means among the types of an included Library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum IncludedTypes {
    /// The public types it may mean: more than one share it as a label.
    Public(Vec<TypeId>),
    /// Only private types have it.
    Private,
    /// A type that failed, which has been reported.
    Failed,
    Missing,
}

impl DeclaredTypes {
    /// The access level of `ty`; `None` for a type that failed, or of another Library.
    fn access(&self, ty: TypeId) -> Option<Access> {
        let index = self.model.as_ref()?.index_of(ty)?;
        self.access.get(index).copied().flatten()
    }

    /// The types that an including Library may mean by `name`: the public ones with that label,
    /// else the one with that name, as [`Model::lookup`] has it. A private type hides nothing.
    pub(crate) fn lookup(&self, name: &str) -> IncludedTypes {
        if self.failed.contains(name) {
            return IncludedTypes::Failed;
        }
        let Some(model) = &self.model else {
            return IncludedTypes::Missing;
        };
        let named = model.named(name);
        let mut found = IncludedTypes::Missing;
        for types in [model.labelled(name), named.as_slice()] {
            let mut public = Vec::new();
            for &ty in types {
                match self.access(ty) {
                    None => return IncludedTypes::Failed,
                    Some(Access::Public) => public.push(ty),
                    Some(Access::Private) => found = IncludedTypes::Private,
                }
            }
            if !public.is_empty() {
                return IncludedTypes::Public(public);
            }
        }
        found
    }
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
    pub(crate) fn new(library: LibraryIdentity, allow_fluent: bool) -> Self {
        Self {
            library,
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
