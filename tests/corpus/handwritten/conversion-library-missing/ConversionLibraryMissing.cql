library ConversionLibraryMissing

using FHIR version '4.0.1'

parameter Subject FHIR.Patient

define Active: Subject.active and true
