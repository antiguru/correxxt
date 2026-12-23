/* The objects a RAISE supplies reach the trap that takes the condition after
   the failed send it ended has been settled, with or without notifiers. */
o = .thing~new
signal on any name plain
.message~new(.t~new, 'f', 'I', o)~send
plain:
c = condition('O')
say 'plain' c~code (c~additional[2] == o) c~additional[2]~class~id c~description~class~id
c~additional[2]~name = 'reached'
say o~name
m = .message~new(.t~new, 'f', 'I', o)~~notify(.n~new)
signal on syntax name notified
m~send
notified:
c = condition('O')
e = m~errorCondition
say 'trap' c~code (c~additional[2] == o) c~additional[2]~class~id c~description~class~id
say 'message' e~code (e~additional[2] == o) (e~additional == c~additional)
exit
::class t
::method f
  use arg o
  raise syntax 93.964 array('a', o) description (.thing~new)
::class thing
::attribute name
::class n inherit MessageNotification
::method messageComplete
  say 'notified' arg(1)~errorCondition~description~class~id
