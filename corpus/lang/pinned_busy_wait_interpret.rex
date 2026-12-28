-- A started activity busy-waiting inside INTERPRET ends once the
-- activity that sets its flag has run, at one of its clause boundaries.
f = .flag~new
a = f~start('waitForFlag')
f~start('setFlag')
say a~result
::class flag
::attribute done unguarded
::method init
  expose done
  done = 0
::method waitForFlag unguarded
  interpret "do while \self~done; end"
  return 'A ended'
::method setFlag unguarded
  self~done = 1
