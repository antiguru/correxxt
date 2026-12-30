/* SPDX-License-Identifier: MIT OR Apache-2.0 */
use strict arg root
/* All Windows-only entries in the project inventory must be callable. */
windowsRoutines = 'RxMessageBox RxWinExec SysBootDrive SysCurPos SysCurState SysDriveInfo SysDriveMap',
  'SysFileSystemType SysFromUnicode SysGetLongPathName SysGetShortPathName SysIni',
  'SysIsFileCompressed SysIsFileEncrypted SysIsFileNotContentIndexed SysIsFileOffline',
  'SysIsFileSparse SysIsFileTemporary SysShutdownSystem SysSwitchSession',
  'SysSystemDirectory SysTextScreenRead SysTextScreenSize SysToUnicode SysVolumeLabel',
  'SysWaitNamedPipe SysWinDecryptFile SysWinEncryptFile SysWinGetPrinters',
  'SysWinGetDefaultPrinter SysWinSetDefaultPrinter SysWinVer'
do routine over windowsRoutines~makeArray(' ')
  if RxFuncQuery(routine) <> 0 then do
    say 'Missing Windows RexxUtil routine' routine
    exit 145
  end
end
/* spec: util.windows.unix-only */
do routine over .array~of('SysGetMessage', 'SysGetMessageX', 'SysLinVer')
  if RxFuncQuery(routine) <> 1 then exit 178
