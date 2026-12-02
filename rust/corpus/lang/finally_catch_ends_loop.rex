/* A CATCH clause that catches a condition in a loop ends the loop; its
   FINALLY clause runs once, and execution goes on after the END
   (r[instr.finally.runs]). */
loop i = 1 to 5
  if i = 3 then x = 1/0
  say 'body' i
catch syntax
  say 'caught' i
finally
  say 'clause' i
end
say 'after' i
