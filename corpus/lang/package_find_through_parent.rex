/* Package~findClass, findPublicClass, findRoutine and findPublicRoutine on a
   compiled source's package look through its parent package. */
finders = .array~of("findClass", "findPublicClass", "findRoutine", "findPublicRoutine")
code = "return (.context~package, .lantern~glow .rope~glow ferry() anchor())"
hut = .routine~new("hut", code)
call look "default", hut[]
call look "package", .routine~new("hut", code, .context~package)[]
call look "routine", .routine~new("hut", code, .context~package~findRoutine("ferry"))[]
call look "nested", .routine~new("hut", code, hut)[]
call look "import", .array~of(.package~new("shed", "nop")~~addPackage(.context~package))
call look "library", .array~of(.routine~new("hut", "return .context~package", .object~package)[])
exit

/* Which of the four finds what each kind of definition is called, and what the
   code itself made of the names. */
look: procedure expose finders
  use strict arg parent, found
  start = found[1]
  seen = found[2]
  line = parent":"
  do name over .array~of("Lantern", "Rope", "Ferry", "Anchor")
    line = line name
    do finder over finders
      line = line || (start~send(finder, name) \== .nil)
    end
  end
  say line
  if .nil \== seen then say " " seen
  return

::class lantern public
::constant glow "bright"
::class rope
::constant glow "dull"
::routine ferry public
  return "crossed"
::routine anchor
  return "held"
