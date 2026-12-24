/* Method and class names are strings of characters, each one byte: a name
   that is not UTF-8, as in a program in Latin-1, is a name like any other. */
o = .t~new
say o~"für" o~"FüR" o~"fär"
say .t~"cü" .t~"kü" o~"kü"
say o~hasMethod("für") o~hasMethod("för") .t~hasMethod("cü") .t~hasMethod("cä")
say o~send("für") .message~new(o, "fär")~send o~start("für")~result
say o~forwards o~private o~own
say .u~new~"für"
call listed 'instance', o~instanceMethods(.t)
call listed 'class', .t~methods(.nil)
say .t~method("fär")~source~makeString('L', '|') o~instanceMethod("fär")~source~makeString('L', '|')
.t~define("dü", 'return "defined"')
.t~define("fär")
.t~defineMethods(.directory~new~~put(.method~new('', 'return "table"'), "Tü"))
o = .t~new
say o~"dü" o~"tü" o~hasMethod("fär") o~"für"
.t~delete("dü")
say .t~new~hasMethod("dü") .t~new~hasMethod("tü")
e = .t~enhanced(.directory~new~~put(.method~new('', 'return "enhanced"'), "Eü"))
say e~"eü" e~"für"
c = .object~subclass("sü")
say c2x(c~id) c2x(c~defaultName) c2x(c~objectName) c2x(c~new~defaultName) c2x(c~new~string)
c~objectName = "oü"
say c2x(c~objectName) c2x(c~string) c2x(c~id)
say c2x(.context~package~findClass("vü")~id)
say .t~annotation("a") .t~method("für")~annotation('a') .t~method("xü")~annotation('a')
signal on syntax
say o~"zzü"
syntax:
say condition('o')~code
exit

listed: procedure
  use arg what, methods
  names = .array~new
  do while methods~available
    names~append(c2x(methods~index))
    methods~next
  end
  say what names~sort~makeString('L', ' ')
  return

::class t
::annotate class t a 1
::method "für"
return 'fuer'
::annotate method "für" a 2
::method "fär"
return 'faer'
::method "xü"
::annotate method "xü" a 3
::method "cü" class
return 'class'
::constant "kü" 7
::method "pü" private
return 'private'
::method private
return self~"pü"
::method forwards
forward message "fär"
::method own
self~setMethod("iü", 'return "own"')
return self~"iü"
::class u subclass t
::method "für"
return 'sub' self~"für":super
::class "vü"
