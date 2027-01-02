/* Run the same package through ::REQUIRES and explicit external names. */
say c2x(rxchoose('00ff'x)) rxchoose(123) pick('a','b')
say (rxchoose('a',.nil) == .nil) length(rxchoose('a',''))
result = 1
call rxvalidate 'ok'
say symbol('RESULT')
say check('rxchoose(,.array~new)') check('rxchoose(.nil)')
say check('rxchoose(1,.array~new)') check('rxchoose(1,2,3)')
say check("rxvalidate('ff'x)") check("rxvalidate('')")
x = .array~new(4)
x[2] = .nil
x[3] = '00ff'x
y = rxarray(x)
x[3] = 0
say rxarray()~size y~size y~items y~hasindex(1) (y[2] == .nil) c2x(y[3])
d = .directory~new
d['a'] = '001'
d['A'] = .nil
d['610062'x] = '00ff'x
e = rxdirectory(d)
d['a'] = 2
say e~items e['a'] (e['A'] == .nil) c2x(e['610062'x])
s. = 'fallback'
s.0 = 2
s.1 = .nil
s.2 = '00ff'x
t = rxstem(s.)
say t[] t[0] (t[1] == .nil) c2x(t[2])
say check("rxarray(.nil)") check("rxarray(.array~new(2,2))")
say check("rxarray(.array~of(.array~new))") check("rxstem('s.')")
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
say checkRange(a)
r = .routine~new('echo', 'use arg x; return x')
say c2x(rxcall(r, '00ff'x)) (rxcall(r, .nil) == .nil)
say check("rxcall(, 1)") check("rxcall('text', 1)")
v = .Visitor~new
say rxnotify(v) v~notified
say a~visit(v)
say check("a~visit(.Broken~new)", a) a~add(0)
say a~visit(v)

::routine checkRange
  use strict arg a
  signal on syntax
  call sink a~add('bad')
  return 'unexpected success'
syntax:
  c = condition('O')
  details = c~additional
  return c~code details~items details[1] details[2] details[3] details[4]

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
::method visit external 'LIBRARY rxcounter counter_visit'

::class Visitor
::attribute notified
::method notify
  self~notified = (arg(1, 'O') & arg(2, 'E') & (arg(2) == .nil))
  return
::method visit
  use arg n
  return n * 10

::class Broken
::method visit
  raise syntax 93.900 array('visitor failed')
