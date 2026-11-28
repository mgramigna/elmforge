library References version '1'

// Forward references, every identifier spelling, and parentheses.
define "Forward": Later
define Later: "Quoted Name"
define "Quoted Name": (('value'))
define private Hidden: 1.5
define public Shown: (Hidden)
define NullValue: null
define NullRef: NullValue
define "Chain 1": "Chain 2"
define "Chain 2": "Chain 3"
define "Chain 3": true
define defineX: 3
define UsesDefineX: defineX
// A delimited name, referenced only after its definition (see delimited-forward-reference).
define `Delimited`: 'd'
define DelimitedRef: `Delimited`
