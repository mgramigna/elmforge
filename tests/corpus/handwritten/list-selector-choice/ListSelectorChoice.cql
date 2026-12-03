library ListSelectorChoice

parameter IsChoice Choice<Integer, String>

define Mixed: { 1, 'a', null }

// No alternative is lost.
define WithChoice: { 1, IsChoice }
