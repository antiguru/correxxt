/* r[instr.catch.trapped]: under ::OPTIONS NOSTRING SYNTAX a block with a
   CATCH for NOSTRING catches NOSTRING; in a block without one the option
   raises its SYNTAX error. */
do
  say "x" .object~new
catch nostring
  say "caught" condition('C')
end
do
  say "x" .object~new
catch syntax
  say "syntax" condition('C') rc
end
::options nostring syntax
