-- Main fails inside the pinned yield of a started activity spinning inside
-- a comparator, having started another that fails later: main's report comes
-- first, as main's end is answered as soon as the spinning activity returns.
g = .flag~new
g~start('spin')
do while g~started == 0
end
g~done = 1
.flag~new~start('boom')
say 1/0
::class flag
::attribute started unguarded
::attribute done unguarded
::method init
  expose started done
  started = 0
  done = 0
::method spin unguarded
  self~started = 1
  .array~of(1, 2)~sortWith(.spinning~new(self))
  say 'spin ended'
::method boom unguarded
  call syssleep 0.2
  return 1/0
::class spinning
::method init
  expose on
  use arg on
::method compare
  expose on
  do while \on~done; end
  return -1
