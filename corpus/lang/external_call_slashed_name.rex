/* A program called by a full name with slashes finds the programs beside it,
   and so do findProgram and a ::REQUIRES in it. */
d = translate(directory(), '/', '\')'/slashed.d'
call SysMkDir d
call write d'/called.rex', .array~of("found = .context~package~findProgram('slashed_beside')", -
  "say 'findProgram' (found \== .nil)", "call slashed_beside", "say result required()", -
  "::requires 'slashed_required.cls'")
call write d'/slashed_beside.rex', .array~of("return 'beside'")
call write d'/slashed_required.cls', .array~of("::routine required public", "  return 'required'")
call (d'/called.rex')
do name over .array~of('called.rex', 'slashed_beside.rex', 'slashed_required.cls')
  call SysFileDelete d'/'name
end
call SysRmDir d
exit

write: procedure
  use arg file, lines
  s = .stream~new(file)
  s~arrayOut(lines)
  s~close
  return
