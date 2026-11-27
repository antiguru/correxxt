/* A CATCH clause reached after the block's body changed the TRACE setting runs
   under the new setting (r[instr.catch.trace]). */
do
  trace r
  x = 1/0
catch syntax
  say 'c'
end
trace n
loop i = 1 to 2
  if i = 2 then trace i
  if i = 2 then y = i / 0
catch c = syntax
  say c~code
end
trace r
do
  z = 1/0
  trace n
catch syntax
  say 'raised under R'
end
trace n
do
  z = 1/0
  trace r
catch syntax
  say 'raised under N'
end
