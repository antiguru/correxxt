/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/* CHARS() and LINES() of a standard input that is a pipe tell at once whether data waits, before it
   comes, while it waits and after its end. The caller sends a line once it has read `send`, and
   closes the pipe once it has read `close`. Each failed check ends the program with its number. */
/* spec: bif.chars.transient, bif.lines.transient */
call time 'r'
if chars() \== 0 then exit 1
if lines() \== 0 then exit 2
if time('e') > 2 then exit 3
say 'send'
do 100 while lines() == 0
  call SysSleep 0.05
end
if lines() \== 1 | chars() \== 1 then exit 4
if linein() \== 'abc' then exit 5
if chars() \== 0 | lines() \== 0 then exit 6
say 'close'
if linein() \== '' then exit 7
if chars() \== 0 | lines() \== 0 then exit 8
if time('e') > 15 then exit 9
exit 0
