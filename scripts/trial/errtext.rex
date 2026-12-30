do n = -3 to 700
  t = SysGetErrorText(n)
  if t == '' then say n '[]'
  else if pos('%', t) > 0 then say n t
end
do n over .array~of(1784, 2147942402, -2147024894, 9002, 12002, 15841); say n '['get(n)']'; end
exit
get: signal on syntax; return SysGetErrorText(arg(1))
syntax: return 'syntax' condition('o')~code
