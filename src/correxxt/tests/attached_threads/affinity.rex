o = .t~new
say 'leaf' o~start('leaf')~result whereami()
say 'replacement' o~replace~result whereami()

m = .message~new(.t~new, 'leaf')
m~notify(.observer~new)
m~start
m~wait

::class t
::method leaf unguarded
  return 1

::method replace unguarded
  -- Change the target after START, in the same clause.
  return .array~of(self~start('leaf'), self~~setMethod('leaf', 'return whereami()'))[1]

::class observer inherit MessageNotification
::method messageComplete unguarded
  say 'notification' whereami()
