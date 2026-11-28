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

/// The oldest [`LanguageVersion`] that has this node.
pub trait MinVersion {
    /// The oldest edition that defines this node and every field it has set.
    ///
    /// This looks at the node itself, not its children.
    fn min_version(&self) -> LanguageVersion;
}
