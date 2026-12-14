/// The edition of the CQL specification that ELM is written for.
///
/// The wire types cover both editions at once. Each node reports the edition it needs through
/// [`MinVersion`]; enforcing it is left to the producer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LanguageVersion {
    /// CQL 1.5.3, as the reference translator writes it.
    V1_5,
    /// CQL 2.0.0, including its trial-use additions.
    V2_0,
}

impl std::fmt::Display for LanguageVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::V1_5 => "1.5",
            Self::V2_0 => "2.0",
        })
    }
}

/// The oldest [`LanguageVersion`] that has this node.
pub trait MinVersion {
    /// The oldest edition that defines this node and every field it has set.
    ///
    /// This looks at the node itself, not its children.
    fn min_version(&self) -> LanguageVersion;
}

impl crate::Library {
    /// Checks every populated node and field against the requested edition.
    ///
    /// Returns the name of a concrete ELM type that needs a newer edition, including when
    /// the type itself is older and only a field on it needs the newer edition.
    pub fn check_version(&self, version: LanguageVersion) -> Result<(), &'static str> {
        use crate::generated::VersionNode;

        let mut pending = vec![VersionNode::Library(self)];
        while let Some(node) = pending.pop() {
            node.check(version, &mut pending)?;
        }
        Ok(())
    }
}
