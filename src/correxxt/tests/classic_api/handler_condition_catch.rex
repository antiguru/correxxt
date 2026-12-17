call TestAddCommandEnvironment "rc-condition", "condition"
conds = .array~of('ERROR', 'FAILURE', 'LOSTDIGITS', 'NOSTRING', 'NOTREADY')
do c over conds
  options = "::options" c "syntax"
  say c 'catch:' run("do; address 'rc-condition' '"c"'; catch" c"; return 'caught' rc; end; return 'after'", options)
  say c 'catch any:' run("do; address 'rc-condition' '"c"'; catch any; return 'caught' rc; end; return 'after'", options)
  say c 'catch user:' run("do; address 'rc-condition' '"c"'; catch user x; return 'caught'; end; return 'after'", options)
  say c 'none:' run("address 'rc-condition' '"c"'; return 'after'", options)
end
say 'FAILURE catch error:' run("do; address 'rc-condition' 'FAILURE'; catch error; return 'caught' rc; end; return 'after'", "::options error syntax")
say 'ERROR catch error 7:' run("do; address 'rc-condition' 'ERROR'; catch error 7; return 'caught' rc; end; return 'after'", "::options error syntax")
say 'ERROR catch error 8:' run("do; address 'rc-condition' 'ERROR'; catch error 8; return 'caught' rc; end; return 'after'", "::options error syntax")
exit
run: procedure
  signal on syntax
  r = .routine~new("case", arg(1, 'a'))
  return r~call
syntax:
  return 'SYNTAX' condition('O')~code
::requires 'FUNCTIONPackage.cls'
