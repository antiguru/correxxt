/* Plan or verify six test shards from the archive's authoritative oneline list.
   Costs affect assignment, never selection. Each listed (binary, test) appears
   exactly once; new cases get a small positive default. The nextest lists
   used to verify the actual filters must use the same profile and ignored
   selection as the run. See scripts/plan-nextest-shards.sh. */

signal on syntax name failed
args = .syscargs~allItems
if args~items \= 3 then call fail 'usage: plan_nextest_shards.rex plan|verify COSTS DIRECTORY'
mode = args[1]
costfile = args[2]
dir = args[3]
all = identities(.input~arrayIn)
if all~items < 6 then call fail 'fewer than six selected tests'
select
  when mode == 'plan' then do
    costs = readCosts(costfile)
    ordered = .array~new
    do identity over all~allIndexes
      weight = 20
      if costs~hasIndex(identity) then weight = costs[identity]
      /* Lexical sort by decreasing cost and then by exact identity. */
      ordered~append(right(999999999 - weight, 9, '0') || identity)
    end
    ordered~sort
    shards = .array~new(6)
    loads = .array~new(6)
    do i = 1 to 6
      shards[i] = .array~new
      loads[i] = 0
    end
    do item over ordered
      identity = item~substr(10)
      weight = 20
      if costs~hasIndex(identity) then weight = costs[identity]
      least = 1
      do i = 2 to 6
        if loads[i] < loads[least] then least = i
      end
      shards[least]~append(identity)
      loads[least] += weight
    end
    do i = 1 to 6
      if shards[i]~items = 0 then call fail 'empty shard' i
      call writeLines dir'/'i'.planned', shards[i]
      expression = mask(shards[i])
      /* Linux's per-argument limit is 128 KiB; leave a margin below it. */
      if expression~length > 100000 then call fail 'filter too large for shard' i
      call writeLines dir'/'i'.filter', .array~of(expression)
      say 'Shard' i':' shards[i]~items 'tests,' loads[i] 'weighted ms'
    end
  end
  when mode == 'verify' then do
    seen = .table~new
    do i = 1 to 6
      planned = identities(readLines(dir'/'i'.planned'))
      effective = identities(readLines(dir'/'i'.effective'))
      if planned~items = 0 then call fail 'empty shard' i
      if planned~items \= effective~items then call fail 'wrong effective count for shard' i
      do identity over effective~allIndexes
        if \planned~hasIndex(identity) then call fail 'unexpected effective test for shard' i identity
        if \all~hasIndex(identity) then call fail 'extra test in shard' i identity
        if seen~hasIndex(identity) then call fail 'test in multiple shards' identity
        seen[identity] = i
      end
    end
    if seen~items \= all~items then do
      do identity over all~allIndexes
        if \seen~hasIndex(identity) then call fail 'test absent from every shard' identity
      end
      call fail 'shard counts disagree with full list'
    end
    say 'Verified all' all~items 'selected test identities exactly once'
  end
  otherwise call fail 'unknown planning mode' mode
end
exit 0

failed:
  problem = condition('o')
  if problem~code == 93.900 then .stderr~say('plan_nextest_shards:' problem~additional[1])
  else .stderr~say('plan_nextest_shards:' problem~message '(line' problem~position')')
  exit 1

::routine fail
  use strict arg message
  raise syntax 93.900 array (message)

::routine readLines
  use strict arg path
  stream = .stream~new(path)
  if stream~open('read') \= 'READY:' then call fail 'cannot read' path
  lines = stream~arrayIn
  stream~close
  return lines

::routine writeLines
  use strict arg path, lines
  stream = .stream~new(path)
  if stream~open('write replace') \= 'READY:' then call fail 'cannot write' path
  do line over lines
    if stream~lineOut(line) \= 0 then call fail 'cannot write line to' path
  end
  stream~close

/* Current Rust test identifiers have these alphabets. Refuse any unfamiliar
   name rather than generating a regex or filterset with a different meaning.
   Slashes occur in bin/rexx-bench-suite binary IDs (exact matcher, not regex). */
::routine identityParts
  use strict arg identity
  parse var identity binary ' ' test
  base = 'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_:'
  if binary == '' | test == '' then call fail 'invalid identity' identity
  if verify(binary, base || '-./') \= 0 | verify(test, base) \= 0 then
    call fail 'cannot represent test identity exactly' identity
  return .array~of(binary, test)

::routine identities
  use strict arg lines
  items_by_id = .table~new
  do line over lines
    if line == '' then iterate
    parts = identityParts(line)
    if items_by_id~hasIndex(line) then call fail 'duplicate identity' line
    items_by_id[line] = .true
  end
  return items_by_id

::routine readCosts
  use strict arg path
  items_by_id = .table~new
  do line over readLines(path)
    if line == '' | line~startsWith('#') then iterate
    parse var line weight ' ' identity
    parts = identityParts(identity)
    if \datatype(weight, 'W') then call fail 'cost is not an integer' line
    if weight < 1 | weight > 999999999 then call fail 'cost outside bounds' line
    if items_by_id~hasIndex(identity) then call fail 'duplicate cost row' identity
    items_by_id[identity] = weight
  end
  return items_by_id

::routine mask
  use strict arg cases
  binaries = .table~new
  do identity over cases
    parts = identityParts(identity)
    binary = parts[1]
    test = parts[2]
    if binaries~hasIndex(binary) then binaries[binary] = binaries[binary] || '|' || test
    else binaries[binary] = test
  end
  keys = binaries~allIndexes
  keys~sort
  expression = ''
  do binary over keys
    if expression \== '' then expression ||= ' | '
    expression ||= '(binary_id(=' || binary || ') & test(/^(?:' || binaries[binary] || ')$/))'
  end
  return expression
