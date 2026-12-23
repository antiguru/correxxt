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
array = "a = .array~of(7); d = .directory~new; d~condition = 'ERROR'; d~rc = a; do; .methodtester~new~TestRaiseConditionObject(d)"
say 'array catch error code:' run(array"; catch error a; return 'caught' condition('o')~rc~class~id; end; return 'after'", "::options error syntax")
say 'array catch error 7:' run(array"; catch error 7; return 'caught'; end; return 'after'", "::options error syntax")
failing = "e = .failingeq~new; d = .directory~new; d~condition = 'ERROR'; d~rc = .array~of(7); do; .methodtester~new~TestRaiseConditionObject(d)"
say 'array catch error by a failing ==:' run(failing"; catch error e; return 'caught'; end; return 'after'", "::options error syntax", "::class failingeq; ::method '=='; return 1 / 0")
say 'internal call:' run("do; call inner; catch notready; return 'caught'; end; return 'after'; inner: .methodtester~new~TestRaiseCondition('NOTREADY'); return", "::options notready syntax")
exit
run: procedure
  signal on syntax
  source = .array~of(arg(1), arg(2), "::requires 'METHODPackage.cls'")
  if arg(3, 'e') then source~appendAll(arg(3)~makeArray(';'))
  r = .routine~new("case", source)
  return r~call
syntax:
  return 'SYNTAX' condition('O')~code
::requires 'METHODPackage.cls'
