do n = -3 to 700
  t = SysGetErrorText(n)
  if t == '' then say n '[]'
  else if pos('%', t) > 0 then say n t
end
say 34 '['SysGetErrorText(34)']' c2x(SysGetErrorText(34))
say 2 '['SysGetErrorText(2)']'
do n over 1784, 2147942402, -2147024894, 9002, 12002; signal on syntax; say n '['SysGetErrorText(n)']'; iterate; syntax: say n condition('o')~code; end
