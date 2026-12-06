/* t62: r[instr.throw.threads]. */
o = .t~new
drop o
call syssleep 0
::class t
::method uninit
 throw user un
