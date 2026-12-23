/* A replied method's continuation announces >I> and <I< again on its own
   thread under ::OPTIONS TRACE LABELS, an empty rest after a forwarded
   REPLY included. The wording of an announcement is not specified, so a >I>
   or <I< line is printed as its flag. Each send waits for the replied threads
   before the next. ONE's empty rest holds no guard, so THREE is sent once
   the traced lines count ONETWO's continuation's <I<, the eighth, which posts
   an EventSemaphore. The reply of THREE is shown once its continuation has
   ended: COUNT is a guarded attribute, which the continuation's thread holds
   until then. */
.local~oneTwoEnded = .EventSemaphore~new
.traceOutput~destination(.shown~new)
src = .array~of( -
  'return .test', -
  '::class test', -
  '::attribute count', -
  '::method one', -
  '  forward message "onetwo"', -
  '::method onetwo', -
  '  reply', -
  '::method three', -
  '  reply 42', -
  '  forward message "threefour" continue', -
  '::method threefour', -
  '  return 42', -
  '::method m_reply', -
  '  expose count', -
  '  reply', -
  '  count -= 1', -
  '::options trace labels')
t = .package~new('replies', src)~findClass('TEST')~new
t~one
.oneTwoEnded~wait
r = t~three
x = t~count
say 'three' r
call syssleep 0.1
t~count = 1
t~m_reply
call syssleep 0.1
say 'count' t~count
.traceOutput~destination
::class shown
::method init
  expose lines
  lines = 0
::method lineout
  expose lines
  use arg traced
  line = traced~makeString
  if wordpos(word(line, 1), '>I> <I<') > 0 then line = left(line, pos(word(line, 1), line) + 2)
  say 'trace:' line
  lines += 1
  if lines = 8 then .oneTwoEnded~post
  return 0
