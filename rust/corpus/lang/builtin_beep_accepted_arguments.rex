/* BEEP reads a whole number in any form r[conv.whole.form] gives, so an
   exponent and surrounding blanks are accepted, and each accepted call writes
   one bell (r[bif.beep.bell]) before the line that reports it. The calls BEEP
   refuses are in builtin_beep_filespec_directory_arguments.rex. */
call try "beep('4E1', 0)"
call try "beep(' 40.0 ', 0)"
call try "beep(32767, ' 0E2 ')"
say '[' || beep(440, 1) || ']'
exit

try:
  signal on syntax
  interpret 'r = ' arg(1)
  say arg(1) '->' c2x(r)
  return
syntax:
  c = condition('o')
  say arg(1) '->' c~code
  return
