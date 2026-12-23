/* r[env.debugging.input.raise]: the SYNTAX error that an untrapped HALT or
   NOMETHOD of a RAISE in a line typed at a pause becomes is an error of the
   line where it is raised in the code that is stopped: it is shown at the
   pause, and the pause goes on. That holds stopped in the program, in a
   routine and in a method, for a RAISE in the line's own clauses, in an
   INTERPRET in the line and in an internal routine that the line calls, and
   for the error of a routine that the line calls. Stopped in an internal
   routine or in INTERPRET text, a RAISE without RETURN ends it, and the
   CATCH clause or the trap of the clause that called it or ran the
   INTERPRET takes the error, and a FINALLY clause around that clause does
   not run with the traps on as the first FINALLY clause of a stopped block
   does; the error of a routine that the line calls is still an error of the
   line. Stopped in a block with a FINALLY clause and
   no CATCH clause that takes the error, the FINALLY clause runs and the
   error is raised at the clause that is stopped, where a trap takes it or
   it leaves the routine or method; a CATCH HALT clause, a FINALLY clause
   that is running and a FINALLY clause of the caller do not count. The
   first FINALLY clause runs with the traps on, so that a trap takes the
   error it raises; after it the error goes on as one raised there, so that
   the trap is taken before an outer FINALLY clause runs. A line that
   calls a routine turns tracing off first, so that the routine does not stop (ooRexx stops in it,
   correxxt does not). A TRACE set in INTERPRET text that an error ends is
   not kept by ooRexx; the stops that correxxt makes after it read nothing
   and print nothing here. The trace output prints only the codes of the
   error lines. */
.traceoutput~destination(.sh~new)
say 'caller of inner'
.debuginput~destination(.in~new(.array~of('raise nomethod')))
do
  call inner
catch syntax
  say 'caller caught' rc
end
.debuginput~destination(.in~new(.array~of('trace off; call ext')))
call inner2
.debuginput~destination(.in~new(.array~of('raise halt', "interpret 'raise nomethod'", 'trace off; call r')))
trace ?a
nop
say 'program goes on'
.debuginput~destination(.in~new(.array~of('raise nomethod', 'trace off; call ext')))
say 'routine returned' rt()
.debuginput~destination(.in~new(.array~of("interpret 'raise halt'", 'trace off; call r')))
say 'method returned' .o~new~m
.debuginput~destination(.in~new(.array~of('raise nomethod')))
do
  say .o~new~mi
catch syntax
  say 'mi caught' rc
end
.debuginput~destination(.in~new(.array~of('trace off; call r')))
say 'ri returned' ri()
.debuginput~destination(.in~new(.array~of('raise halt')))
say 'rs returned' rs()
.debuginput~destination(.in~new(.array~of('raise halt')))
do
  call rf
catch syntax
  say 'rf failed' rc
end
.debuginput~destination(.in~new(.array~of('raise halt')))
do
  call rb
finally
  say 'rb caller finally'
end
.debuginput~destination(.in~new(.array~of('raise nomethod')))
call rb2
.debuginput~destination(.in~new(.array~of('raise nomethod')))
say 'mf returned' .o~new~mf
.debuginput~destination(.in~new(.array~of('raise halt')))
do
  say 'rx returned' rx()
catch syntax
  say 'rx failed' rc
end
.debuginput~destination(.in~new(.array~of('raise halt')))
do
  say 'rn returned' rn()
catch syntax
  say 'rn failed' rc
end
.debuginput~destination(.in~new(.array~of('raise halt', 'say "next"')))
do
  say 'rir returned' rir()
catch syntax
  say 'rir failed' rc
end
.debuginput~destination(.in~new(.array~of('raise halt')))
do
  say 'rii returned' rii()
catch syntax
  say 'rii failed' rc
end
.debuginput~destination(.in~new(.array~of('raise halt')))
do
  interpret "trace ?a; nop; say 'interp not done'"
catch syntax
  say 'interp caught' rc
end
say 'end'
exit
inner:
  trace ?a
  nop
  say 'inner not done'
  return
inner2:
  trace ?a
  nop
  say 'inner2 goes on'
  return
r: raise halt
::routine rt
  trace ?a
  nop
  trace off
  return 1
::routine ri
  do
    interpret "trace ?a; nop; say 'ri not done'"
  catch syntax
    say 'ri caught' rc
  end
  trace off
  return 3
r: raise halt
::routine rs
  signal on syntax name hs
  interpret "trace ?a; nop"
  return 'rs not trapped'
hs:
  trace off
  return 'rs trapped' rc
::routine rf
  do
    trace ?a
    nop
    say 'rf not done'
  finally
    trace off
    say 'rf finally'
  end
  return
::routine rb
  do
    trace ?a
    nop
    trace off
    say 'rb goes on'
  catch halt
    say 'rb caught' condition('c')
  end
  return
::routine rb2
  do
    nop
  finally
    trace ?a
    nop
    trace off
    say 'rb finally goes on'
  end
  return
::routine rx
  signal on syntax name hx
  do
    trace ?a
    nop
    say 'rx not done'
  finally
    say 'rx finally'
    x = 1 + 'a'
  end
  return 'rx not trapped'
hx:
  return 'rx trapped' rc
::routine rn
  signal on syntax name hn
  do
    do
      trace ?a
      nop
      say 'rn not done'
    finally
      say 'rn inner finally'
    end
  finally
    signal off syntax
    say 'rn outer finally'
  end
  return 'rn not trapped'
hn:
  return 'rn trapped' rc
::routine rir
  signal on syntax name hir
  do
    call ir
  finally
    say 'rir finally'
    x = 1 + 'a'
  end
  return 'rir not trapped'
ir:
  trace ?a
  nop
  say 'ir not done'
  return
hir:
  return 'rir trapped' rc
::routine rii
  signal on syntax name hii
  do
    interpret "trace ?a; nop; say 'rii text not done'"
  finally
    trace off
    say 'rii finally'
    x = 1 + 'a'
  end
  return 'rii not trapped'
hii:
  return 'rii trapped' rc
::routine ext
  call r
  say 'ext not done'
  return
r: raise halt
::class o
::method m
  trace ?a
  nop
  trace off
  return 2
r: raise halt
::method mi
  interpret "trace ?a; nop"
  return 'mi not done'
::method mf
  signal on syntax name hf
  do
    trace ?a
    nop
    say 'mf not done'
  catch nomethod
    say 'mf caught' condition('c')
  finally
    trace off
    say 'mf finally'
  end
  return 'mf not trapped'
hf:
  return 'mf trapped' rc
::class in
::method init
  expose a i
  use arg a
  i = 0
::method linein
  expose a i
  i += 1
  if i > a~items then return ''
  say '[read' i':' a[i]']'
  return a[i]
::class sh
::method lineout
  use arg l
  l = '' || l
  if l~strip~left(3) = '+++' then do k = 2 to l~words
    if l~word(k)~right(1) = ':' then do
      say 'error' l~word(k)~strip('T', ':')
      leave
    end
  end
  return 0
