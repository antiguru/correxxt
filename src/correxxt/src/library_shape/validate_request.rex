/* Direct Validate path and inherited helper behavior. */

values = .array~of('N','v',.String,'extra')
cases = 0
do n = 0 to 4
  do mask = 0 to (2**n)-1
    a = .array~new(n)
    bits = mask
    last = 0
    do i = 1 to n
      if bits // 2 == 1 then do
        a[i] = values[i]
        last = i
      end
      bits = bits % 2
    end
    if last < 3 then expected = '93.901'
    else if last > 3 then expected = '93.902'
    else if \a~hasIndex(1) | \a~hasIndex(2) then expected = '93.903'
    else expected = 'OK v'
    actual = invoke(a)
    call check actual == expected, 'mask' n mask actual expected
    cases = cases + 1
  end
end
call check cases == 31,'mask census'
say 'masks='cases

-- .nil is a supplied object, not an omitted argument.
call check invoke(.array~of('N',.nil,.Object)) == 'OK The NIL object','nil to Object'
call check invoke(.array~of('N','','.string')) == '97.1','invalid class id'
call check .Validate~requestClassType('N','',.String) == '','empty string'

-- Dispatch order and identity of a successful conversion.
.local~probeLog = ''
.local~probeToken = .token~new
.local~probeAnswer = .answer~new
.local~probeLogical = 1
.local~probeTrace = 0
v = .Validate~requestClassType('N',.requester~new,.local~probeToken)
call check v == .local~probeAnswer,'returned exact answer'
call check .local~probeLog == 'IRA','message order'

.local~probeLog = ''
.local~probeLogical = 0
call check failing(.array~of('N',.requester~new,.local~probeToken)) == '93.978 N','false result'
call check .local~probeLog == 'IRA','message order on refusal'

.local~probeLog = ''
.local~probeLogical = ' 1'
call check invoke(.array~of('N',.requester~new,.local~probeToken)) == '34.901','nonlogical result'
call check .local~probeLog == 'IRA','message order on nonlogical'
say 'sends=ok'

-- Existing inherited behavior: self~!run is a real dynamic send.
.local~probeLog = ''
v = .derivedValidate~requestClassType('N','v',.String)
call check v == 'hook','inherited helper override'
call check .local~probeLog == 'H','do not invoke subclass equality'
-- Inherited helper dispatch also precedes argument checks on non-base SELF.
.local~probeLog = ''
call check .derivedValidate~requestClassType() == 'hook','inherited empty args'
call check .derivedValidate~requestClassType('N','v',.String,'extra') == 'hook','inherited extra args'
call check .local~probeLog == 'HH','inherited helpers before argument checks'
call check .plainValidate~requestClassType('N','v',.String) == 'v','plain inherited class'

-- The receiver of the identity guard is the frozen base, never subclass.
base = .Validate
baseObject = .Object
objectAnswer = base~requestClassType("N","v",baseObject)
.local~probeLog = ''
call check base == base,'base identity'
call check base \== .derivedValidate,'base nonidentity'
call check .local~probeLog == '','base must not invoke right-side equality'

-- Environment class resolution must not be changed by .local shadows.
hadValidate = .local~hasEntry('VALIDATE')
hadObject = .local~hasEntry('OBJECT')
savedValidate = .local['VALIDATE']
savedObject = .local['OBJECT']
.local['VALIDATE'] = .derivedValidate
.local['OBJECT'] = .derivedValidate
call check base~requestClassType('N','v',.String) == 'v','shadowed base conversion'
call check base~requestClassType('N','v',baseObject) == objectAnswer,'shadowed Object class'
call check .derivedValidate~requestClassType('N','v',.String) == 'hook','shadowed inherited conversion'
call check .local~probeLog == 'H','shadow must not invoke subclass equality'
if hadValidate then .local['VALIDATE'] = savedValidate
else .local~remove('VALIDATE')
if hadObject then .local['OBJECT'] = savedObject
else .local~remove('OBJECT')
say 'override=ok'

