library TerminologyInstances version '1.0.0'

// Instance selectors of the terminology types, with a model-qualified type name.
define "ValueSetInstance": ValueSet { id: 'urn:oid:1', version: '1' }
define "QualifiedValueSet": System.ValueSet { id: 'urn:oid:1' }
define "CodeSystemInstance": System.CodeSystem { id: 'http://loinc.org', version: '2.76' }
define "QualifiedCode": System.Code { code: '1', system: 's' }
define "ValueSetIsVocabulary": ValueSet { id: 'x' } is Vocabulary
define "ValueSetId": ValueSet { id: 'urn:oid:1' }.id
define "CodeSystemVersion": CodeSystem { id: 'x', version: '1' }.version
