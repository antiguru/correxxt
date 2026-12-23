/* t65: r[instr.throw.propagation]. */
do
 .t~new~zork
catch user un
 say "caught unknown"
end
::class t
::method unknown
 throw user un
