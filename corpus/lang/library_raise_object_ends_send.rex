/* A condition object that an extension raises ends a message's send: the
   object that the message answers keeps the entries of the one raised. */
given = .directory~new
given~condition = 'SYNTAX'
given~code = 93.900
given~additional = .array~of('given')
given~own = 'kept'
messages = .array~of(.message~new(.t~new, 'raise', 'I', given), -
  .message~new(.t~new, 'send', 'I', .message~new(.t~new, 'raise', 'I', given)))
do m over messages
  do
    m~send
  catch syntax
    nop
  end
  given~own = 'changed'
  c = m~errorCondition
  say c~code c~own c~additional[1] (c == given) c~stackFrames~items c~traceback~items
end
::class t
::method raise external "LIBRARY orxmethod TestRaiseConditionObject"
::method send
  use arg m
  m~send
