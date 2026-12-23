/* The 28.6 of a LEAVE in a CATCH clause that selects its loop runs the
   loop's FINALLY clause before it is reported (r[instr.finally.runs]). */
loop i = 1 to 2
  x = 1/0
catch syntax
  say 'caught' i
  leave
finally
  say 'clause' i
end
