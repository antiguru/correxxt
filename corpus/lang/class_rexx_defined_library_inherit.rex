/* The lock of the built-in classes, on a class the interpreter's
   own library declares rather than one built natively -- `.Alarm` is a
   `::CLASS` in the embedded core library, and the oracle locks it the
   same way, so this is 98.985 and not the 88.901 the same argumentless send
   to a user class gives. The `class_rexx_defined_*` rows beside this one send
   to `.Array`, a native class, and so cover one half of what has the
   lock. */
.Alarm~inherit()
