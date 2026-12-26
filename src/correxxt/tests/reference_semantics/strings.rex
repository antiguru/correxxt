trace off
/* Empty and single-byte strings, then a byte inside a word and repeated
   around separators. The output encodes bytes, including null and newline. */
call check ''
do i = 0 to 255
  b = d2c(i)
  call check b
  call check 'left' || b || 'right'
  call check b || ' ' || b || '09'x || b
end
call check 'c3a9'x
call check '  ab  cd ' || '09'x
call check '090920'x
call check 123
long = copies('a ', 200)
numeric digits 2
call check long
exit

check: procedure
  use strict arg s
  say c2x(s~reverse) || ':' || c2x(reverse(s)) || ':' || c2x(referenceReverse(s))
  say s~words || ':' || words(s) || ':' || referenceWords(s)
  return
