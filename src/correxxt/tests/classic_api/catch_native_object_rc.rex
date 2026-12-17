t = .methodtester~new
obj = .object~new
d = .directory~new
d~condition = 'ERROR'
d~rc = obj
d~description = 'native'
do
  x = t~TestRaiseConditionObject(d)
catch error 'an Object'
  say 'plain: string code'
catch error obj
  say 'plain: object code'
end
call on error name handler
do
  x = t~TestRaiseConditionObject(d)
catch error obj
  say 'call on: object code'
end
call off error
say 'end'
exit
handler:
  say 'handler'
  return
::requires 'METHODPackage.cls'
