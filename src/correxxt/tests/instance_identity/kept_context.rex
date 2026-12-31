/* A call context that the main activity's native call keeps, used by the native calls of the
   activity that `start` makes.
   spec: native.threads.context.deviation.24 */
numeric digits 12
numeric fuzz 2
numeric form engineering
x = 'before'
k = .keeper~new
asker = k~start('ask')
call KcKeep k, 'KEPT'
say asker~result x
::requires 'keptcontext' LIBRARY
::class keeper
::method init
  expose ready
  ready = .eventsemaphore~new
::method kept unguarded
  expose ready
  ready~post
  return 0
::method ask unguarded
  expose ready
  ready~wait
  line = KcSettings() 'numeric' digits() fuzz() '/'
  do query = 1 to 8
    line = line self~one(query)
  end
  call KcRelease
  return line
::method one unguarded
  use arg query
  signal on syntax
  return 'answered' KcAsk(query)
syntax:
  return condition('o')~code
