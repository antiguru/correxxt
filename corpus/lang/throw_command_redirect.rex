/* r[instr.throw.propagation]: a condition thrown by a redirected command's
   target is held until the command's other streams are done. */
o = .thrower~new
e = .array~new
do
  address system 'echo out1; echo err1 >&2' with output using (o) error using (e)
  say 'not here'
catch c = user boom
  say 'write' c~description c~thrown 'errors:' e~items
end
i = .reader~new
o = .array~new
do
  address system 'cat' with input using (i) output using (o)
  say 'not here'
catch c = user boom
  say 'read' c~description c~thrown 'out:' o~items .reader~count
end
::class thrower inherit OutputStream
::method lineout
  use arg line
  throw user boom description ('w:' line)
::class reader inherit InputStream
::attribute count class
::method init class
  self~count = 0
::method linein
  .reader~count += 1
  if .reader~count = 2 then throw user boom description 'r2'
  return 'line' .reader~count
