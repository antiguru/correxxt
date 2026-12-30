/* COM1's parent and the texts of error numbers. */
parse version v; say v
do name over .array~of('COM1', 'com1', 'COM1:', 'COM9', 'LPT1', 'CONIN$', 'CONOUT$', 'NUL', 'nul', 'CON', 'PRN', 'AUX', 'COM1.txt', 'NUL.txt', 'dir\COM1', 'C:\COM1')
  f = .file~new(name)
  p = f~parentFile
  if p \== .nil then p = p~absolutePath
  say name '| absolutePath' f~absolutePath '| parent' f~parent '| parentFile' p
end
do n over .array~of(2, 5, 34, 106, 107, 112, 129, 193)
  say n '['SysGetErrorText(n)']'
end
empty = 0
do n = 0 to 1000
  if SysGetErrorText(n) == '' then empty += 1
end
say 'null strings from 0 to 1000:' empty
