/* Conditions: an internal routine whose SIGNAL ON SYNTAX catches the error of
   an addition, 60,000 passes, then a CALL ON trap of the condition that a
   called routine raises, 60,000 passes. */
n = 60000
signals = 0
calls = 0
do i = 1 to n
    call add 'x' || i
end
call on user again
do i = 1 to n
    call tell
end
say signals calls
exit

add: procedure expose signals
    signal on syntax
    sum = arg(1) + 1
    return
syntax:
    signals = signals + 1
    return

again:
    calls = calls + 1
    return

::routine tell
    raise user again return
