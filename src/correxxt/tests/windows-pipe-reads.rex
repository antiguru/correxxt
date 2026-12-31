/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/* CHARS, LINES, CHARIN and LINEIN on a named pipe wait for its data while the other activities run,
   and a halt ends the wait. The server answers each line that it reads half a second later: with the
   rest of a line `send ...`, a `/` standing for the line end, and by closing after `close`. A `~`
   parts two writes, of which the first can be of no bytes, and `count` asks for the lines 1 to 200,
   each a write of its own a few milliseconds after the last. `quick` asks for `qrs` 1000 times, each
   a write of its own within a millisecond of the last. Each failed check ends the program with its
   number. */
/* spec: bif.chars.transient, bif.lines.transient, bif.linein.transient, bif.charin.transient */
use arg name
pipe = .stream~new(name)
clock = .ticker~new~~run
if pipe~open('both') \== 'READY:' then call fail 1
call ask 'send ab'
if pipe~chars \== 1 then call fail 2
if \waited() then call fail 3
if pipe~charin(, 2) \== 'ab' then call fail 4
call ask 'send c/d'
if pipe~lines \== 1 then call fail 5
if \waited() then call fail 6
if pipe~lines('n') \== 1 | pipe~chars \== 1 then call fail 7
if pipe~linein \== 'c' then call fail 8
/* The line whose start has come is read whole. */
call ask 'send e/'
if pipe~linein \== 'de' then call fail 9
if \waited() then call fail 10
call ask 'send fg'
if pipe~charin(, 2) \== 'fg' then call fail 11
if \waited() then call fail 12
/* A halt ends each wait. CHARS and LINES then answer 0 at once until the next read. */
if halted('CHARS') \== 0 then call fail 13
if pipe~chars \== 0 | pipe~lines \== 0 then call fail 14
call ask 'send hij/'
if pipe~linein \== 'hij' then call fail 15
if halted('LINES') \== 0 then call fail 16
call ask 'send k/'
if pipe~linein \== 'k' then call fail 17
if halted('LINEIN') \== '' | pipe~state \== 'ERROR' then call fail 18
if halted('CHARIN') \== '' | pipe~description~word(1) \== 'ERROR:4' then call fail 19
/* What came before the halt stays for the next read. */
call ask 'send lm'
call SysSleep 1
if halted('LINEIN') \== '' then call fail 20
call ask 'send n/'
if pipe~linein \== 'lmn' then call fail 21
/* A write of no bytes ends no wait. */
call ask 'send ~op/'
if pipe~chars \== 1 then call fail 22
if \waited() then call fail 23
if pipe~linein \== 'op' then call fail 24
/* What comes just as CHARS looks for it stays for the next read. */
call ask 'quick'
do 1000
  if pipe~chars \== 1 then call fail 40
  if pipe~charin(, 3) \== 'qrs' then call fail 41
end
/* A line that is longer than any one read of the pipe. */
/* spec: bif.index.stream.transient.message.deviation.325 */
long = copies('x', 9000)
call ask 'send' long'/'
if pipe~linein \== long then call fail 37
call ask 'send' long
if pipe~charin(, 100) \== copies('x', 100) then call fail 38
if pipe~charin(, 8900) \== copies('x', 8900) then call fail 39
/* A command runs to its end while another activity waits. */
reading = .reader~new~start('read', pipe, 'LINEIN')
call SysSleep 0.2
call time 'r'
'cmd /c exit 0'
if rc \== 0 | time('e') > 5 | reading~completed then call fail 25
if \reading~halt then call fail 26
if reading~result \== '' then call fail 27
/* Halts that come as a wait starts, goes on or ends lose none of the lines. */
call ask 'count'
counting = .reader~new~start('count', pipe, 200)
do halts = 1 until counting~completed
  counting~halt
  call SysSleep 0.001
end
if counting~result \== 200 then call fail 28
if halts < 10 then call fail 29
/* The end of the input ends the wait. */
call ask 'close'
if pipe~chars \== 0 then call fail 34
if \waited() then call fail 35
if pipe~linein \== '' | pipe~state \== 'NOTREADY' then call fail 36
clock~stop
exit 0

/* Ends the other activity too, which the program would wait for. */
fail:
  clock~stop
  exit arg(1)

/* Sends the server a request. */
ask:
  if pipe~lineout(arg(1)) \== 0 then call fail 30
  clock~ticks = 0
  return

/* Whether the other activity ran while this one waited for the answer. */
waited: return clock~ticks > 2

/* The answer of the method of the stream that is halted while it waits. */
halted:
  reading = .reader~new~start('read', pipe, arg(1))
  call SysSleep 0.2
  if reading~completed then call fail 31
  if \reading~halt then call fail 32
  call time 'r'
  answer = reading~result
  if time('e') > 5 then call fail 33
  return answer

::class reader
::method read
  use arg stream, name
  answer = 'none'
  signal on halt
  answer = stream~send(name)
halt:
  return answer
/* Reads lines, over all halts, until the last is `last`, and answers how many came in order. */
::method count
  use arg stream, last
  call on halt name go_on
  right = 0
  do until line == last | stream~state == 'NOTREADY'
    line = stream~linein
    if line == right + 1 then right += 1
  end
  return right
go_on: return

::class ticker
::attribute ticks unguarded
::method stop unguarded
  expose stopped
  stopped = 1
::method run unguarded
  expose ticks stopped
  ticks = 0
  stopped = 0
  reply
  do until stopped
    call SysSleep 0.05
    ticks += 1
  end
