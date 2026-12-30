/* What the commands cd, set and their like do to the program. */
e = 'ENVIRONMENT'
base = directory()
call SysMkDir 'sub'; call SysMkDir 'sub\deep'; call SysMkDir 'a b'; call SysMkDir 'val'; call SysMkDir 'semi;x'; call SysMkDir 'a&b'; call SysMkDir "x'y"; call SysMkDir '~t'; call SysMkDir '-'
call lineout 'file', 'x'; call lineout 'file'
call value 'SUBV', 'val', e
call value 'Y', 'why', e
call value 'HOME', base'\sub', e
tab = '09'x
c = .array~of('cd', 'cd ', 'cd   ', 'CD', 'cd sub', 'CD sub', 'Cd sub', 'cd  sub', 'cd sub ', 'cd sub  ', 'cd "sub"', 'cd "a b"', 'cd a b', 'cd a b ', ,
 'cd a  b', 'cd sub\..', 'cd ..', 'cd..', 'cd.', 'cd .', 'cd\', 'cd \', 'cd /', 'cd/', 'cd /d sub', 'cd /D "a b"', 'cd /D' base'\sub', 'cd /d', 'cd /x sub', 'cd' base'\sub', 'cd "'base'\sub"', 'cd "'base'"\sub', ,
 'cd D:', 'cd D:\', 'cd /d D:\', 'cd C:', 'cd c:sub', 'C:', 'D:', 'd:', 'D: ', 'D:\', 'Q:', 'cd Q:\', 'D:x', '1:', ,
 'chdir sub', 'CHDIR "a b"', 'chdir', 'cd nosuch', 'cd file', 'cd sub\nosuch', 'cd "nosuch"', 'cd ""', 'cd "', 'cd "sub', 'cd sub"', 'cd su"b"', ,
 'cd sub & echo hi', 'cd sub && echo hi', 'cd sub&echo hi', 'cd nosuch & echo hi', 'cd sub | more', 'cd sub > out', 'cd > out', 'cd a&b', 'cd "a&b"', 'cd a^&b', 'cd semi;x', 'cd sub ; true', ,
 'cd %SUBV%', 'cd %NOSUCHV%', 'cd %subv%\..', 'cd ^sub', '@cd sub', '(cd sub)', '  cd sub', tab'cd sub', 'cd'tab'sub', 'cd=sub', 'cd,sub', 'cd .\sub', 'cd ./sub', 'cd sub/deep', 'cd sub\', 'cd sub/', 'cd /sub', ,
 "cd x'y", 'cd ~', 'cd ~t', 'cd ~/', 'cd -', 'cd $SUBV', 'cd s*', 'cd "s*"', 'cdx', 'cd.exe', 'pushd sub', 'popd', 'cmd /c cd sub', 'rem cd', 'cd sub'tab, 'cd /?', 'cd ...', 'cd ....')
s = .array~of('set X=1', 'SET X=1', 'Set X=1', 'set  X=1', 'set X=', 'set X', 'set X ', 'set "X=1"', 'set "X=1" ', 'set "X=1"z', 'set X = 1', 'set X= 1', 'set X=1 ', 'set X=1  ', 'set X=%Y%', 'set X=%y%tail', 'set X=a%Y%b%Y%c', 'set X=%NOSUCHV%', ,
 'set X=%NOSUCHV%z', 'set X=50%', 'set X=%%', 'set X=%Y', 'set X=%%Y%%', 'set X=%X%;more', 'set X=a & echo b', 'set X=a&b', 'set X="a&b"', 'set X="q"', 'set X=a^b', 'set X=a^^b', 'set X=a^&b', 'set /a X=1+2', 'SET /A X=3', 'set /p X=', 'set X=a>out2', 'set X=a|b', 'set X=a<b', ,
 'set X=a=b', 'set =3', 'set', 'set x=lower', 'set X=$Y', "set X='q'", 'set X=a\b', 'set X=a\\b', 'set X=C:\dir\', '@set X=1', '  set X=1', tab'set X=1', 'set'tab'X=1', 'set=X=1', 'set,X=1', 'set X=1'tab, 'set X=!Y!', 'set X=%Y:w=z%', 'set X=(1)', 'set /X=1', 'setx', 'set X=%Y%%Y%', 'set X=% %', 'set X=%=C:%', 'set nosuchq', ,
 'export X=1', 'unset X', 'EXPORT X=1', 'export', 'unset', 'setlocal', 'set X=1 & set Z=2', 'set X="a b', 'set X=;1', 'set ;X=1', 'set X=a;b')
do env over .array~of('system', 'cmd', 'path', '')
  say '--- env ['env']'
  do item over c; call one env, item, 0; end
  if env == 'path' | env == '' then iterate
end
say '--- set'
do env over .array~of('system', 'path')
  do item over s; call one env, item, 1; end
end
say '--- with'
do item over .array~of('cd sub', 'set X=1', 'cd', 'D:')
  call directory base; call value 'X', 'old', e
  address system item with output stem o. error stem r.
  say '['item'] rc' rc 'dir' at() 'X ['value('X', , e)'] o' o.0 'r' r.0
end
address system 'echo x' with output stem o.
call directory base
'cd sub'
say 'after with' rc at()
exit
at: d = directory(); if d == base then return '.'; if abbrev(d, base) then return substr(d, length(base) + 1); return d
one:
  parse arg env, item, vars
  call directory base
  call value 'X', 'old', e; call value 'Z', '', e
  hit = ''
  signal on error name bad; signal on failure name bad
  address value env
  item
  hit = 'ok'
  signal shown
bad: hit = condition('c')
shown: signal off error; signal off failure
  xrc = rc
  address
  line = '[' || translate(item, 'T', '09'x) || ']' hit xrc 'dir' at()
  if vars then line = line 'X ['translate(value('X', , e), 'T', '09'x)'] Z ['value('Z', , e)']'
  say line
  return
