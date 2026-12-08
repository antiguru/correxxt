/* The method of raise_propagate_return_required.rex: it traps SYNTAX, and
   its handler calls an internal routine that raises the condition again with
   RAISE PROPAGATE RETURN. */
::class w public
::method run
  signal on syntax name s
  call inner
  exit
inner:
  say 1 + "a"
s:
  call p
  say 'p back'
  exit
p:
  raise propagate return
