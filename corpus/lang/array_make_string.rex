/* Array~makeString and Array~toString, which are what a program can do with
 * the array ~superClasses answers -- dispatch.rs's NATIVE_METHODS is where the
 * set of names an array answers is written down -- and the string value an
 * array has in a string context.
 *
 * The two are different answers and the rows are side by side for that
 * reason: makeString('C') concatenates where the string context joins with
 * the line ending, which is makeString's own default. A third answer, the one
 * Object's own string method gives, is not asked for here: ~string reports
 * the object's name, which for an array is its default name, and
 * array_unknown_method.rex beside it is where those bytes are compared.
 *
 * T below has more than one superclass so a separator has somewhere to
 * appear; the empty rows are .Object's own list, which holds nothing.
 *
 * The option argument's first character decides, upcased, and the argument
 * omitted means L whether it is left off the end or omitted in place -- rows
 * 'lower', 'default', 'omit-option' and 'omit-both'.
 */

t = .T~superClasses
say 'default [' t~makeString ']'
say 'line [' t~makeString('L') ']'
say 'line-sep [' t~makeString('L', ' ') ']'
say 'line-bar [' t~makeString('L', '|') ']'
say 'line-empty-sep [' t~makeString('L', '') ']'
say 'char [' t~makeString('C') ']'
say 'lower [' t~makeString('line') ']'
say 'omit-option [' t~makeString(, '/') ']'
say 'omit-both [' t~makeString(,) ']'
say 'string-context [' 'x't ']'
say 'length' t~makeString('C')~length

/* ~toString is the same function under a second name (both are bound at
   arity 2), so each row above has its
   toString twin here. The pair is what would catch the two names coming
   apart, which a single implementation cannot do and a second one could. */
say 'ts-default [' t~toString ']'
say 'ts-line-sep [' t~toString('L', ' ') ']'
say 'ts-char [' t~toString('C') ']'
say 'ts-lower [' t~toString('line') ']'
say 'ts-omit-option [' t~toString(, '/') ']'
say 'own-makestring' .Array~method('MAKESTRING')
say 'own-tostring' .Array~method('TOSTRING')

e = .Object~superClasses
say 'empty-default [' e~makeString ']'
say 'empty-sep [' e~makeString('L', ' ') ']'
say 'empty-char [' e~makeString('C') ']'
say 'empty-string-context [' 'x'e ']'
say 'empty-tostring [' e~toString ']'

::CLASS MX MIXINCLASS Object
::CLASS B
::CLASS T SUBCLASS B INHERIT MX
