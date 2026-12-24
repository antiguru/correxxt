/* When a program ends, each class object with a class method UNINIT is sent it
   once, in the order of r[env.invocation.uninit.classes]: the classes are made
   as C, B, A and D, and D goes first, then A, B and C. */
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
