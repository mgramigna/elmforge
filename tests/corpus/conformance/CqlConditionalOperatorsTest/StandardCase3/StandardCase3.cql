library StandardCase3

define "standard case.StandardCase3":
  case
  					when null ~ 10 then null + 10
  					when null ~ 5 then 5
  					else 5 + 10
  				end
