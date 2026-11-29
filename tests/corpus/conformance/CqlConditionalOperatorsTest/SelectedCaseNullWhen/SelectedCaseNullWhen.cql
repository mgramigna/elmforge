library SelectedCaseNullWhen

define "selected case.SelectedCaseNullWhen":
  case 5 when (null as Integer) then 12 when 5 then 99 else 0 end
