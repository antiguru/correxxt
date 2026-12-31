/* Twenty attached threads' messages wait, each in a guarded method of its own object, for a flag
   the main program sets once all of them have begun.
   spec: native.threads.attach */
.environment~door = .doorway~new
do 20
  call AtSend .visitor~new, 'GO'
end
do until .door~begun = 20
  call SysSleep 0.01
end
say 'all begun'
.door~open
do while AtDone() < 20
  call SysSleep 0.01
end
say 'all ended'
::requires 'attach' LIBRARY
::class visitor
::method go
  .door~visit
::class doorway
::attribute begun get unguarded
::method init
  expose begun open
  begun = 0
  open = 0
::method open
  expose open
  open = 1
::method visit
  expose begun open
  begun = begun + 1
  guard on when open
