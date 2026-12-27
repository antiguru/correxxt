names = .array~of('a\b:c', 'ab:\c', 'a/b:c', 'b.txt:s', '\\server\share\f.txt:s', -
  'C:\a\b.txt', 'C:a', '1:\a', '\\?\C:\a', '\\.\C:\a', '//?/C:/a')
do n over names
  say n'|D='filespec('d', n)'|P='filespec('p', n)'|N='filespec('n', n)'|L='filespec('l', n)'|E='filespec('e', n)
  f = .File~new(n)
  par = f~parent
  if par == .nil then par = '.nil'
  say '    File name='f~name'|parent='par'|absolutePath='f~absolutePath
end
