/* Function-call recursion 4,000 levels deep that fails at the bottom, trapped in the outermost caller. */
signal on syntax name caught
say 'start'
n = rec(1)
say 'unreached' n
exit
caught:
  say 'caught' rc condition('C')
  say condition('D')
  exit 0
::routine rec
  if arg(1) = 4000 then return 1 / 0
  return rec(arg(1) + 1) + 1
