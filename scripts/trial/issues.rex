say stream('nodir\x.txt', 'c', 'open read')
'nosuchcommand_zz'
say rc .rs
'cd sub ; true'
say 'semi' rc .rs
'cd nosuch'
say 'nosuch' rc .rs
'cd nosuch & echo hi'
say 'amp' rc .rs
'cd'
say 'cd' rc
'cd "nosuch"'
say 'quoted' rc
'cd ~'
say 'tilde' rc directory()
do f over 'SysGetMessage', 'SysGetMessageX', 'SysLinVer'
  signal on syntax
  interpret 'r =' f"(1)"
  say f r
  iterate
 syntax: say f condition('o')~code
end
