/* The condition object that a message answers describes the stack as it was
   when its send failed, also where the program asks for it once the levels of
   that stack have ended, run on or been replaced. */
.local~messages = .array~new
do
  call nest 2
catch syntax
  call report 'nested'
end

/* Each send fails in a level that then runs on and fails again. */
.local~messages = .array~new
do i = 1 to 2
  do
    call nest i
  catch syntax
    x = i
  end
end
call report 'in turn'

/* The code that failed belongs to a package that nothing else holds. */
.local~messages = .array~new
call freed
do 200
  x = .routine~new('other', .array~of('return' copies('9', 50)))
end
call report 'freed'

/* No level has been left: the send itself is refused. */
.local~messages = .array~of(.message~new(.t~new, 'nosuch'))
do
  .messages[1]~send
catch syntax
  nop
end
call report 'refused'
c = .messages[1]~errorCondition
say (c~program == .context~package~name) (c~package == .context~package)

/* Asked for while a RAISE has some of its own condition's objects. */
.local~messages = .array~new
do
  call nest 2
catch syntax
  nop
end
do
  call raises
catch u = user late
  say u~additional~class~id u~description
end

/* A send that fails while a trace line is delivered: the frames go on with
   those of the traced code. */
.local~messages = .array~new
.traceOutput~destination(.sink~new)
call traced
.traceOutput~destination
call report 'delivered'
exit

raises:
  raise user late additional (.queue~of(1)) -
    description (.messages[1]~errorCondition~code) return

traced:
  trace r
  x = 1
  trace off
  return

freed:
  signal on syntax name freed_failed
  code = .array~of('use arg t', "m = .message~new(t, 'fail', 'I', 7)", -
    '.messages~append(m)', 'm~send')
  .routine~new('gone', code)~call(.t~new)
freed_failed: return

report:
  say arg(1) .messages~items
  do m over .messages
    c = m~errorCondition
    say c~code c~condition c~position c~propagated c~additional~items
    if c~code = 93.900 then say c~message
    do f over c~stackframes
      if f~name = 'UNKNOWN' then iterate
      if f~line == .nil then say ' ' f~type f~name f~arguments~items (f~target == m)
      else say ' ' f~type f~line f~arguments~items f~traceLine~strip
    end
    say c~traceback~items (c == m~errorCondition)
  end
  return

nest:
  procedure
  use arg n
  .t~new~run(n)
  return

::routine between
  use arg target, n
  interpret 'm = .message~new(target, "RUN", "I", n)'
  .messages~append(m)
  interpret 'm~send'

::class t
::method run
  use arg n
  if n = 0 then self~fail(n)
  else if n = 1 then do
    call between self, n - 1
  finally
    n = n * 5
    call later n
  end
  else do
    m = .message~new(self, 'run', 'I', n - 1, 'extra')
    .messages~append(m)
    x = m~send
  end
::method fail
  use arg n
  raise syntax 93.900 array ('failed with' n)

::class sink
::method lineout
  if .messages~items = 0 then do
    m = .message~new(.t~new, 'fail', 'I', 4)
    .messages~append(m)
    do
      m~send
    catch syntax
      nop
    end
  end
  return 0

::routine later
  x = .context~stackFrames~items
