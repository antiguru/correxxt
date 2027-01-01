/* The prologue of a package has native code load the package on another activity, and sleeps long
   enough for a load that does not wait to answer. LOADER says who loads: `call`, a library
   routine's call of a started activity, or `thread`, an attached thread. With no thread left for
   the prologue's sleep (`crowd.cls`), the attached thread's load stops the prologue.
   spec: env.search.required, conc.locks.deviation.14 */
.environment~kind = value('LOADER', , 'ENVIRONMENT')
.environment~answered = 'nothing'
.environment~ended = 0
call either .routines~runs
if .kind = 'call' then .loading~wait
else do while AtDone() < 1
  call SysSleep 0.05
end
say 'the native load answered' .answered
::requires 'attach' LIBRARY
::requires 'crowd.cls'
::routine runs
  .environment~target = .loader~new
  .environment~loading = .message~new(.target, "viacall")
  call SysFileDelete 'buried.cls'
  call lineout 'buried.cls', 'say "prologue starts"'
  call lineout 'buried.cls', 'if .kind = "call" then .loading~start'
  call lineout 'buried.cls', 'else call AtLoadSend .target, 100, "buried.cls"'
  call lineout 'buried.cls', 'call SysSleep 0.5'
  call lineout 'buried.cls', '.environment~ended = 1'
  call lineout 'buried.cls', 'say "prologue ends"'
  call lineout 'buried.cls', '::requires "attach" LIBRARY'
  call lineout 'buried.cls'
  package = .package~new('buried.cls')
  say 'loaded' filespec('NAME', package~name)
::class loader
::method viacall unguarded
  self~loaded(AtLoad('buried.cls'))
::method loaded unguarded
  use arg package
  .environment~answered = filespec('NAME', package~name) 'ended' .ended
