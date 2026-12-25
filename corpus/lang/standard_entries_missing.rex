/* Without the entries STDQUE and INPUT of .local the queue is empty and the
   standard input has nothing to read, though the session queue holds lines
   and the standard input has more data (r[env.objects.missing]). */
parse linein first
q = .local~stdque
.local~remove('STDQUE')
q~queue('a')
q~queue('b')
push 'c'
queue 'd'
say 'queued' queued() lines('QUEUE:') '['linein('QUEUE:')']'
.local~remove('INPUT')
parse pull p
parse linein v
say 'read ['first'] ['p'] ['v'] ['linein()'] ['charin()']' chars() lines()
say 'session' q~queued q~pull q~pull q~queued
