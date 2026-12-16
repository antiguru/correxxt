/* The table callgrind.sh prints: per program, each binary's median
   whole-process count and its delta against the first binary, the same less
   libc.so.6 and ld-linux, and each binary's spread across rounds.

   usage: rexx bench/programs/tools/cgtable.rex SUMMARY_TSV BUDGET NAME...
   BUDGET is a percent, or empty for none. Flags on stderr, and exits 1, where
   a spread exceeds 0.01% (SPREAD) or a whole-process delta exceeds BUDGET
   (OVER). It fails closed: it exits 0 only after judging at least one
   program. */
numeric digits 30
signal on syntax name failed
args = .syscargs~allItems
if args~items < 3 then call fail 'usage: rexx bench/programs/tools/cgtable.rex SUMMARY_TSV BUDGET NAME...'
budget = args[2]
if budget \== '' & \datatype(budget, 'N') then call fail 'BUDGET is not a number:' budget
names = args~section(3)
/* The budget as Python's `float` prints it, as the table always has. */
if budget \== '' then do
  shown = format(budget)
  if pos('.', shown) > 0 then shown = strip(strip(shown, 'T', '0'), 'T', '.')
  if pos('.', shown) = 0 then shown ||= '.0'
end
tab = '09'x

whole = .table~new
less = .table~new
progs = .array~new
do line over readLines(args[1])
  fields = line~makeArray(tab)
  if fields~items <> 8 then call fail 'not a summary row:' line
  parse var line b (tab) p (tab) . (tab) summ (tab) . (tab) . (tab) ex (tab) .
  key = b || tab || p
  if \whole~hasIndex(key) then do
    whole[key] = .array~new
    less[key] = .array~new
  end
  if progs~index(p) == .nil then progs~append(p)
  whole[key]~append(summ)
  less[key]~append(ex)
end

head = .array~of('program')~~appendAll(names)
do b over names~section(2); head~append(b 'd%'); end
do b over names; head~append(b '-libc'); end
do b over names~section(2); head~append(b '-libc d%'); end
do b over names; head~append(b 'spread%'); end
say head~makeString('L', tab)

flagged = .false
judged = 0
do p over progs
  cells = .array~of(p)
  wholeDeltas = .table~new
  do counts over .array~of(whole, less)
    mid = .table~new
    do b over names
      mid[b] = median(rounds(counts, b, p))
    end
    base = mid[names[1]]
    deltas = .table~new
    do b over names~section(2)
      deltas[b] = 100 * (mid[b] - base) / base
    end
    if counts == whole then wholeDeltas = deltas
    do b over names
      cells~append(fixed(mid[b], 0))
    end
    do b over names~section(2)
      cells~append(signed(deltas[b], 4))
    end
  end
  spread = .table~new
  do b over names
    counts = rounds(whole, b, p)
    spread[b] = 100 * (maxOf(counts) - minOf(counts)) / median(counts)
    cells~append(fixed(spread[b], 4))
  end
  say cells~makeString('L', tab)
  do b over names
    if spread[b] > 0.01 then do
      .stderr~say('SPREAD' p b fixed(spread[b], 4)'%')
      flagged = .true
    end
  end
  do b over names~section(2)
    if budget \== '' then if wholeDeltas[b] > budget then do
      .stderr~say('OVER' p b signed(wholeDeltas[b], 4)'% >' shown'%')
      flagged = .true
    end
  end
  judged += 1
end
if judged = 0 then call fail 'no program to judge'
if flagged then exit 1
exit 0

failed:
  problem = condition('O')
  if problem~code == '93.900' then message = problem~additional[1]
  else message = problem~message '(line' problem~position')'
  .stderr~say('cgtable:' message)
  exit 1

::routine readLines
  use strict arg path
  stream = .stream~new(path)
  if stream~open('read') \== 'READY:' then call fail 'cannot read' path
  lines = stream~arrayIn
  stream~close
  return lines

/* `b`'s counts for program `p`, one per round. */
::routine rounds
  use strict arg counts, b, p
  key = b || '09'x || p
  if \counts~hasIndex(key) then call fail 'no rounds of' p 'on' b
  return counts[key]

::routine median
  use strict arg values
  numeric digits 30
  sorted = values~copy~sortWith(.numericComparator~new)
  n = sorted~items
  if n // 2 = 1 then return sorted[(n + 1) % 2]
  return (sorted[n % 2] + sorted[n % 2 + 1]) / 2

::routine maxOf
  use strict arg values
  numeric digits 30
  most = values[1]
  do value over values
    most = max(most, value)
  end
  return most

::routine minOf
  use strict arg values
  numeric digits 30
  least = values[1]
  do value over values
    least = min(least, value)
  end
  return least

/* `value` with `places` decimals, an exact decimal tie going to the even
   digit. For a median of two counts at no decimals that is what Python's
   formatting gave; at more decimals Python rounded the nearest binary double,
   so an exact decimal tie can come out one unit apart, either way. */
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
