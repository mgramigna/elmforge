library TerminologySpecElements version '1.0.0'

// The `name` element of every Vocabulary type, and `codesystems` of ValueSet, which the spec
// declares but the translator's System Model Info leaves out.
codesystem "LOINC": 'http://loinc.org'
valueset "Labs": 'urn:oid:1.2.3' codesystems { "LOINC" }

define "CodeSystemName": CodeSystem { id: 'http://loinc.org', name: 'Logical Observation Identifiers' }
define "ValueSetName": ValueSet { id: 'urn:oid:1', version: '1', name: 'Laboratory tests' }
define "ValueSetCodeSystems": ValueSet {
  id: 'urn:oid:1',
  codesystems: { CodeSystem { id: 'http://loinc.org', version: '2.76' } }
}
define "NameOfInstance": "ValueSetName".name
define "CodeSystemsOfInstance": "ValueSetCodeSystems".codesystems
define "NameOfValueSetRef": "Labs".name
define "NameOfCodeSystemRef": "LOINC".name
