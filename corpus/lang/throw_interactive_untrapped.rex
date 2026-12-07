/* A THROW typed at an interactive pause that nothing takes is shown at the
   pause as the error it is reported as (r[instr.catch.trace],
   r[instr.throw.untrapped]): 4.1 naming the condition, 4.901 with a string
   description, and a thrown SYNTAX condition as itself. The block's CATCH
   clause does not see it. A pause that showed the raw condition prints
   error 0 with no catalogue text. */
do
 trace ?r
 a = 1
 b = 2
 c = 3
 say "body"
catch user boom
 say "caught"
end
say "after"
