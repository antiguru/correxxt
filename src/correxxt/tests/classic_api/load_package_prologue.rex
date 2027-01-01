nl = .endOfLine
src = ".local~fpstate = 'started'" || nl ||,
      "call time 'R'" || nl ||,
      "do until .local~fpgo = 1 | time('E') > 20; call SysSleep 0.01; end" || nl ||,
      ".local~fpstate = 'ended'" || nl
call lineout 'fp.rex', src
call lineout 'fp.rex'
.local~fpsrc = src
call overlap 'TestLoadPackage', 'fp.rex'
call overlap 'TestLoadPackageFromData', 'DP'
exit

overlap: procedure
  use arg how, name
  .local~fpstate = 'none'
  .local~fpgo = 0
  other = .loader~new~start('go', how, name)
  do until .local~fpstate = 'started'
    call SysSleep 0.01
  end
  .opener~new~start('go')
  p = .loader~new~go(how, name)
  say how .local~fpstate
  say how (p == other~result)
  return

::class opener
::method go
  call SysSleep 0.5
  .local~fpgo = 1

::class loader
::method go
  use arg how, name
  t = .methodtester~new
  if how = 'TestLoadPackage' then return t~TestLoadPackage(name)
  return t~TestLoadPackageFromData(name, .local~fpsrc)

::requires 'METHODPackage.cls'
