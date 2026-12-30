do n over .array~of('d1', 'd2', 'd3', 'full'); call SysMkDir n; end
call lineout 'full\x', 'x'; call lineout 'full\x'; call lineout 'f1', '1'; call lineout 'f1'; call lineout 'f2', '2'; call lineout 'f2'
call r 'f1', 'f1'; call r 'f1', 'F1'; call r 'F1', 'f1'; call r 'f1', 'f2'; call r 'd1', 'd1'; call r 'd1', 'D1'; call r 'D1', 'd2'; call r 'd1', 'full'; call r 'f1', 'd1'; call r 'd1', 'f1'; call r 'd1', 'd1\in'; call r 'd1', 'nodir\x'; call r 'none', 'none'; call r 'none', 'f1'; call r 'full', 'full'; call r 'full', 'FULL'; call r 'd1', 'dnew'; call r 'f1', '.\f1'; call r 'f1', 'fnew'
exit
r: parse arg a, b
  z = .File~new(a)~renameTo(.File~new(b))
  call SysFileTree '*', 'l.', 'BO'
  l = ''; do i = 1 to l.0; l = l filespec('n', l.i); end
  say a '->' b ':' z '|' l
  return
