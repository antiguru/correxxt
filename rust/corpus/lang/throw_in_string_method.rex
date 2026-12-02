/* t64: r[instr.throw.propagation]. */
do
 say .t~new
catch user st
 say "caught string"
end
::class t
::method string
 throw user st
