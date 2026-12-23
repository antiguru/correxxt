/* r[instr.catch.code]: a code variable named in INTERPRET text is the
   variable of that name, whether a trap or the CATCH clause decides first. */
zz = 3
yy = 4
call sub
signal on error
interpret 'do; "exit 4"; catch error a; say "a caught"; catch error yy; say "yy caught" rc; end'
interpret 'a=1;b=2;c=3;d=4;e=5;f=6;g=7;h=8; do; "exit 3"; catch error zz; say "zz caught" rc; end'
interpret 'do; "exit 3"; catch error yy; say "yy caught"; catch error zz; say "zz caught again" rc; end'
say 'done'
exit
sub:
  interpret 'do; "exit 4"; catch error newvar; say "newvar caught"; catch error yy; say "yy in sub" rc; end'
  return
error:
  say 'signalled' rc
