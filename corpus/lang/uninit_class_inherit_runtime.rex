/* ~inherit gives a class a class-side UNINIT after two other classes are
   already registered. The order at the end of the program is not specified,
   so the lines are compared as a set. */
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
