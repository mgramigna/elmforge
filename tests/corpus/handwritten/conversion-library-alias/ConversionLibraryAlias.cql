library ConversionLibraryAlias

using FHIR version '4.0.1'

include FHIRHelpers version '4.0.1' called Helpers

parameter Subject FHIR.Patient

define Active: Subject.active and true
