/* A raise in the body a REPLY left owed writes a traceback and settles
   nothing: this program's status is the 7 its own EXIT chose, not the 98.936
   the remainder raised. The body waits until the caller has shown the reply. */

shown = .EventSemaphore~new
say .K~m(shown)
shown~post
exit 7

::class K

::method m class
  use arg shown
  reply 'v'
  shown~wait
  say 'tail'
  return 'boom'
