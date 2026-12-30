do a over .array~of("", "C", "c", "C:", "c:\", "C:\x", "C:/", "CC", "1", "1:", ":", "Z:", " C:", "C: ")
  call t "SysDriveMap('"a"')", "SysDriveMap(a)", a
end
do a over .array~of("USED", "used", "FREE", "Local", "bogus", "", " USED", "US", "USED ", "ALL")
  call t "SysDriveMap(, '"a"')", "SysDriveMap(, a)", a
  call t "SysDriveMap('C', '"a"')", "SysDriveMap('C', a)", a
end
call t "both bad", "SysDriveMap('1', 'bogus')"
call t "three", "SysDriveMap('C', 'USED', 'x')"
call t "none", "SysDriveMap()"
call t "nul", "SysDriveMap('C' || '00'x || 'zz')"
call t "nulopt", "SysDriveMap(, 'USED' || '00'x || 'zz')"
call t "nil", "SysDriveMap(.nil)"
call t "nilopt", "SysDriveMap(, .nil)"
call t "A", "SysDriveMap('A')"
exit
t: parse arg label, expr
  use arg , , a
  signal on syntax
  interpret "r =" expr
  say label '-> ['r']'
  return
syntax: o = condition('o'); say label '-> syntax' o~code '|' o~additional~toString('l', '|') '|' o~message
  return
