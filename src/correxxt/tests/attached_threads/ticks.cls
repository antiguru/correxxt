/* The object the attached threads send to: it counts the TICKs and answers the count, keeps the
   thread number of the last, raises SYNTAX 40 on BOOM, says what SHOW is given, on INNER detaches
   the thread running it, on SLOW notes that it started, sleeps two seconds and says it is done,
   and on JOIN, unguarded so that a TICK may run meanwhile, calls AtTickJoin on itself.
   The rest are unguarded unless they say otherwise. NAP notes that it naps, sleeps a second and
   notes that it napped. LIFOA notes that it started, calls AtStart, waits until LIFOB has
   started, then sleeps a second and adds `a` to ORDER; LIFOB notes that it started, sleeps two
   seconds and adds `b`. HOLD, guarded, has a thread send TICK and runs Rexx
   code for a second, and BUSY, guarded, runs Rexx code for a second. SERVE has a thread send
   AWAITREPLY, runs Rexx code until that is about to wait and answers `served`, and AWAITREPLY says
   the result of the message MSG. AWAITSEM waits on the event semaphore SEM and says so, MAINWAIT does so for
   up to ten seconds, POSTSEM posts it, and POSTNAP posts it, sleeps a second and says it ends.
   SLEEPY, guarded, sleeps a second. HOLDLATER, guarded, has a thread send LATER and runs Rexx
   code until that is about to wait, and LATER sends TICK, from inside its own method. AWAITFLAG
   waits, with GUARD OFF WHEN, until the attribute FLAG is 1 and says so. AWAITREPLY, LATER and
   AWAITFLAG set WAITS in .environment to 1 when they are about to wait. THREE says `one`, `two`
   and `three`, one clause each, and SPIN calls AtStart and loops for ever. HALTSELF calls AtHaltIdle on the
   thread context of the thread running it, then says `after`. LONG calls AtStart, loops in Rexx
   until AtReleased sees that the misuse calls returned, and says `long done`. STALLED calls
   AtAwaitRelease, then says `released`. All six are unguarded. */
::requires 'attach' LIBRARY
::class ticks public
::attribute count
::attribute thread
::attribute started
::attribute napping
::attribute napped
::attribute astarted
::attribute bstarted
::attribute order
::attribute msg
::method init
  expose count started napping napped astarted bstarted order sem
  count = 0
  started = 0
  napping = 0
  napped = 0
  astarted = 0
  bstarted = 0
  order = ''
  sem = .eventsemaphore~new
::method inner
  return AtDetachHere()
::method join unguarded
  return AtTickJoin(self)
::method slow unguarded
  expose started
  started = 1
  call SysSleep 2
  say 'slow done'
::method tick
  expose count thread
  count = count + 1
  thread = .context~thread
  return count
::method boom
  raise syntax 40.1 array ('BOOM')
::method show
  say 'shown' arg(1)
::method nap unguarded
  expose napping napped
  napping = 1
  call SysSleep 1
  napped = 1
::method lifoa unguarded
  expose astarted bstarted order
  astarted = 1
  call AtStart
  do until bstarted
    call SysSleep 0.05
  end
  call SysSleep 1
  order = strip(order 'a')
::method lifob unguarded
  expose bstarted order
  bstarted = 1
  call SysSleep 2
  order = strip(order 'b')
::method hold
  call AtSend self, 'TICK'
  call time 'R'
  do until time('E') > 1
  end
::method serve unguarded
  .environment~waits = 0
  call AtSend self, 'AWAITREPLY'
  do until .environment~waits = 1
  end
  return 'served'
::method awaitreply unguarded
  expose msg
  .environment~waits = 1
  say 'got' msg~result
::method awaitsem unguarded
  expose sem
  sem~wait
  say 'sem seen'
::method mainwait unguarded
  expose sem
  sem~wait(10)
  say 'sem seen'
::method postsem unguarded
  expose sem
  sem~post
::method postnap unguarded
  expose sem
  sem~post
  call SysSleep 1
  say 'callback ends'
::method busy
  call time 'R'
  do until time('E') > 1
  end
::method sleepy
  call SysSleep 1
::method holdlater
  .environment~waits = 0
  call AtSend self, 'LATER'
  do until .environment~waits = 1
  end
::method later unguarded
  .environment~waits = 1
  return self~tick
::attribute flag
::method awaitflag unguarded
  expose flag
  .environment~waits = 1
  guard off when flag = 1
  say 'flag seen'
::method three unguarded
  say 'one'
  say 'two'
  say 'three'
::method spin unguarded
  call AtStart
  do forever
  end
::method haltself unguarded
  call AtHaltIdle 0
  say 'after'
::method long unguarded
  call AtStart
  do until AtReleased() == 1
    nop
  end
  say 'long done'
::method stalled unguarded
  call AtAwaitRelease
  say 'released'
