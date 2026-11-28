library DelimitedForwardReference

// The Reference Translator cannot resolve a forward reference to a delimited name.
define A: `B`
define `B`: 1
