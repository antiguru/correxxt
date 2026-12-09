/* A method argument whose STRING answer has no string value reads as the
   object's default string value: an argument read as a number then fails the
   method's own check, with the error of that check, and never 98.973. An
   argument read as a string or a tail reads that value and answers. The spec
   pages pin the other calls; these are the ones they leave out. */
o = .sn~new
a = .array~of(1, 2, 3)
t = .timespan~new(1)
call try 'a~section(1, o)'
call try 'a~put(1, o)'
call try '.timespan~fromHours(o)'
call try 't~addSeconds(o)'
call try '"abc"~left(o)'
st. = 'dflt'
st.['a SN'] = 'named'
call try 'st.~hasIndex(o)'
call try 'st.[o]'
exit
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
