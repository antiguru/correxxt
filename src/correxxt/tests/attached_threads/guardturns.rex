/* Three activities call one object's guarded method, each time from a comparator, and each call
   sends messages that sleep while it holds the lock. */
o = .o~new
running = .array~new
do 3
  running~append(.worker~new~start('run', o))
end
do each over running
  each~result
end
say 'done' o~most
::requires 'attach' LIBRARY
::class o
::method steps external 'LIBRARY attach AtSteps'
::attribute most unguarded
::attribute inside unguarded
::method init
  expose most inside
  most = 0; inside = 0
::method look unguarded
  expose most inside
  inside += 1
  most = max(most, inside)
  call SysSleep 0.03
  inside -= 1
::class worker
::method run
  use arg o
  do 2
    .array~of(2, 1)~sortWith(.calling~new(o))
  end
::class calling
::method init
  expose o
  use arg o
::method compare
  expose o
  answer = o~steps('bvsbs', o)
  return 0
