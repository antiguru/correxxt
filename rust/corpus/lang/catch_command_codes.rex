/* r[instr.catch.code]: the return code of an ERROR or FAILURE that a
   security manager or a command handler raises is the code a CATCH clause
   compares, as the manager or the handler spelled it. */
src = .array~of( -
  "signal on error", -
  "do v over '04', ' 4', '4.0', 'x4', '4'", -
  "  do; 'cmd error' v; catch error 4; say 'manager error 4 ['rc']'; catch error 04; say 'manager error 04 ['rc']'; catch c = error; say 'manager error plain ['rc']' c~rc c~hasIndex('RESULT'); end", -
  "end", -
  "do; 'cmd failure 5'; catch failure 5; say 'manager failure 5 ['rc']'; end", -
  "'cmd error 7'", -
  "back:", -
  "call on error", -
  "'cmd error 8'", -
  "return", -
  "error: c = condition('o'); say 'trapped' condition('i') c~rc c~hasIndex('RESULT') rc", -
  "if condition('i') = 'SIGNAL' then signal back", -
  "return")
agent = .Routine~new('agent', src)
agent~setSecurityManager(.manager~new)
agent~call

say .CommandHandler~register('MINE', .mine~new)
address mine
signal on error
do v over '04', '4', 'x4'
  do
    'raiseError' v
  catch error 4
    say 'handler error 4 ['rc']'
  catch error 04
    say 'handler error 04 ['rc']'
  catch c = error
    say 'handler error plain ['rc']' c~rc
  end
end
do; 'raiseFailure 5'; catch failure 5; say 'handler failure 5 ['rc']'; end
do; 'raise ERROR 6'; catch error 6; say 'handler raise error 6 ['rc']'; end
say 'done'
exit
error: say 'signalled' condition('c') rc

::class manager
::method command
  use arg info
  parse value info~command with . kind code
  info~rc = code
  info[kind~upper] = .true
  return 1
::method unknown
  return 0

::class mine subclass CommandHandler
::method command
  use arg command, caller
  parse var command how rest
  if how = 'raise' then do
    parse var rest name code
    caller~raise(name, code)
  end
  else caller~send(how, rest)
  return 0
