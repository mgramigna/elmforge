library ContextMismatchIncluded

using FHIR version '4.0.1'

include ContextMismatchLib called Lib

context Practitioner

define B: Lib.A
