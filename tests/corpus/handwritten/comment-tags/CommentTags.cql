/*
@author: Somebody
 * @description: Reads tags
 * over two lines
@flag
*/
library CommentTags

/* @update: one */
using FHIR version '4.0.1'

// @line: in a line comment
include FHIRHelpers version '4.0.1'

/*
@id
@on: @2020-01-01
*/
codesystem CS: 'urn:cs'

/* @parameter: "Measurement Period" [@2019, @2020] */
parameter Period Interval<Integer> /* @inside: the declaration */ default Interval[1, 2]

/* @context: tags of a context are dropped */
context Patient

/* not a tag: someone@example.com */
define None: 1

/*
@a: 1
@b: 2 */
define Two: 1

/* @function */
define function F(x Integer): x

define Plain: F(1)

// FHIRHelpers tags itself so that its functions may be called fluently.
define Fluent: Patient.gender.ToString()
