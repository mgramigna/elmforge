library TerminologyWrongKind

codesystem CS: 'urn:cs'
code C: 'x' from Nope
code D: 'y' from CS
concept K: { CS, D }
valueset V: 'urn:vs' codesystems { D }

define X: K
