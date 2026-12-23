/* A condition raised in a FINALLY clause and caught inside it does not
   disturb the condition the clause holds, which the trap it took gets once
   the clauses have run (r[instr.finally.replace]). */
signal on syntax name trapped
out = ''
do
  do
    line = .line; x = 1/0
  finally
    out = out 'a'
    do
      y = 1 + 'x'
    catch syntax
      out = out condition('O')~code
    end
  end
finally
  out = out 'b'
end
out = out 'no'
trapped:
say out condition('O')~code condition('I') sigl line
