/* The supplier members of the thread interface on suppliers whose library methods send a
   message a program's class redefines. Those sends use ordinary method lookup, so the program's
   method runs: `next` reads through the `lineIn` of a stream whose class is the program's, and
   the entry methods of a supplier whose `init` never ran name it in their 98.901 by the
   `defaultName` its class redefines.
   spec: native.threads.members */
call lineout 'lines.txt', 'line1'
call lineout 'lines.txt', 'line2'
call lineout 'lines.txt'
p = .Streamy~new('lines.txt')~supplier
say p~class~id p~available p~item p~index
a = .array~new
s = .stem~new('S.')
d = .directory~new
t = .stringtable~new
o = .object~new
k = .package~new('members', .array~of('::routine r public', '  return 1'))
r = .routine~new('r', 'return 1')
m = .method~new('m', 'return 1')
do line over AtMembers(a, s, p, d, t, o, k, r, m)
  if line~left(8) == 'Supplier' then say line
end
say 'after:' p~available p~item
signal on syntax
do line over AtMembers(a, s, .Bare~new, d, t, o, k, r, m)
  if line~left(8) == 'Supplier' then say line
end
say 'no condition'
exit
syntax:
  say 'syntax' condition('o')~code condition('o')~message
  exit
::class Streamy subclass Stream
::method lineIn
  say 'Streamy lineIn' arg(1)
  forward class (super)
::class Bare subclass StreamSupplier
::method init
::method defaultName
  return 'a bare supplier'
::requires 'attach' LIBRARY
