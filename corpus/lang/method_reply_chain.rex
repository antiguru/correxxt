/* The rest of a replied method sends a message whose method replies in its
   turn: both remainders run and neither is lost. Each remainder waits until
   its sender has shown the reply. */

shown = .EventSemaphore~new
say .K~outer(shown)
shown~post

::class K

::method outer class
  use arg shown
  reply 'outer-replied'
  shown~wait
  inner = .EventSemaphore~new
  say 'outer-tail:' self~inner(inner)
  inner~post
  return

::method inner class
  use arg shown
  reply 'inner-replied'
  shown~wait
  say 'inner-tail'
  return
