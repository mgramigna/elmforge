library ListOperators version '1.0.0'

// Membership binds looser than equality, and set operators tighter than inequality.
define "Membership After Equality": 1 = 1 in { true }
define "Set Before Inequality": { 1 } union { 2 } = { 1, 2 }
define "Pipe": { 1 } | { 2 }
define "Except Chain": { 1, 2, 3 } except { 1 } except { 2 }
define "Contains": { 'a', 'b' } contains 'a'
define "During": { 1 } during { 1, 2 }
define "Properly During": 1 properly during { 1, 2 }
define "Includes Point": { 1, 2 } includes 1
define "Exists Prefix": exists { 1 } and true
define "Not Exists": not exists { }
define "Distinct Takes The Union": distinct { 1, 1 } union { 2 }
define "Flatten": flatten { { 1 }, { 2.0 } }
define "Singleton": singleton from { 1 } + 1
define "Indexer": { 'a', 'b' }[1]
define "Skip": Skip({ 1, 2, 3 }, 1)
define "Take": Take({ 1, 2, 3 }, 2)
define "Take Typed Null": Take({ 1, 2, 3 }, null as Integer)
define "Tail": Tail({ 1, 2, 3 })
define "Average Of Integers": Avg({ 1, 2, 3 })
define "Sum Of Mixed": Sum({ 1, 2.5 })
define "Count": Count({ 1, null })
