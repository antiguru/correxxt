t = .methodtester~new

say "- RaiseCondition, the condition trapped"
call byName t, "HALT", "HALT", "the bell rang"
call byName t, "NOMETHOD", "NOMETHOD"
call byName t, "ERROR", "ERROR", "ring twice"
say "- only SYNTAX trapped"
call byName t, "SYNTAX", "HALT"
call byName t, "SYNTAX", "NOMETHOD"
call byName t, "SYNTAX", "NOMETHOD", "SWIM", .set~new
call byName t, "SYNTAX", "USER IGNORED"
say "  went on after the raise:" t~TestGetObjectVariable("CONTINUE")
call byName t, "SYNTAX", "SYNTAX"

say "- the answer of the call"
say "  untrapped" t~TestRaiseCondition("USER POST")
say "  untrapped, with a result" t~TestRaiseCondition("USER POST", , , "a parcel")
call on user post name postman
say "  trapped" t~TestRaiseCondition("USER POST")
say "  trapped, with a result" t~TestRaiseCondition("USER POST", , , "a parcel")
call off user post

say "- RaiseConditionObject, an object that a trap got"
given = trapped("raise syntax 40.1 array ('FERRY') description 'cannot sail'")
got = byObject(t, "SYNTAX", given)
say "  the same object" (got == given) "the same ADDITIONAL" (got~additional == given~additional)
call byObject t, "ERROR", trapped("raise error 127 description 'ring twice'")
call byObject t, "HALT", trapped("raise halt description 'the bell rang'")
call byObject t, "SYNTAX", trapped("raise halt description 'the bell rang'")
call byObject t, "NOMETHOD", trapped(".set~new~swim")
call byObject t, "SYNTAX", trapped(".set~new~swim")

say "- a directory made by hand"
note = .directory~new
note~condition = "user note"
note~description = "written by hand"
call byObject t, "USER NOTE", note
note = .directory~new
note~condition = "SYNTAX"
note~code = 40.1
note~additional = .array~of("PENCIL")
call byObject t, "SYNTAX", note
note~setEntry("ADDITIONAL")
note~additional = "PENCIL"
call byObject t, "SYNTAX", note
note~code = "four"
call byObject t, "SYNTAX", note
note~code = "100.1"
call byObject t, "SYNTAX", note
note~setEntry("CODE")
call byObject t, "SYNTAX", note
call byObject t, "SYNTAX", .directory~new
call byObject t, "SYNTAX", "a string"
call byObject t, "SYNTAX"

say "- ::OPTIONS ERROR SYNTAX in the caller"
failure = trapped("raise error 127 description 'ring twice'")
call strictly t, failure, "nop"
call strictly t, failure, "signal on error name taken"
call strictly t, trapped("raise user calm description 'all is well' additional ('still')"), "nop"
exit

postman:
  say "  the postman came for" condition("C")
  return

/* The condition object that a trap gets for what the source raises, in itself or
   in its caller. */
trapped: procedure
  signal on any name taken
  source = .array~of("signal on any name taken", arg(1), "return .nil", -
    "taken: return condition('O')")
  return .routine~new("raiser", source)~call

/* Raises the condition with the name and the operands after `trap`, where only
   `trap` is on. */
byName: procedure
  use arg t, trap, name
  interpret "signal on" trap "name shown"
  select case arg()
    when 3 then t~TestRaiseCondition(name)
    when 4 then t~TestRaiseCondition(name, arg(4))
    otherwise t~TestRaiseCondition(name, arg(4), arg(5))
  end
  say "  nothing for" name
  return

/* Raises the condition that `object` describes, where only `trap` is on, and
   answers the condition object that the trap gets. */
byObject: procedure
  use arg t, trap, object
  interpret "signal on" trap "name shown"
  if arg(3, "o") then t~TestRaiseConditionObject()
  else t~TestRaiseConditionObject(object)
  say "  nothing"
  return .nil

/* Raises it in a routine with the option, after the clause `before`. */
strictly: procedure
  use arg t, given, before
  signal on syntax name shown
  code = "use strict arg t, given;" before"; t~TestRaiseConditionObject(given); return 'nothing'"
  handler = "taken: return 'the trap took' condition('C') 'and rc' rc"
  careful = .routine~new("careful", .array~of(handler, "::options error syntax")~~insert(code, .nil))
  say " " careful~call(t, given)
  return

shown:
  o = condition("O")
  line = "  "o~condition "at" o~position "traceback" o~traceback~class~id
  do entry over "CODE", "RC", "DESCRIPTION", "ADDITIONAL", "RESULT", "PROPAGATED", "ERRORTEXT", "MESSAGE"
    if \o~hasIndex(entry) then iterate
    value = o[entry]
    -- the message shows the items after the first
    if value~isA(.array) then do
      if value~isEmpty then value = "no items"
      else value = value~items "from" value[1]
    end
    line = line entry~lower"="value
  end
  say line
  return o

taken:
  return condition("O")

::requires "METHODPackage.cls"
