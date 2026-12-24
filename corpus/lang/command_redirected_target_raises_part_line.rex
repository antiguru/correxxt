/* A target line that raises ends its piece: the piece's part line is
   dropped rather than joined to the next piece's first line. The command
   writes its first piece with one write, and its second only once the
   target has taken the first piece's first line, so that the two pieces
   never arrive as one and the first never arrives in parts. The marker
   sits in a directory this run creates, so another run never shares it. */
do until SysMkDir(d) = 0
  d = SysTempFileName('/tmp/correxxt-part-line-????')
end
m = d'/taken'
o = .Bad~new(m)
signal on syntax name raised
address system 't=$(mktemp); printf "a\nb\nc" > "$t"; cat "$t"; rm -f "$t";',
  'i=0; while [ ! -e' m '] && [ $i -lt 1000 ]; do sleep 0.01; i=$((i+1)); done;',
  'printf "d\ne\n"' with output using (o)
say 'not here'
raised:
say 'trapped' condition('o')~code 'calls' o~calls
call SysFileDelete m
call SysRmDir d
exit

::class Bad subclass OutputStream
::attribute calls
::attribute marker
::method init
  use arg marker
  self~marker = marker
  self~calls = 0
::method lineout
  use arg line
  self~calls += 1
  say 'O:'line
  if line == 'a' then do
    call lineout self~marker, 'taken'
    call lineout self~marker
    return 1 / 0
  end
  return 0
