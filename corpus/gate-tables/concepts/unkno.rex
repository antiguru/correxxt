/* provide.xml `unkno`: a message that K has no method for runs its UNKNOWN,
   which shows the name and the arguments it was given. */
say .k~zork(1, 2)

::class k
::method unknown class
  use arg name, arguments
  return 'unknown:' name 'with' arguments~items 'argument(s):' arguments[1] arguments[2]
