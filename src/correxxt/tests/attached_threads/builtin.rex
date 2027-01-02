o = .t~new
say 'literal' o~start('fixed')~result whereami()
say 'heap' o~start('size', copies('ab', 20))~result whereami()
say 'number' o~start('size', -731)~result whereami()
say 'inline' o~start('case', 'aBc')~result whereami()
say 'count' o~start('choose', 1=1, 'two words')~result whereami()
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
