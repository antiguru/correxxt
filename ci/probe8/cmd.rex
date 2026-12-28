call on error name onerror
call on failure name onfailure
say 'default' address()
'echo default %OS%'
say 'rc' rc
do env over .array~of('COMMAND', 'SYSTEM', 'CMD', 'PATH', 'command')
  say '-- address' env
  interpret 'address' env '"echo' env '%OS%"'
  say 'rc' rc
end
address system
say 'now' address()
'echo after-address-system %OS%'
say 'rc' rc
exit
onerror: say 'ERROR condition, rc' rc; return
onfailure: say 'FAILURE condition, rc' rc; return
