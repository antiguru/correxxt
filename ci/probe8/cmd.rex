call on error name onerror
call on failure name onfailure
cmds = .array~of( -
  'echo "a|b"', 'echo "a&b"', 'echo "<x>"', 'printf [%s] "a|b" c', 'printf [%s] "x>y"', -
  'cmd /c echo %OS%', 'cmd /c "echo a | sort"', -
  'myecho hi', 'sub\myecho2 hi', '  echo lead', 'ECHO upper', 'echo', -
  'printf [%s][%s] a\"b c', 'printf [%s] "a\\" b', 'printf [%s] a""b')
'mkdir sub 2>nul'
'copy /y "C:\Program Files\Git\usr\bin\echo.exe" myecho.exe >nul'
'copy /y "C:\Program Files\Git\usr\bin\echo.exe" sub\myecho2.exe >nul'
do c over cmds
  say '--' c
  c
  say 'rc' rc
end
do env over .array~of('COMMAND', 'SYSTEM', 'CMD', 'PATH')
  say '-- address' env 'echo %OS%'
  address value env 'echo %OS%'
  say 'rc' rc
end
say '-- default env' address()
exit
onerror: say 'ERROR condition, rc' rc; return
onfailure: say 'FAILURE condition, rc' rc; return
