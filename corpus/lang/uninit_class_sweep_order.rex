/* When a program ends, each class object with a class method UNINIT is sent it
   once. The order is not specified (r[env.invocation.uninit]), so the lines
   are compared as a set. */
say 'main'

::class c
::method uninit class
  say 'uninit on' self~id

::class b
::method uninit class
  say 'uninit on' self~id

::class a
::method uninit class
  say 'uninit on' self~id

::class d
::method uninit class
  say 'uninit on' self~id
