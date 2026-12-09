/* A send that failed with USER stays unsettled when the code that made it
   later takes an unrelated SYNTAX condition. The oracle settles the message
   with that SYNTAX, with or without a block or a FINALLY clause (#1317). */
o = .t~new
m = .message~new(o, 'boom')
do
  do
    m~send
  catch user boom
    say 'caught user; completed' m~completed 'hasError' m~hasError
  end
  x = 1 + 'a'
catch syntax
  say 'caught syntax'
finally
  say 'finally: completed' m~completed 'hasError' m~hasError
end
say 'end: completed' m~completed 'hasError' m~hasError
if m~hasError then say 'errorCondition' m~errorCondition~condition m~errorCondition~code
::class t
::method boom
  raise user boom
