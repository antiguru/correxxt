/* A send typed at an interactive pause that fails is settled when the line
   ends, before the error is reported; a notifier's error is reported in its
   place. The trace output, whose wording is the interpreter's own, is dropped. */
.debuginput~destination(.in~new(.array~of('m~send', 'say "typed" m~completed m~hasError (m~errorCondition~code)', 'b~send', 'say "typed b" b~completed b~hasError', '')))
.traceoutput~destination(.sh~new)
m = .message~new(.t~new, 'bad'); m~notify(.n~new)
b = .message~new(.t~new, 'bad'); b~notify(.badn~new)
trace ?a
nop
trace off
say 'after' m~completed m~hasError (m~errorCondition~code) b~completed b~hasError (b~errorCondition~code)
exit
::class t
::method bad
  x = 1/0
::class n inherit MessageNotification
::method messageComplete
  say 'notified' arg(1)~completed arg(1)~hasError
::class badn inherit MessageNotification
::method messageComplete
  raise syntax 93.900 array('refused')
::class in
::method init
  expose a i
  use arg a
  i = 0
::method linein
  expose a i
  i += 1
  if i > a~items then return ''
  return a[i]
::class sh
::method lineout
  return 0
