/* Routine~new and Method~new take a context as their third argument: a
   Package, a Routine or Method, or "PROGRAMSCOPE". */
elsewhere = .package~new("kitchen", ("nop", "::class spoon", "::routine stir public", "  return 'stirred there'"))
contexts = .table~new
contexts["omitted"] = .nil
contexts["program scope"] = "PROGRAMSCOPE"
contexts["program scope, mixed case"] = "ProgramScope"
contexts["package"] = elsewhere
contexts["routine"] = .routine~new("r", "nop", elsewhere)
contexts["method"] = .method~new("m", "nop", elsewhere)
contexts["own package"] = .context~package
contexts["array"] = .array~new
contexts["other word"] = "KITCHEN"
source = "return .spoon~class~id .fork~class~id stir()"

do kind over contexts~allIndexes~sort
  say kind
  do maker over .routine, .method
    say " " maker~id":" made(maker, contexts[kind])
  end
end

own = .array~of("return stir() pour()", "::routine pour", "  return 'poured by its own'")
say "a source with directives:" .routine~new("soup", own, elsewhere)[]
say "from a method:" .cook~new~tasted('"4F'"09"x'4B"x')
exit

/* What a routine or a method with this context finds, or the code of the error. */
made: procedure expose source
  use arg maker, context
  signal on syntax name refused
  if context == .nil then thing = maker~new("soup", source)
  else thing = maker~new("soup", source, context)
  if maker == .routine then return thing[]
  return .cook~new~follow(thing)
refused:
  return condition("O")~code

::class cook
::method follow
  return self~run(arg(1))
::method tasted
  use strict arg expression, larder = (self~class~package)
  return .routine~new(larder~name, "return stir()" expression, larder)[]

::class fork
::routine stir
  return "stirred here"
