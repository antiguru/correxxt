/* provide.xml `xscope`: SUB's M has the scope SUB and BASE's M the scope BASE,
   and asking SUB for a method that only BASE defines raises an error. */
say 'base' .base~method("M")~scope~id
say 'sub' .sub~method("M")~scope~id
say 'inherited-is-not-own' .sub~method("BASEONLY")

::class base
::method m
  return 'base'
::method baseonly
  return 'baseonly'
::class sub subclass base
::method m
  return 'sub'
