/* Run the same package through ::REQUIRES and explicit external names. */
say c2x(rxchoose('00ff'x)) rxchoose(123) pick('a','b')
say (rxchoose('a',.nil) == .nil) length(rxchoose('a',''))
result = 1
call rxvalidate 'ok'
say symbol('RESULT')
say check('rxchoose(,.array~new)') check('rxchoose(.nil)')
say check('rxchoose(1,.array~new)') check('rxchoose(1,2,3)')
say check("rxvalidate('ff'x)") check("rxvalidate('')")
a = .Counter~new
say a~add(2)
b = a~copy
say a~add(3) b~add(10)
say check("a~add('bad')", a) a~add(1)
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
