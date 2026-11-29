library ParameterDefaultNotConstant

parameter P Integer default X
parameter Q Integer default P
codesystem CS: 'urn:cs'
parameter R default CS

define X: 1
