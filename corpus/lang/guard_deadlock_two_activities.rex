/* Two activities each holding one object's guard and sending a guarded
   method to the other's: the second to wait closes the cycle and raises
   98.905 in the method it entered. Which of the two that is differs from
   run to run, so the lines name neither. */
both = .meeting~new(2)
a = .k~new
b = .k~new
m1 = a~start('hold', b, both)
m2 = b~start('hold', a, both)
m1~wait
m2~wait
say 'end'
::class k
::method hold
  use arg other, both
  both~arrive
  say 'sends'
  other~poke
  say 'done'
::method poke
  say 'poked'
::class meeting
::method init
  expose expected arrived
  use arg expected
  arrived = 0
::method arrive
  expose expected arrived
  arrived += 1
  guard on when arrived = expected
