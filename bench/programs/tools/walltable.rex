/* The table wallclock.sh prints: per program, each arm's median wall time and
   its difference against the first arm. An arm with no times for a program
   shows `-`.

   usage: rexx bench/programs/tools/walltable.rex WALL_TSV ARM... */
numeric digits 30
signal on syntax name failed
args = .syscargs~allItems
if args~items < 2 then call fail 'usage: rexx bench/programs/tools/walltable.rex WALL_TSV ARM...'
arms = args~section(2)
tab = '09'x

rows = .table~new
progs = .array~new
do line over readLines(args[1])
  fields = line~makeArray(tab)
  if fields~items <> 4 then call fail 'not a timing row:' line
  parse var line a (tab) p (tab) . (tab) t
  if \rows~hasIndex(p) then do
    rows[p] = .table~new
    progs~append(p)
  end
  if \rows[p]~hasIndex(a) then rows[p][a] = .array~new
  rows[p][a]~append(seconds(t))
end

head = .array~of('program')
do a over arms; head~append(a 'median'); end
do a over arms~section(2); head~append(a 'd%'); end
say head~makeString('L', tab)
do p over progs
  times = rows[p]
  if \times~hasIndex(arms[1]) then call fail 'no times of' p 'on' arms[1]
  mid = .table~new
  do a over arms
    if times~hasIndex(a) then mid[a] = median(times[a])
  end
  base = mid[arms[1]]
  cells = .array~of(p)
  do a over arms
    if mid~hasIndex(a) then cells~append(fixed(mid[a], 3))
    else cells~append('-')
  end
  do a over arms~section(2)
    if mid~hasIndex(a) then cells~append(signed(100 * (mid[a] - base) / base, 2))
    else cells~append('-')
  end
  say cells~makeString('L', tab)
end
exit 0

failed:
  problem = condition('O')
  if problem~code == '93.900' then message = problem~additional[1]
  else message = problem~message '(line' problem~position')'
  .stderr~say('walltable:' message)
  exit 1

/* bash's `time` carries a rounded-up digit as the next character: "1.:00" is
   2.000. */
::routine seconds
  use strict arg t
  numeric digits 30
  parse var t whole '.' fraction
  if \datatype(whole, 'W') | fraction == '' | pos('.', fraction) > 0 then
    call fail 'not a time:' t
  total = whole
  do i = 1 to length(fraction)
    total += (c2d(substr(fraction, i, 1)) - 48) / 10 ** i
  end
  return total

::routine readLines
  use strict arg path
  stream = .stream~new(path)
  if stream~open('read') \== 'READY:' then call fail 'cannot read' path
  lines = stream~arrayIn
  stream~close
  return lines

::routine median
  use strict arg values
  numeric digits 30
  sorted = values~copy~sortWith(.numericComparator~new)
  n = sorted~items
  if n // 2 = 1 then return sorted[(n + 1) % 2]
  return (sorted[n % 2] + sorted[n % 2 + 1]) / 2

/* `value` with `places` decimals, a tie going to the even digit. */
::routine fixed
  use strict arg value, places
  numeric digits 30
  scaled = value * 10 ** places
  whole = scaled % 1
  rest = abs(scaled - whole)
  if rest > 0.5 | (rest = 0.5 & whole // 2 \= 0) then whole += sign(scaled)
  return format(whole / 10 ** places, , places)

/* `value` with `places` decimals and its sign always written; a negative value
   that rounds to zero keeps its minus. */
::routine signed
  use strict arg value, places
  numeric digits 30
  if value < 0 then return '-' || fixed(-value, places)
  return '+' || fixed(value, places)

::class numericComparator
::method compare
  use strict arg left, right
  numeric digits 30
  return sign(left - right)

/* Ends the program with `message`: a routine's EXIT would end only the
   routine, so the condition carries it to `failed`. */
::routine fail
  use strict arg message
  raise syntax 93.900 array (message)
