do n over .array~of('COM1', 'NUL', 'com1', 'LPT1', 'CON', 'COM1:', '\\.\COM1', 'a\b:c', 'COM1.txt', 'PRN', 'AUX', 'CONIN$')
  f = .File~new(n)
  p = f~parent; if p == .nil then p = '.nil'
  pf = f~parentFile; if pf == .nil then pf = '.nil'
  say n 'parent' p 'parentFile' pf 'abs' f~absolutePath 'name' f~name 'fs-d' filespec('d', n) 'fs-n' filespec('n', n)
end
call lineout 'r.txt', 'x'; call lineout 'r.txt'
f = .File~new('r.txt')
say 'rename self' f~renameTo(.File~new('r.txt')) f~exists
say 'rename case' f~renameTo(.File~new('R.TXT')) .File~new('R.TXT')~exists SysFileTree('*.txt', 'a.', 'o') a.0
call lineout 's.txt', 'y'; call lineout 's.txt'
say 'rename onto' f~renameTo(.File~new('s.txt')) .File~new('r.txt')~exists linein('s.txt')
call stream 's.txt', 'c', 'close'
say 'move self' SysFileMove('s.txt', 's.txt') 'move case' SysFileMove('s.txt', 'S.TXT') 'move onto' SysFileMove('s.txt', 'r.txt') 'copy self' SysFileCopy('s.txt', 's.txt')
say 'rename none' .File~new('none')~renameTo(.File~new('none'))
call SysMkDir 'dd'
say 'rename dir self' .File~new('dd')~renameTo(.File~new('dd'))
