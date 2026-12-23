/* After a REPLY, a RAISE with a RETURN value inside INTERPRET is 98.936,
   with or without a CALL ON trap in the method; a valueless RETURN and a
   SIGNAL ON trap are not. */
o = .t~new
/* Each replied method waits until the caller has shown its reply, and
   finishes before the next send. */
do m over .array~of('a', 'b', 'e', 'c')
  shown = .EventSemaphore~new
  say m o~send(m, shown)
  shown~post
  call SysSleep 0.2
end
say 'done'
::class t
::method a
use arg shown
reply 'ra'
shown~wait
call on user u name h
interpret "raise user u description 'ia' return 'x'"
say 'a after'
return
h: say ' a own h' condition('D'); return
::method b
use arg shown
reply 'rb'
shown~wait
call on user u name h
interpret "raise user u description 'ib' return"
return
h: say ' b own h' condition('D'); return
::method e
use arg shown
reply 're'
shown~wait
signal on user u name h
interpret "raise user u description 'ie' return 'x'"
return
h: say ' e own sig h' condition('D'); return
::method c
use arg shown
reply 'rc'
shown~wait
interpret "raise user u description 'ic' return 'x'"
say 'c after'
