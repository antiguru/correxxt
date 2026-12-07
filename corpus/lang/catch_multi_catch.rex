/* s01: r[instr.catch.order]. */
do
  x = 1/0
catch notready
  say "nr"
catch syntax 42.3
  say "s42.3" rc
catch syntax
  say "syntax"
end
say "after"
