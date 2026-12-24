/* ~inherit gives a class a class-side UNINIT after two other classes are
   had one. QQ has the same place as ZED at the end of the program and goes
   after it (r[env.invocation.uninit.classes]). */
say 'main'
.QQ~inherit(.MX)
say 'inherited'
exit 0

::class qq

::class zed
::method uninit class
  say 'u' self~id

::class mx mixinclass Object
::method uninit class
  say 'u' self~id
