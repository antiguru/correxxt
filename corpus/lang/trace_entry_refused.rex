/* A .TRACEOUTPUT destination that refuses a method's >I> line by raising
   HALT: after the TRACE instruction's announcement no <I< line follows, after
   the package's ::OPTIONS TRACE announcement and the TRACE function's one
   does. The destination shows only the >I> and <I< lines it gets. */
signal on syntax name s1
.traceOutput~destination(.d~new)
say .w~new~instruction
s1: .traceOutput~destination
say 'instruction:' condition('o')~code
signal on syntax name s2
.traceOutput~destination(.d~new)
say .w~new~fragment
s2: .traceOutput~destination
say 'fragment:' condition('o')~code
signal on syntax name s3
.traceOutput~destination(.d~new)
say .p~new~packaged
s3: .traceOutput~destination
say 'packaged:' condition('o')~code
signal on syntax name s4
.traceOutput~destination(.d~new)
say .w~new~function
s4: .traceOutput~destination
say 'function:' condition('o')~code
exit
::requires 'trace_entry_refused.cls'
::class w
::method instruction
  trace l
  return 1
::method fragment
  interpret 'trace l'
  return 1
::method function
  old = trace('L')
  return 1
::class d
::method init
  expose refused
  refused = 0
::method lineout unguarded
  expose refused
  use arg t
  if pos('>I>', t) = 0 & pos('<I<', t) = 0 then return 0
  say 'dest got:' word(t, 1)
  if pos('>I>', t) > 0 & \ refused then do
    refused = 1
    raise halt
  end
  return 0
