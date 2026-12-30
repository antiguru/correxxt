e = 'ENVIRONMENT'
base = directory()
call SysMkDir 'sub'; call SysMkDir 'a b'
call value 'Y', 'why', e; call value 'N', 'nam', e; call value 'EMPTYV', '', e
address system
do item over .array~of('set X=%NO%Y%', 'set X=%NO%N%Y%', 'set X=%Y%N%', 'set X=%y%', 'set X=%Y %', 'set X=%EMPTYV%|', 'set X=[%EMPTYV%]', 'set %N%=1', 'set X%N%=1', 'set X=a%', 'set X=%%%Y%', 'set X="%Y%"', "set X=%Y%'%Y%'", ,
 'set X=', 'set X=%', '@set X=1', '@ set X=1', ' @set X=1', '@@set X=1', '@ @set X=1', 'set  =1', 'set X==', 'set X= ', 'set X=%N%=%Y%', 'set "X"=1', 'set X=a^%Y%', 'set PATHQ=%PATHQ%;z')
  call directory base
  call value 'X', 'old', e; call value 'nam', 'none', e; call value 'Xnam', 'none', e
  item
  xrc = rc
  say '['item']' xrc 'X ['value('X', , e)'] nam' value('nam', , e) 'Xnam' value('Xnam', , e)
  'if defined X (echo defined) else echo undefined'
end
do item over .array~of('@ cd sub', ' @cd sub', '@@cd sub', '@cd', '@', '@C:', '@D:', ' D:', '  D:  ', 'D: x', '?:', '::', ' :', 'dd:', '@chdir sub', 'cd "a b" ', 'cd "a b "', 'cd  "a b"', 'cd "sub" x', 'cd D:..', 'cd \\server', 'cd NUL', 'cd COM1', 'cd C:\Windows\', 'cd C:\WINDOWS', 'cd SUB', 'cd .', 'cd C:\\Windows', 'cd //?/C:/Windows', 'cd \\?\C:\Windows')
  call directory base
  item
  say '['item']' rc .rs 'dir' directory()
end
say 'drives'
call directory base
call SysMkDir 'D:\zzq'; call SysMkDir 'D:\zzq\in'
say directory('D:\zzq') directory('C:') directory('D:') directory('D:in') directory('D:\') directory('C:') directory('D:zzq')
call directory base
'cd D:\zzq'; say rc directory(); 'C:'; say rc directory(); 'D:'; say rc directory(); 'cd C:'; say rc directory(); 'cd D:in'; say rc directory(); 'cd C:sub'; say rc directory()
call directory base
say qualify('D:x') qualify('C:x')
'echo %=D:%'
address system 'cd sub' with input using 'x'; say rc directory()
call directory base
h = .myh~new
call directory base
address path
'cd sub'
say rc .rs directory()
exit
::class myh
