/* t04: r[instr.throw.information]. */
limit = 80
do reading over .array~of(65, 140)
  do
    say reading "gives" drain(reading, limit)
  catch problem = user tooHot
    say "refused:" problem~description
    say problem~thrown problem~propagated problem~position condition("I") sigl
  end
end
exit
::routine drain
  use strict arg degrees, most
  call checkHeat degrees, most
  return "a cup"
::routine checkHeat
  use strict arg degrees, most
  if degrees > most then
    throw user tooHot description (degrees - most "degrees over")
  return
