/* A condition raised by a line typed at an interactive pause is shown at the
   pause and not caught by the block around it (r[instr.catch.trace]). */
do
 trace ?r
 x = 1
 say "body"
catch syntax
 say "c"
catch novalue
 say "nv"
end
say "after"
