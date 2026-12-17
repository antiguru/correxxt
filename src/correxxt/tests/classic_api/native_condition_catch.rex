conds = .array~of('ERROR', 'FAILURE', 'LOSTDIGITS', 'NOSTRING', 'NOTREADY')
do c over conds
  options = "::options" c "syntax"
  raise = ".methodtester~new~TestRaiseCondition('"c"', 'desc', , 7)"
  say c 'catch:' run("do;" raise"; catch" c"; return 'caught' condition('c'); end; return 'after'", options)
  say c 'catch any:' run("do;" raise"; catch any; return 'caught' condition('c'); end; return 'after'", options)
  say c 'catch user:' run("do;" raise"; catch user x; return 'caught'; end; return 'after'", options)
  say c 'none:' run(raise"; return 'after'", options)
end
say 'FAILURE catch error:' run("do; .methodtester~new~TestRaiseCondition('FAILURE'); catch error; return 'caught'; end; return 'after'", "::options failure syntax")
say 'ERROR catch error 7:' run("do; .methodtester~new~TestRaiseCondition('ERROR', , , 7); catch error 7; return 'caught'; end; return 'after'", "::options error syntax")
object = "d = .directory~new; d~condition = 'ERROR'; d~rc = 7; do; .methodtester~new~TestRaiseConditionObject(d)"
say 'object catch error 7:' run(object"; catch error 7; return 'caught' condition('o')~rc; end; return 'after'", "::options error syntax")
say 'object catch error 8:' run(object"; catch error 8; return 'caught'; end; return 'after'", "::options error syntax")
say 'internal call:' run("do; call inner; catch notready; return 'caught'; end; return 'after'; inner: .methodtester~new~TestRaiseCondition('NOTREADY'); return", "::options notready syntax")
exit
run: procedure
  signal on syntax
  r = .routine~new("case", .array~of(arg(1), arg(2), "::requires 'METHODPackage.cls'"))
  return r~call
syntax:
  return 'SYNTAX' condition('O')~code
::requires 'METHODPackage.cls'