end
signal on syntax name unixOnly
call SysLinVer
exit 179
unixOnly:
if condition('O')~code <> 43.1 then exit 180
signal off syntax
/* spec: util.windows.error-text */
if SysGetErrorText(-3) \== '' then exit 181
if SysGetErrorText(2) == '' then exit 182
/* A program called by a name in capitals is named as its file is. */
here = directory()
call directory root
call lineout 'smokecallee.rex', 'parse source . . name; return name'
call lineout 'smokecallee.rex'
call smokecallee
if right(result, 15) \== 'smokecallee.rex' then exit 183
call SysFileDelete 'smokecallee.rex'
call directory here
/* spec: util.windows.version */
windowsVersion = value('REXX_TEST_WINDOWS_VERSION', , 'ENVIRONMENT')
if SysVersion() \== windowsVersion | SysWinVer() \== windowsVersion then exit 47
/* spec: util.windows.system-paths */
systemDir = value('REXX_TEST_SYSTEM_DIRECTORY', , 'ENVIRONMENT')
bootDrive = value('REXX_TEST_BOOT_DRIVE', , 'ENVIRONMENT')
if SysBootDrive() \== bootDrive then exit 17
if SysSystemDirectory() \== systemDir then exit 18
/* spec: util.windows.volume */
numeric digits 20
currentDrive = value('REXX_TEST_CURRENT_DRIVE', , 'ENVIRONMENT')
driveRoot = translate(currentDrive, 'abcdefghijklmnopqrstuvwxyz', 'ABCDEFGHIJKLMNOPQRSTUVWXYZ') || '\'
driveFormat = value('REXX_TEST_VOLUME_FORMAT', , 'ENVIRONMENT')
driveLabel = value('REXX_TEST_VOLUME_LABEL', , 'ENVIRONMENT')
driveSize = value('REXX_TEST_VOLUME_SIZE', , 'ENVIRONMENT')
if SysFileSystemType() \== driveFormat | SysFileSystemType(driveRoot) \== driveFormat then exit 32
if SysVolumeLabel() \== driveLabel | SysVolumeLabel(driveRoot) \== driveLabel then exit 33
parse value SysDriveInfo(driveRoot) with actualDrive free total label
if actualDrive \== currentDrive | total \== driveSize | label \== driveLabel then exit 34
if \datatype(free, 'Whole') then exit 35
if free < 0 | free > total then exit 36
/* spec: util.windows.drive-map */
used = value('REXX_TEST_USED_DRIVES', , 'ENVIRONMENT')
free = value('REXX_TEST_FREE_DRIVES', , 'ENVIRONMENT')
if SysDriveMap('a:', 'used') \== used then exit 48
if SysDriveMap('A:', 'FREE') \== free then exit 49
if wordpos(bootDrive, SysDriveMap()) = 0 then exit 50
if wordpos(bootDrive, SysDriveMap('A:', 'LOCAL')) = 0 then exit 51
if SysDriveMap('c') \== SysDriveMap() then exit 146
do given over .array~of('', 'C:\', 'C:/', 'CC', '1:', ':', ' C:', 'C: ')
  if driveError(given, 'USED') \== 40.930 then exit 147
end
do given over .array~of('', 'US', 'USED ', 'ALL')
  if driveError('C', given) \== 40.920 then exit 148
end
if driveError('1', 'ALL') \== 40.930 then exit 149
if SysDriveInfo('?:') \== '' | SysFileSystemType('?:') \== '' | SysVolumeLabel('?:') \== '' then exit 37
if SysLoadFuncs() <> 0 | SysDropFuncs() <> 0 | SysUtilVersion() = "" then exit 12
if \datatype(SysCls(), "Whole") then exit 16
dir = root || '\rexxutil-smoke'
source = dir || '\source'
copy = dir || '\copy'
moved = dir || '\moved'
if SysMkDir(dir) <> 0 then exit 1
if \SysIsFileDirectory(dir) | SysIsFileLink(dir) then exit 2
call lineout source, 'content'
call stream source, 'c', 'close'
if SysFileSearch('CONTENT', source, 'hits.', 'n') <> 0 then exit 38
if hits.0 <> 1 | hits.1 \== '1 content' then exit 39
hits = .array~of('discard me')
if SysFileSearch('CONTENT', source, hits, 'C') <> 0 | hits~items <> 0 then exit 40
if SysFileSearch('content', dir, hits) <> 3 then exit 41
call value 'REXX_TEST_SEARCH_PATH', dir || '\missing;' || '"' || dir || '"', 'ENVIRONMENT'
if SysSearchPath('REXX_TEST_SEARCH_PATH', 'source', 'N') \== source then exit 42
if SysSearchPath('REXX_TEST_SEARCH_PATH', source) \== source then exit 43
if SysSearchPath('REXX_TEST_SEARCH_PATH', 'sourc*') \== '' then exit 44
savedDirectory = directory()
selected = directory(dir)
if selected == '' then exit 52
if SysSearchPath('REXX_TEST_MISSING_SEARCH_PATH', 'source') \== selected || '\source' then exit 45
if SysSearchPath('REXX_TEST_MISSING_SEARCH_PATH', 'source', 'N') \== '' then exit 46
call directory savedDirectory
if length(SysGetFileDateTime(source, 'Creation')) <> 19 then exit 13
if SysGetFileDateTime(source) <> SysGetFileDateTime(source, 'Write') then exit 14
/* spec: util.syssetfiledatetime.windows */
created = SysGetFileDateTime(source, 'C')
accessed = SysGetFileDateTime(source, 'A')
if SysSetFileDateTime(source, '2004-12-17', '11:12:13') <> 0 then exit 19
if SysGetFileDateTime(source) \== '2004-12-17 11:12:13' then exit 20
if SysSetFileDateTime(source, , '04:05:06') <> 0 then exit 21
if SysSetFileDateTime(source, '2005-09-14') <> 0 then exit 22
if SysSetFileDateTime(source, '2005-02-29') <> -1 then exit 23
if SysGetFileDateTime(source) \== '2005-09-14 04:05:06' then exit 24
if SysGetFileDateTime(source, 'C') \== created then exit 25
if SysGetFileDateTime(source, 'A') \== accessed then exit 26
if SysSetFileDateTime(source) <> 0 then exit 30
if SysGetFileDateTime(source) <= '2005-09-14 04:05:06' then exit 31
if SysSetFileDateTime(dir, '2004-12-17', '11:12:13') <> 0 then exit 27
if SysGetFileDateTime(dir) \== '2004-12-17 11:12:13' then exit 28
if SysFileCopy(source, copy) <> 0 then exit 3
if SysFileMove(copy, moved) <> 0 then exit 4
if SysFileMove(source, moved) = 0 then exit 5
if linein(moved) <> 'content' then exit 6
call stream moved, 'c', 'close'
if SysFileDelete(source) <> 0 | SysFileDelete(moved) <> 0 then exit 7
/* spec: util.windows.file-name-spelling */
fullName = dir || '\Some Long Name.txt'
call lineout fullName, 'name check'
call stream fullName, 'c', 'close'
shortFull = SysGetShortPathName(fullName)
if shortFull == '' then exit 73
if translate(SysGetLongPathName(shortFull)) \== translate(fullName) then exit 74
savedDirectory = directory()
if directory(dir) == '' then exit 75
shortRelative = SysGetShortPathName('Some Long Name.txt')
if shortRelative == '' | pos('\', shortRelative) <> 0 then exit 76
if translate(SysGetLongPathName(shortRelative)) \== 'SOME LONG NAME.TXT' then exit 77
rootName = substr(fullName, 3)
if translate(SysGetLongPathName(rootName)) \== translate(rootName) then exit 80
if SysGetLongPathName('gone.txt') \== '' | SysGetShortPathName('gone.txt') \== '' then exit 78
call directory savedDirectory
if SysFileDelete(fullName) <> 0 then exit 79
caseParent = value('REXX_TEST_CASE_PARENT', , 'ENVIRONMENT')
if caseParent \== '' then do
  if directory(caseParent || '\Foo') == '' then exit 81
  if linein('entry.txt') \== 'upper' then exit 82
  call stream 'entry.txt', 'c', 'close'
  longCase = SysGetLongPathName('..\foo\entry.txt')
  if longCase == '' then exit 83
  if linein(longCase) \== 'lower' then exit 84
  call stream longCase, 'c', 'close'
  shortCase = SysGetShortPathName('..\foo\entry.txt')
  if shortCase == '' then exit 85
  if linein(shortCase) \== 'lower' then exit 86
  call stream shortCase, 'c', 'close'
  call directory savedDirectory
end
/* spec: util.sysfiletree.windows */
if SysMkDir(dir || '\tree') <> 0 then exit 87
treeFile = dir || '\tree\Mixed.TXT'
if charout(treeFile, 'data') <> 0 then exit 88
call stream treeFile, 'c', 'close'
if SysSetFileDateTime(treeFile, '2024-02-03', '14:05:06') <> 0 then exit 89
if SysFileTree(dir || '\*.txt', 'matches.', 'FSO') <> 0 then exit 90
if matches.0 <> 1 | matches.1 \== treeFile then exit 91
treeResults = .array~of('old-1', 'old-2')
if SysFileTree(dir || '\tree\*.*', treeResults, 'FLH') <> 0 then exit 92
if treeResults~items <> 1 then exit 93
if left(treeResults[1], 19) \== '2024-02-03 14:05:06' then exit 94
if word(treeResults[1], 3) \== '4' then exit 95
if right(treeResults[1], length(treeFile)) \== treeFile then exit 96
if SysFileTree(treeFile, 'matches.', 'FO', , '**+**') <> 0 then exit 97
if SysFileTree(treeFile, 'matches.', 'FO', '**+**') <> 0 then exit 98
if matches.0 <> 1 | matches.1 \== treeFile then exit 99
if SysFileTree(treeFile, 'matches.', 'F', , '**-**') <> 0 then exit 100
if SysFileTree(treeFile, 'matches.', 'FO', '**+**') <> 0 then exit 101
if matches.0 <> 0 then exit 102
if SysFileDelete(treeFile) <> 0 | SysRmDir(dir || '\tree') <> 0 then exit 103
if SysRmDir(dir) <> 0 then exit 8
missing = dir || '\missing'
if SysIsFileCompressed(missing) | SysIsFileEncrypted(missing) then exit 9
if SysIsFileNotContentIndexed(missing) | SysIsFileOffline(missing) then exit 10
if SysIsFileSparse(missing) | SysIsFileTemporary(missing) then exit 11
if SysGetFileDateTime(missing) <> -1 then exit 15
if SysSetFileDateTime(missing) <> -1 then exit 29

/* spec: util.windows.efs */
if SysWinEncryptFile(missing) <= 0 | SysWinDecryptFile(missing) <= 0 then exit 53
probe = value('REXX_TEST_EFS_PROBE', , 'ENVIRONMENT')
if probe \== '' then do
  if \SysIsFileEncrypted(probe) then exit 54
  if SysWinDecryptFile(probe) <> 0 then exit 55
  if SysIsFileEncrypted(probe) then exit 56
  if SysWinEncryptFile(probe) <> 0 then exit 57
  if \SysIsFileEncrypted(probe) then exit 58
  if linein(probe) \== 'test data' then exit 59
  call stream probe, 'c', 'close'
end

/* spec: util.systempfilename.answer */
prefix = dir || '\temporary'
temporary = SysTempFileName(prefix || 'QQ', 'Q')
if left(temporary, length(prefix)) \== prefix then exit 60
digits = substr(temporary, length(prefix) + 1)
if length(digits) <> 2 | verify(digits, '0123456789') <> 0 then exit 61
if SysFileExists(temporary) then exit 62
if SysTempFileName(dir || '\never') \== '' then exit 63

/* spec: util.windows.console-size */
size = SysTextScreenSize()
if words(size) <> 2 | size \== SysTextScreenSize('buffersize') then exit 64
if words(SysTextScreenSize('WINDOWRECT')) <> 4 then exit 65
if words(SysTextScreenSize('MAXWINDOWSIZE')) <> 2 then exit 66
if size == '0 0' then do
  if SysTextScreenSize('WINDOWRECT') \== '0 0 0 0' then exit 67
  if SysTextScreenSize('MAXWINDOWSIZE') \== '0 0' then exit 68
  if SysTextScreenSize('BUFFERSIZE', 25, 80) <= 0 then exit 69
  if SysTextScreenSize('WINDOWRECT', 0, 0, 24, 79) <= 0 then exit 70
end
if SysTextScreenSize('BUFFERSIZE', 32768, 80) <> 87 then exit 71
if SysTextScreenSize('WINDOWRECT', 0, 0, 24, 32768) <> 87 then exit 72

/* spec: util.windows.code-pages */
converted = .stem~new
if SysToUnicode('41C3A900'x, 'UTF8', 'ERR_INVALID_CHARS', converted) <> 0 then exit 110
if converted['!TEXT'] \== '4100E9000000'x then exit 111
if SysFromUnicode(converted['!TEXT'], 'UTF8', '0', , 'back.') <> 0 then exit 112
if back.!TEXT \== '41C3A900'x | back.!USEDDEFAULTCHAR <> 0 then exit 113
if SysToUnicode('FF'x, 'UTF8', 'ERR_INVALID_CHARS', converted) <> 1113 then exit 114
if converted['!TEXT'] \== '4100E9000000'x then exit 115
if SysFromUnicode('0026'x, 1252, , '!', 'back.') <> 0 then exit 116
if back.!TEXT \== '!' | back.!USEDDEFAULTCHAR <> 1 then exit 117
if SysToUnicode('', 'UTF8', , converted) <> 0 | converted['!TEXT'] \== '' then exit 118
if SysFromUnicode('', 'UTF8', , , 'back.') <> 0 then exit 119
if back.!TEXT \== '' | back.!USEDDEFAULTCHAR <> 0 then exit 162
if SysFromUnicode('4100'x, 'UTF8', , '?', 'back.') <> 0 then exit 163
if back.!TEXT \== 'A' | back.!USEDDEFAULTCHAR <> 0 then exit 164

/* spec: util.windows.ini */
iniFile = SysTempFileName(root || '\rexxutil-ini-????.ini')
if SysIni(iniFile, 'correxxt', 'test') \== 'ERROR:' then exit 120
if SysIni(iniFile, 'correxxt', 'test', 'value') \== '' then exit 121
signal on syntax name missingIniKey
call SysIni iniFile, 'correxxt'
exit 165
missingIniKey:
if condition('O')~code <> 88.901 then exit 166
signal off syntax
if SysIni(iniFile, 'correxxt', '') \== 'ERROR:' then exit 167
if SysIni(iniFile, 'CORREXXT', 'TEST') \== 'value' then exit 122
if SysIni(iniFile, 'ALL:', 'sections.') \== '' then exit 123
if sections.0 <> 1 | sections.1 \== 'correxxt' then exit 124
keys = .array~of('old1', 'old2')
if SysIni(iniFile, 'correxxt', 'ALL:', keys) \== '' then exit 125
if keys~items <> 1 | keys[1] \== 'test' then exit 126
if SysIni(iniFile, 'correxxt', 'test', 'DELETE:') \== '' then exit 127
if SysIni(iniFile, 'correxxt', 'test') \== 'ERROR:' then exit 128
if SysIni(iniFile, 'ALL:', 'sections.', '') \== '' then exit 169
/* Deleting a section's last key leaves its header; the section can still be deleted. */
if SysIni(iniFile, 'CORREXXT', 'DELETE:') \== '' then exit 170
if SysIni(iniFile, 'ALL:', 'sections.') \== 'ERROR:' | sections.0 <> 0 then exit 171
if SysIni(iniFile, 'correxxt', 'DELETE:') \== 'ERROR:' then exit 172
/* A missing key is reported before the file name is converted. */
signal on syntax name missingKeyBadFile
call SysIni 'caf' || 'E9'x || '.ini', 'correxxt'
exit 173
missingKeyBadFile:
if condition('O')~code <> 88.901 then exit 174
signal off syntax
if SysFileDelete(iniFile) <> 0 then exit 129

/* spec: util.windows.console-cursor */
if words(SysCurPos()) <> 2 then exit 130
if SysTextScreenRead(0, 0, 0) \== '' then exit 131
if SysTextScreenRead(-1, 0, 1) \== '' then exit 132

/* spec: util.windows.printers */
printerRc = SysWinGetPrinters('printers.')
if printerRc <> 0 & printerRc <> 1 then exit 140
if printerRc = 1 & printers.0 <> 0 then exit 141
do i = 1 to printers.0
  if countstr(',', printers.i) < 2 then exit 142
end
if SysWinSetDefaultPrinter('') = 0 then exit 144

/* spec: util.windows.interaction */
pipe = value('REXX_TEST_NAMED_PIPE', , 'ENVIRONMENT')
if pipe == '' then exit 150
if SysWaitNamedPipe(pipe, 200) <> 0 then exit 151
if SysWaitNamedPipe(pipe || '-missing', 200) <> 2 then exit 152
if SysSwitchSession(pipe || '-missing') = 0 then exit 153
/* spec: util.windows.process */
if SysQueryProcess() <= 0 | SysQueryProcess('TID') <= 0 then exit 156
if SysQueryProcess() <> SysQueryProcess('PID') then exit 157
if SysSetPriority('NORMAL', 'NORMAL') <> 0 then exit 158
if SysQueryProcess('PPRIO') \== 'NORMAL' | SysQueryProcess('TPRIO') \== 'NORMAL' then exit 168
if SysSetPriority('not-a-class', 'NORMAL') <> 307 then exit 159
signal on syntax name unknownSelector
call SysQueryProcess 'X'
exit 175
unknownSelector:
if condition('O')~code <> 40.1 then exit 176
signal off syntax
times = SysQueryProcess('PTIME')
parse var times day clock kernel user
if words(times) <> 4 | length(day) <> 10 | substr(day, 5, 1) \== '-' | length(clock) <> 8,
  | \datatype(kernel, 'N') | \datatype(user, 'N') then exit 177
if RxWinExec('"' || systemDir || '\correxxt-does-not-exist-961.exe"', 'HIDE') <> 2 then exit 160
command = '"' || systemDir || '\cmd.exe" /D /C exit 0'
if RxWinExec(command, 'HIDE') <= 32 then exit 161
signal on syntax name rejected
call RxMessageBox 'unopened', , 'invalid-button'
exit 154
rejected:
if condition('O')~code <> 40.920 then exit 155
exit 0

driveError: procedure
  use strict arg drive, mode
  signal on syntax
  answer = SysDriveMap(drive, mode)
  return 'answered' answer
syntax:
  return condition('O')~code
