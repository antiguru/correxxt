o = .t~new
say 'literal' o~start('fixed')~result whereami()
say 'heap' o~start('size', copies('ab', 20))~result whereami()
say 'number' o~start('size', -731)~result whereami()
say 'inline' o~start('case', 'aBc')~result whereami()
say 'count' o~start('choose', 1=1, 'two words')~result whereami()
say 'spaced' o~start('spaced', '  one   two three ')~result whereami()
say 'hex' o~start('hex', '000102feff'x)~result whereami()
say 'decoded' o~start('decoded', '3132333435363738')~result whereami()
say 'bits' o~start('bits', 'a7')~result whereami()
say 'packed' o~start('packed', copies('1100', 8))~result whereami()
say 'trimmed' o~start('trimmed', '09'x || ' aB cdefgh ' || '09'x)~result whereami()
say 'measured' o~start('measured', copies('ab', 20))~result whereami()
say 'digits' o~start('digits')~result whereami()
say 'binary' c2x(o~start('binary', '00ff6142090080fe')~result) whereami()
say 'nested' o~start('nested', 'abc')~result whereami()
say 'converted' o~start('size', .convertible~new)~result whereami()
say 'shadow' o~start('shadow', 'abc')~result whereami()
say 'callback' o~start('choose', 0, 'a')~result whereami()

::class t
::method fixed unguarded
  return length('abc')

::method size unguarded
  use arg x
  return length(x)

::method case unguarded
  use arg x
  return upper(x)

::method spaced unguarded
  use arg x
  return space(x)

::method hex unguarded
  use arg x
  return c2x(x)

::method decoded unguarded
  use arg x
  return x2c(x)

::method bits unguarded
  use arg x
  return x2b(x)

::method packed unguarded
  use arg x
  return b2x(x)

::method trimmed unguarded
  use arg x
  return upper(strip(x))

::method measured unguarded
  use arg x
  return length(reverse(x))

::method digits unguarded
  return reverse(length('abcdefghijkl'))

::method binary unguarded
  use arg x
  return x2c(b2x(x2b(x)))

::method nested unguarded
  use arg x
  return upper(strip(x))
  strip: return whereami()

::method choose unguarded
  use arg f, x
  if f then return words(x)
  return whereami(f)

::method shadow unguarded
  use arg x
  return length(x)
  length: return whereami()

::class convertible
::method makeString unguarded
  say 'makeString' whereami()
  return 'converted!'
