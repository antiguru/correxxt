/* t36: r[instr.throw.threads]. */
say .t~new~m
say "main end"
::class t
::method m
 reply "r"
 throw user ar description "late"
