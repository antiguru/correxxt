/* r[instr.catch.trace]: a line typed at a pause in a block with CATCH
   NOVALUE raises no NOVALUE: the block's CATCH clauses do not see it. */
trace ?r
do
  a = 1
  b = 2
catch novalue
  say "caught" condition("D")
catch syntax
  say "caught syntax"
end
say "end"
