/* provide.xml `reqstr`: SAY of an object that has a MAKESTRING shows what that
   answers, and SAY of one that has none shows its `string`, or raises NOSTRING
   where a trap for it is on. */
say .k
say 'request-with' .k~request("STRING")
say 'request-without' .p~request("STRING")
say 'string' .p~string
say 'untrapped' .p
signal on nostring name noStr
say 'trapped' .p
say 'not reached'
exit 0

noStr:
say 'nostring raised'

::class k
::method makeString class
  return "K says hello"

::class p