-- Caller TRACE R remains visible without leaking library source.
collector = .capture~new
old = .traceoutput~destination
.traceoutput~destination(collector)
trace r
answer = .Validate~requestClassType('trace', 'value', .String)
trace o
.traceoutput~destination(old)
call check answer == 'value','traced answer'
call check collector~has("answer = .Validate~requestClassType"),'missing user trace clause'
call check collector~has('"value"'),'missing user trace result'
call check \collector~has("return self~!run"),'leaked helper source'
call check \collector~has("use arg name, value, class"),'leaked direct source'
-- Trace the user-supplied callback bodies explicitly and capture their
-- TraceObject's TRACELINE, just as the baseline's trace destination does.
collector = .capture~new
.traceoutput~destination(collector)
.local~probeTrace = 1
.local~probeLog = ''
.local~probeLogical = 1
trace r
answer = .Validate~requestClassType('trace',.requester~new,.local~probeToken)
trace o
.local~probeTrace = 0
.traceoutput~destination(old)
call check answer == .local~probeAnswer,'traced converted answer'
call check .local~probeLog == 'IRA','traced callback order'
call check collector~has("|| 'I'"),'missing user id trace'
call check collector~has("|| 'R'"),'missing user request trace'
call check collector~has("|| 'A'"),'missing user isA trace'
call check \collector~has("return self~!run"),'leaked helper trace'
call check \collector~has("use arg name, value, class"),'leaked direct trace'
say 'trace=ok'
say 'validate=pass'
return

::routine check
  use strict arg good, what
  if \good then raise syntax 93.900 array(what)

::routine invoke
  use strict arg a
  signal on syntax name caught
  answer = .Validate~sendWith('requestClassType',a)
  return 'OK' answer
caught:
  return condition('o')~code

::routine failing
  use strict arg a
  signal on syntax name caught
  answer = .Validate~sendWith('requestClassType',a)
  return 'UNEXPECTED SUCCESS'
caught:
  c = condition('o')
  call check c~rc == 93,'condition RC'
  call check c~code == '93.978','condition code'
  call check c~errorText == errorText(93),'condition error text'
  call check c~package~name == 'REXX','condition package'
  call check c~additional~items == 3,'condition additional count'
  call check c~additional[1] == 'N','condition additional name'
  call check c~additional[2] == 'String','condition additional class id'
  call check c~additional[3] == a[2],'condition additional original value'
  -- Library line numbers and count are unspecified, but package is REXX and
  -- the trace line is sourceless; preserve caller/condition semantics.
  n = 0
  do f over c~stackframes
    if f~type == 'METHOD', f~executable~package~name == 'REXX' then do
      n = n + 1
      call check f~traceLine~pos('return self~!run') == 0,'leaked library source'
    end
  end
  call check n > 0,'missing library traceback'
  return c~code c~additional[1]

::class token
::method id
  if .local~probeTrace then trace r
  .local~probeLog = .local~probeLog || 'I'
  if .local~probeTrace then trace o
  return 'String'

::class requester
::method request
  use strict arg kind
  if .local~probeTrace then trace r
  .local~probeLog = .local~probeLog || 'R'
  call check kind == 'String','request id'
  if .local~probeTrace then trace o
  return .local~probeAnswer

::class answer
::method isA
  use strict arg class
  if .local~probeTrace then trace r
  .local~probeLog = .local~probeLog || 'A'
  call check class == .local~probeToken,'isA class'
  if .local~probeTrace then trace o
  return .local~probeLogical

::class derivedValidate subclass Validate
::method '!run' class private
  .local~probeLog = .local~probeLog || 'H'
  return 'hook'
::method '==' class
  .local~probeLog = .local~probeLog || 'E'
  return .true
::method '\==' class
  .local~probeLog = .local~probeLog || 'E'
  return .false

::class plainValidate subclass Validate

::class capture
::method init
  expose rows
  rows = .array~new
::method lineout
  expose rows
  use arg line
  rows~append(line["TRACELINE"])
  return 0
::method has
  expose rows
  use arg text
  do row over rows
    if row == .nil then iterate
    if row~pos(text) > 0 then return 1
  end
  return 0
