/* Compound read/modify/write with integer, short text and long text tails.
   Set up the tails before the hot loop so generation is not what we measure. */
iterations = 300000
integer = -17
short = 'a.b'
long = copies('0123456789ABCDEF', 6)
count. = 0
do iterations
  count.integer = count.integer + 1
  count.short = count.short + 2
  count.long = count.long + 3
end
say count.integer count.short count.long
