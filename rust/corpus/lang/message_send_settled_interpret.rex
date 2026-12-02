/* r[class.message.send.settled]: the string of an INTERPRET is code of its
   own, as an internal routine's is. A send that fails in it is settled as the
   condition leaves the string, after the string's own FINALLY clauses, where
   a CATCH clause or a SIGNAL ON trap outside the string takes the condition,
   wherever the trap was set, and before the FINALLY clauses of the code
   around the string where nothing there takes it; a CATCH clause in the
   string settles it at once. */
m = .message~new(.t~new, 'boom'); m~notify(.n~new)
do
  interpret 'do; m~send; finally; say "text finally" m~completed; end'
catch syntax
  say 'caught' condition('O')~code m~completed
end
do
  call unhandled .message~new(.t~new, 'boom')
catch syntax
  say 'caller caught' condition('O')~code
end
call trapped .message~new(.t~new, 'boom')
call settrap .message~new(.t~new, 'boom')
m = .message~new(.t~new, 'boom'); m~notify(.n~new)
interpret 'do; do; m~send; finally; say "inner finally" m~completed; end;' -
  'catch syntax; say "text caught" m~completed; end'
m = .message~new(.t~new, 'boom'); m~notify(.n~new)
interpret 'do; interpret ''do; m~send; finally; say "inner text finally"' -
  'm~completed; end''; catch syntax; say "outer text caught" m~completed; end'
exit
::routine unhandled
  use arg m
  m~notify(.n~new)
  do
    interpret 'do; m~send; finally; say "text finally" m~completed; end'
  finally
    say 'routine finally' m~completed
  end
::routine trapped
  use arg m
  m~notify(.n~new)
  signal on syntax name t
  interpret 'do; m~send; finally; say "text finally" m~completed; end'
t: say 'trapped' m~completed
  return
::routine settrap
  use arg m
  m~notify(.n~new)
  interpret 'signal on syntax name t; do; m~send; finally;' -
    'say "text finally" m~completed; end'
t: say 'trapped where the text set it' m~completed
  return
::class t
::method boom
  raise syntax 40.1 array('x')
::class n inherit MessageNotification
::method messageComplete
  say 'notified' arg(1)~errorCondition~code
