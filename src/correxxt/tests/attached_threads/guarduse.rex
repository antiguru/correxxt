/* What makes a guarded method of the extension take its lock. LOOK, which the method sends, starts
   a guarded method of the object on another activity and notes whether it could run. */
do steps over .array~of('vs-s', 'svs', 'sps', 'sds', 'srs', 'sSs', 'scs', 's+s', '-svs', 'v-vs')
  say steps':' look(steps)
end
say 'names a variable cannot have:' look('12345678s')
o = .o~new; w = .watch~new(o)
o~cself(w)
say 'a declared CSELF:' w~seen
exit
look: procedure
  parse arg steps
  o = .o~new; w = .watch~new(o)
  o~steps(steps, w)
  return w~seen
::requires 'attach' LIBRARY
::class o
::method steps external 'LIBRARY attach AtSteps'
::method cself external 'LIBRARY attach AtCSelf'
::method probe
  return 1
::class watch
::attribute seen get
::method init
  expose o seen
  use arg o
  seen = ''
::method look unguarded
  expose o seen
  m = .message~new(o, 'PROBE')
  m~start
  do 50 until m~completed
    call SysSleep 0.005
  end
  seen = (seen word('held free', 1 + m~completed))~strip
