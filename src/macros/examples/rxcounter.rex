/* Run the same package through ::REQUIRES and explicit external names. */
say c2x(rxchoose('00ff'x)) rxchoose(123) pick('a','b')
say (rxchoose('a',.nil) == .nil) length(rxchoose('a',''))
result = 1
call rxvalidate 'ok'
say symbol('RESULT')
say check('rxchoose(,.array~new)') check('rxchoose(.nil)')
say check('rxchoose(1,.array~new)') check('rxchoose(1,2,3)')
say check("rxvalidate('ff'x)") check("rxvalidate('')")
numeric digits 4
numeric form engineering
say rxadd('123455') rxadd(' 1.2E-1 ', '0.34')
say rxequal('1.232', '1.233', 0)
numeric fuzz 1
say rxequal('1.232', '1.233', 0) rxequal(1, 1, 1)
say check("rxadd(1, 'bad')") check("rxequal(1, 1, '1.0')")
a = .Counter~new
say a~add(' 0.2E1 ')
b = a~copy
say a~add(3) b~add(10)
say check("a~add('bad')", a) check("a~add('18446744073709551615')", a) a~add(1)
say check("a~add()", a)
say .Counter~new~add(1)

::routine check
  use arg expr, a
  signal on syntax
  interpret 'call sink' expr
  return 'unexpected success'
syntax:
  return condition('O')~code
::routine sink
  return

::requires 'rxcounter' library
::routine pick external 'LIBRARY rxcounter rxchoose'
::class Counter
::method init external 'LIBRARY rxcounter counter_init'
::method add external 'LIBRARY rxcounter counter_add'
