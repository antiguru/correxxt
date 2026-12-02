/* u04: r[instr.throw.propagation]. */
do i = 1 to 5
  do
    if i = 3 then throw user stop description (i)
  catch c = user stop
    say "caught at" c~description
    leave i
  end
  say i
end
x = .routine~new("r", "throw user rr description 'from routine'")
do
  x~call
catch c = user rr
  say c~description c~propagated
end
o = .c~new
do
  o~go
catch c = user deep
  say "deep" c~propagated sigl c~position
end
say "done"
::class c
::method go
  forward message "go2"
::method go2
  call ext
::routine ext
  interpret "throw user deep"
