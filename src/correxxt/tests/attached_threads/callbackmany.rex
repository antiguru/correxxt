/* 48 activities add to one guarded counter, twelve of them from a library's callbacks. */
.local~shared = .counter~new
workers = .array~new
do 12
  workers~append(.worker~new~start('plain'))
  workers~append(.worker~new~start('calls'))
  workers~append(.worker~new~start('plain'))
  workers~append(.worker~new~start('plain'))
end
do worker over workers
  worker~wait
end
say 'total' .shared~count
::requires 'attach' LIBRARY
::class counter
::method init
  expose count
  count = 0
::method increment
  expose count
  before = count
  before += 1
  count = before
::attribute count get
::class worker
::method plain
  do 60
    .shared~increment
    .shared~increment
  end
::method calls
  do 60
    call AtPauseCall 1, .routines~adds
  end
::routine adds
  .shared~increment
  .shared~increment
  return 0
