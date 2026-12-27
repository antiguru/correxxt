call lineout 'tb1.bat', '@echo bat %*'; call lineout 'tb1.bat'
call lineout 'tc2.cmd', '@echo cmd %*'; call lineout 'tc2.cmd'
call on error name onerror
call on failure name onfailure
cmds = .array~of( -
  'echo a | sort', 'echo a > out1.txt', 'type out1.txt', 'echo a < nul', -
  'echo ^x', 'printf %s^%s x y', 'echo (x)', 'echo "a b"', 'printf [%s] "a b" c', -
  'echo %OS%', 'printf [%s] %OS%', 'printf [%s] %%OS%%', -
  'tb1 x', 'tb1.bat x', 'tc2 x', 'tc2.cmd x', -
  '"C:\Program Files\Git\usr\bin\echo.exe" spaced', 'C:\Program Files\Git\usr\bin\echo.exe spaced', -
  'dir --version', 'nosuchprog x', 'nosuchprog x | sort', 'exit 3', 'false', 'sh -c "exit 4"', -
  'echo a&echo b', 'echo a && echo b', 'echo x,y;z', 'echo x=y')
do c over cmds
  say '--' c
  c
  say 'rc' rc
end
exit
onerror: say 'ERROR condition, rc' rc; return
onfailure: say 'FAILURE condition, rc' rc; return
