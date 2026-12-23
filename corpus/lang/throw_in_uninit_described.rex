/* t66: r[instr.throw.threads]. */
o = .t~new
drop o
call syssleep 0
.environment~x = 1
say "end"
::class t
::method uninit
 say "in uninit"
 throw user un description "u"
