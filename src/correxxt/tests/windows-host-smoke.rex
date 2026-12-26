/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/* What a command and a stream answer on Windows. Each failed check ends the program with its
   number. */
/* spec: env.commands.windows.rc */
address cmd 'exit 127'
if rc <> 127 | .rs <> 1 then exit 1
address cmd 'exit 3'
if rc <> 3 | .rs <> 1 then exit 2
address path ''
if rc <> 1 | .rs <> -1 then exit 3
signal on failure name notStarted
address path 'correxxt-no-such-program-4711'
exit 4
notStarted:
if rc <> 1 | .rs <> -1 then exit 5
signal off failure
/* spec: bif.stream.windows.errors */
missing = 'correxxt-no-such-dir-4711\x.txt'
if stream(missing, 'c', 'open read') \== 'ERROR:2' then exit 6
call linein missing
if stream(missing, 'd') \== 'ERROR:2 No such file or directory' then exit 7
file = 'correxxt-host-smoke.txt'
call lineout file, 'x'
call lineout file
if stream(file, 'c', 'open read') \== 'READY:' then exit 8
call lineout file, 'y'
if stream(file, 'd') \== 'ERROR:13 Permission denied' then exit 9
call stream file, 'c', 'close'
call SysFileDelete file
held = value('REXX_TEST_HELD_FILE', , 'ENVIRONMENT')
if held == '' then exit 10
if stream(held, 'c', 'open read') \== 'ERROR:13' then exit 11
exit 0
