/* The main program waits, inside a comparator that sortWith calls, for the result of a message
   that a started activity sends. The activity sends it, which makes the main program ready, and
   then waits on an event semaphore inside a comparator of its own. Only the main program posts
   the semaphore, once its sort is over, so it has to go on while the activity waits.
   spec: conc.activities.waiting */
.environment~sem = .eventsemaphore~new
m1 = .message~new('abc', 'length')
t = .s~new~start('RUN', m1)
a = .array~of(2, 1)
a~sortWith(.c~new(m1))
say 'main sorted'
.sem~post
say t~result
::requires 'attach' LIBRARY
::class s
::method run
  use arg m1
  m1~send
  b = .array~of(2, 1)
  b~sortWith(.w~new)
  return 'run posted'
::class c
::method init
  expose m
  use arg m
::method compare
  expose m
  use arg l, r
  say 'main got' m~result
  return l - r
::class w
::method compare
  use arg l, r
  .sem~wait
  return l - r
