say stream('nodir\x.txt', 'c', 'open read')
do f over .array~of('SysGetMessage', 'SysGetMessageX', 'SysLinVer'); say f try(f); end
say .RexxInfo~maxPathLength .RexxInfo~caseSensitiveFiles
exit
try: signal on syntax; interpret 'return' arg(1)'(1)'
syntax: return condition('o')~code
