/* The prologue of a package loads the package itself from native code, which does not wait, and
   then waits for the result of a message whose method does so on another activity: that load
   would close a ring of waits.
   spec: env.search.required, conc.locks.deadlock */
.environment~target = .loader~new
call SysFileDelete 'ring.cls'
call lineout 'ring.cls', 'say "prologue" .target~load'
call lineout 'ring.cls', 'say "message" .target~start("load")~result'
call lineout 'ring.cls', 'say "prologue ends"'
call lineout 'ring.cls'
say 'loaded' filespec('NAME', .package~new('ring.cls')~name)
::requires 'attach' LIBRARY
::class loader
::method load unguarded
  signal on syntax
  return 'loads' filespec('NAME', AtLoad('ring.cls')~name)
syntax:
  return 'raises' condition('O')~code
