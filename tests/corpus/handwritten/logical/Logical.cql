library Logical version '1.0.0'

define "And": true and false
define "Or": true or false
define "Xor": true xor false
define "Not": not true
define "Implies": true implies false
define "AndNullLeft": null and true
define "AndNullRight": true and null
define "AndNullBoth": null and null
define "OrNull": false or null
define "XorNull": null xor (null)
define "ImpliesNull": null implies true
define "NotNull": not null
define "NullRef": "Null"
define "Null": null
define "ViaReferences": "NullRef" and "And"
