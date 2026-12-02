/* A NOVALUE in a CATCH clause is not trapped by the clauses of its own block,
   which no longer catch (r[instr.catch.inside]). */
do
 say a
catch novalue
 say b
 x = 1/0
catch syntax
 say "no"
end
