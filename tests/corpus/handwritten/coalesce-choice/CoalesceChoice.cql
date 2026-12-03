library CoalesceChoice

parameter IsChoice Choice<Integer, String>

define Value: Coalesce(IsChoice, 1)
