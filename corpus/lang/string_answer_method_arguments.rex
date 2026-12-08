/* A method argument whose STRING answer has no string value reads as the
   object's default string value: an argument read as a number then fails the
   method's own check, with the error of that check, and never 98.973. An
   argument read as a string or a tail reads that value and answers. */
o = .sn~new
a = .array~of(1, 2, 3)
l = .list~of(1, 2)
q = .queue~of(1, 2)
call lineout 'lines.txt', 'one'
call lineout 'lines.txt', 'two'
call stream 'lines.txt', 'c', 'close'
s = .stream~new('lines.txt')
d = .datetime~new(1, 0)
t = .timespan~new(1)
call try '.array~new(o)'
call try 'a~at(o)'
call try 'a[o]'
call try 'a~section(o)'
call try 'a~section(1, o)'
call try 'a~dimension(o)'
call try 'a~put(1, o)'
call try 'l~insert(5, o)'
call try 'l~section(o)'
call try 'q~insert(5, o)'
call try 's~linein(o)'
call try 's~linein(1, o)'
call try 's~charin(o)'
call try 's~charin(1, o)'
call try '.datetime~new(o)'
call try 'd~addDays(o)'
call try '.timespan~new(o)'
call try '.timespan~fromHours(o)'
call try 't~addSeconds(o)'
call try '"abc"~left(o)'
call try 'left("abc", o)'
st. = 'dflt'
st.['a SN'] = 'named'
call try 'st.~hasIndex(o)'
call try 'st.[o]'
call try '"abc"~equals(o)'
call try '"a SN"~equals(o)'
call try '"abc"~caselessEquals(o)'
call try '"A sn"~caselessEquals(o)'
s~close
call sysfiledelete 'lines.txt'
x = .commandhandler~register('sn_raise', .raiser~new)
call on error name trapped
address sn_raise 'ANY'
say 'after rc' rc
x = .commandhandler~deregister('sn_raise')
exit
trapped:
  say 'trap' condition('C') '['condition('D')']' rc
  return
try:
  signal on syntax name bad
  interpret 'r =' arg(1)
  say arg(1) '=>' r
  return
bad:
  say arg(1) '=>' condition('O')~code
  return
::class sn
::method string
  return .object~new
::class raiser inherit CommandHandler
::method command
  use arg command, caller
  return caller~raise('ERROR', 5, .sn~new)
