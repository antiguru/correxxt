call TestAddCommandEnvironment "rc-condition", "condition"
t = .METHODtester~new
say 'before:' run("use arg t; t~TestRaiseCondition('NOTREADY', 'd'); return 'after'", t)
say 'after a handler:' run("use arg t; address 'rc-condition' 'USER FOO'; t~TestRaiseCondition('NOTREADY', 'd'); return 'after'", t)
exit
run: procedure
  signal on syntax
  r = .routine~new("case", .array~of(arg(1), "::options notready syntax"))
  return r~call(arg(2))
syntax:
  return 'SYNTAX' condition('O')~code
::requires 'FUNCTIONPackage.cls'
::requires 'METHODPackage.cls'
