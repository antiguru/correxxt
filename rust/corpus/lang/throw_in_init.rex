/* t63: r[instr.throw.propagation]. */
do
 o = .t~new
catch user in
 say "caught init"
end
::class t
::method init
 throw user in
