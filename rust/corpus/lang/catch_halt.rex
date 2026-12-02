/* c06: r[instr.catch.covers]. */
do
 call sysdumpvariables
 raise halt
catch halt
 say "h"
end
say "after"
