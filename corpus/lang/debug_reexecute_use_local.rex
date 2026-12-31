/* `=` at the pause after USE LOCAL runs it again, and a name bound to the
   object's pool stays bound. */
o = .k~new
o~m
o~show
::class k
::method m
  use local x
  x = 1
  y = 2
  say 'm' x y
::method show
  expose x y
  say 'show' x y
::options trace ?r
