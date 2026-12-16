/* Per-function differences between two callgrind output files.

   usage: rexx bench/programs/tools/cgdiff.rex A B   (recorded with --compress-strings=no)
   prints: self-instruction differences (B - A), then call-count differences,
   one function per line, largest last. */
numeric digits 30
signal on syntax name failed
args = .syscargs~allItems
if args~items <> 2 then call fail 'usage: rexx bench/programs/tools/cgdiff.rex A B'
a = load(args[1])
b = load(args[2])
call show 'self', a[1], b[1]
call show 'calls', a[2], b[2]
exit 0

failed:
  problem = condition('O')
  if problem~code == '93.900' then message = problem~additional[1]
  else message = problem~message '(line' problem~position')'
  .stderr~say('cgdiff:' message)
  exit 1

/* The self costs and the call counts in `path`, each a table by function. */
::routine load
  use strict arg path
  stream = .stream~new(path)
  if stream~open('read') \== 'READY:' then call fail 'cannot read' path
  lines = stream~arrayIn
  stream~close
  fn = ''
  cfn = ''
  cost = .table~new
  calls = .table~new
  skip = .false
  do line over lines
    select
      when line~startsWith('fn=') then fn = strip(substr(line, 4))
      when line~startsWith('cfn=') then cfn = strip(substr(line, 5))
      when line~startsWith('calls=') then do
        call add calls, cfn, substr(word(line, 1), 7)
        skip = .true
      end
      when verify(left(line, 1), '0123456789+-*') = 0 & line \== '' then do
        if words(line) < 2 then iterate
        if skip then do
          skip = .false
          iterate
        end
        call add cost, fn, word(line, words(line))
      end
      otherwise nop
    end
  end
  return .array~of(cost, calls)

::routine add
  use strict arg counts, name, amount
  numeric digits 30
  if \counts~hasIndex(name) then counts[name] = 0
  counts[name] += amount

/* Prints `title`'s nonzero differences, smallest first, ties by name. */
::routine show
  use strict arg title, a, b
  numeric digits 30
  say '#' title
  /* A difference offset by 10**25 and padded to 26 digits sorts as a number
     among the others when the lines are sorted as strings. */
  offset = 10 ** 25
  keys = .array~new
  names = .set~new
  names~putAll(a~allIndexes)
  names~putAll(b~allIndexes)
  do name over names
    difference = count(b, name) - count(a, name)
    if difference = 0 then iterate
    keys~append(right(difference + offset, 26, '0') || '09'x || name)
  end
  keys~sort
  do key over keys
    parse var key padded '09'x name
    difference = padded - offset
    if difference > 0 then difference = '+' || difference
    say difference || '09'x || name
  end

/* `name`'s count in `counts`, 0 where it has none. */
::routine count
  use strict arg counts, name
  if counts~hasIndex(name) then return counts[name]
  return 0

/* Ends the program with `message`: a routine's EXIT would end only the
   routine, so the condition carries it to `failed`. */
::routine fail
  use strict arg message
  raise syntax 93.900 array (message)
