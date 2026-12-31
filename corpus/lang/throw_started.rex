/* t35: r[instr.throw.threads]. */
parcel = .depot~new~start("ship", 9)
letter = .depot~new~start("ship", 1)
do item over .array~of(letter, parcel)
  item~wait
  do
    say "delivered" item~result
  catch lost = user mislaid
    say lost~condition "-" lost~description lost~thrown lost~propagated condition("I")
  end
  say "completed" item~completed "failed" item~hasError
  if item~hasError then
    say "kept" item~errorCondition~condition item~errorCondition~thrown
end
::class depot
::method ship
  use strict arg weight
  if weight > 5 then throw user mislaid description "the label fell off"
  return weight "kg"
