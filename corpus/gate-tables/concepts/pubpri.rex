/* provide.xml `pubpri`: a private class method runs for a method of the same
   class object and is refused to the main program, which reaches a public one. */
say 'public' .k~pub
say 'private-from-inside' .k~callPriv
say 'private-from-outside' .k~priv

::class k
::method pub class
  return 'public'
::method priv class private
  return 'private'
::method callPriv class
  return self~priv
