o = .t~new
say 'leaf' o~start('leaf')~result whereami()
say 'local' o~start('decide', 1)~result whereami()
s = .strings~new
say 'wide' s~start('longer', 'abcdefghi')~result whereami()
say 'literal' s~start('literal')~result whereami()
say 'native' o~start('decide', 0)~result whereami()
say 'replacement' o~replace~result whereami()

m = .message~new(.t~new, 'leaf')
m~notify(.observer~new)
m~start
m~wait

::class t
::method leaf unguarded
  return 1

::method decide unguarded
  use arg flag
  if flag then return 1
  return whereami(flag)

::method replace unguarded
  -- Change the target after START, in the same clause.
  return .array~of(self~start('leaf'), self~~setMethod('leaf', 'return whereami()'))[1]

::class observer inherit MessageNotification
::method messageComplete unguarded
  say 'notification' whereami()

::class strings
::method longer unguarded
  use arg x
  return upper(x)
::method literal unguarded
  return reverse('0123456789')
