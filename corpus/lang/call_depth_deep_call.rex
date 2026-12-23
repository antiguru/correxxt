/* CALL recursion 4,000 levels deep that fails at the bottom, trapped in the outermost caller. */
signal on syntax name caught
say 'start'
call rec 1
say 'unreached'
exit
caught:
  say 'caught' rc condition('C')
  say condition('D')
  exit 0
rec: procedure
  if arg(1) = 4000 then return 1 / 0
  call rec arg(1) + 1
  return
