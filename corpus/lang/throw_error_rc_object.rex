/* u04: r[instr.throw.errors]. */
do
  throw error (.array~of(1,2))
catch c = error
  say "catch error" c~rc~class c~rc~items rc
end
signal on failure name hf
call r
exit
hf: say "signal failure" rc~class condition('O')~rc~class condition('O')~rc~items sigl
  rc = 'x'
  call r2
  exit
r: procedure
  throw failure (.array~of(3)) description 'fd'
r2: procedure
  signal on error
  throw error (.directory~new)
error: say "error trap" rc~class condition('O')~rc~class
  return
