t = .methodtester~new
do i = 1 to 5
  d = .directory~new
  d~condition = 'USER'
  select
    when i = 1 then d~description = 2 + 3
    when i = 2 then d~description = 12
    when i = 3 then d~description = 'abc'
    when i = 4 then d~description = 3.5
    otherwise d~description = .array~of(1)
  end
  r = t~TestDecodeCondition(d)
  say i '|' r[1] '|' r[4] '|' r[6]
end
exit
::requires 'METHODPackage.cls'
