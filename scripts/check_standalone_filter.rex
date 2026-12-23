/* Check that every name in the `standalone` nextest filter exists in a test list.

   The `standalone` profile keeps the tests that need `third_party/` out of its run with a
   `default-filter` (`.config/nextest.toml`). A test that is renamed or removed would silently
   leave that filter and, with it, the upstream set, so this check resolves each entry against the
   list of the built test archive:

       cargo nextest list --archive-file ARCHIVE --run-ignored all --message-format oneline \
           --color never | rexx check_standalone_filter.rex CONFIG

   `--run-ignored all` keeps the ignored tests in the list, and `--color never` keeps colour codes
   out of it under CARGO_TERM_COLOR=always.

   A filter entry is `binary_id(=B)` (a whole binary), `(binary_id(=B) & test(=T))` (one test of a
   binary) or `test(=T)` (one test compiled into several binaries). The list must come from a
   profile without a default filter, as `default` and `ci` are. Each of its lines is a binary id
   and a test name, separated by one space. A binary with no tests has no line, so an entry naming
   a whole binary without tests is reported as missing.

   The comment block right above `[profile.standalone]` gives each binary of the filter its tier,
   one line per binary and tier: `# BINARY: TIER: what it needs (N tests)`. The counts of a
   binary's lines must add up to its entries that name a test of it, or, where the filter takes
   the whole binary, to its tests in the list; so that the comments cannot drift from the
   filter, every binary the filter names needs such a line, every such line a count, and every
   binary such a line names an entry. A line is a tier line where the words before its first
   `: ` are a binary of the filter or of the list; any other (`every binary:`, `source:`) is
   prose and is not checked.

   The check gates CI, so it fails closed: it answers 0 only once it has checked a nonzero count
   of entries and found each of them. */
signal on syntax name failed
profile = 'standalone'

args = .syscargs~allItems
if args~items \= 1 then do
  .stderr~say('usage: check_standalone_filter.rex NEXTEST_TOML < list.txt')
  exit 2
end
found = entries(defaultFilter(args[1], profile))
listed = suites(.input)
missing = unresolved(found, listed)
if missing~items > 0 then do
  .stderr~say('The' profile 'filter names tests that are not in the list:')
  do entry over missing
    binary = entry[1]
    test = entry[2]
    if binary == .nil then binary = '(any)'
    if test == .nil then test = '(whole binary)'
    .stderr~say('  binary' binary', test' test)
  end
  exit 1
end
if found~items = 0 then call fail 'the' profile 'filter has no entry to check'
wrong = miscounted(tiers(args[1], profile, binaries(found, listed)), found, listed)
if wrong~items > 0 then do
  .stderr~say('The tier comments of the' profile 'filter do not match it:')
  do line over wrong
    .stderr~say('  'line)
  end
  exit 1
end
say 'All' found~items 'entries of the' profile 'filter name a test of the list'
exit 0

failed:
  problem = condition('o')
  if problem~code == 93.900 then .stderr~say('check_standalone_filter:' problem~additional[1])
  else .stderr~say('check_standalone_filter:' problem~message '(line' problem~position')')
  exit 1

::routine fail
  use strict arg message
  raise syntax 93.900 array (message)

/* The `default-filter` of `[profile.NAME]` in the TOML file `path`, which must be written as a
   multi-line literal string ('''...'''), the only spelling a three-line filter can have without
   escapes. Any other spelling, a second such key or a second such table is refused, so that the
   check never runs against less than the filter. Every key's multi-line string is skipped whole,
   so that a line inside one is never read as a key or a table. Multi-line arrays are not
   tracked: a line of one that starts with `[` reads as a table, which can only end the table
   early and so fail closed. */
::routine defaultFilter
  use strict arg path, name
  stream = .stream~new(path)
  if stream~open('read') \= 'READY:' then call fail 'cannot read' path
  lines = stream~arrayIn
  stream~close
  header = '[profile.'name']'
  inTable = .false
  seen = .false
  filter = .nil
  i = 1
  do while i <= lines~items
    line = lines[i]~strip
    i += 1
    if line == '' | line~startsWith('#') then iterate
    if line~startsWith('[') then do
      inTable = line == header
      if inTable then do
        if seen then call fail header 'appears twice in' path
        seen = .true
      end
      iterate
    end
    parse var line key '=' value
    key = key~strip
    value = value~strip
    delimiter = ''
    if value~startsWith("'''") | value~startsWith('"""') then delimiter = value~left(3)
    if inTable & key == 'default-filter' then do
      if filter \== .nil then call fail 'default-filter appears twice in' header 'in' path
      if delimiter \== "'''" then
        call fail 'the default-filter in' path 'is not a multi-line literal string'
    end
    if delimiter == '' then iterate
    /* The string runs from after the opening delimiter to the next delimiter, a newline right
       after the opening one not being part of it. */
    rest = value~substr(4)
    text = ''
    started = rest \== ''
    do forever
      at = rest~pos(delimiter)
      if at > 0 then leave
      if started then text ||= rest || '0a'x
      started = .true
      if i > lines~items then call fail 'a multi-line string in' path 'is not closed'
      rest = lines[i]
      i += 1
    end
    text ||= rest~left(at - 1)
    if inTable & key == 'default-filter' then do
      if rest~substr(at + 3)~strip \== '' then
        call fail 'text after the default-filter string in' path
      /* TOML allows no control character but tab and newline in a literal string. */
      if verify(text, xrange('00'x, '08'x) || xrange('0b'x, '1f'x) || '7f'x, 'M') > 0 then
        call fail 'the default-filter string in' path 'holds a control character'
      filter = text
    end
  end
  if \seen then call fail path 'has no' header 'table'
  if filter == .nil then call fail 'the' header 'table in' path 'has no default-filter'
  return filter

/* The filter's entries, each an array of its binary id and its test name, either .nil.
   A line that is not one of the three entry shapes is refused. */
::routine entries
  use strict arg expression
  lines = .array~new
  do line over expression~makeArray('0a'x)
    if line~strip \== '' then lines~append(line)
  end
  if lines~items < 3 then call shape
  if lines[1]~strip \== 'not (' | lines[lines~items]~strip \== ')' then call shape
  found = .array~new
  do k = 2 to lines~items - 1
    entry = entry(lines[k])
    if entry == .nil then call fail 'not an entry of the filter:' lines[k]~strip
    found~append(entry)
  end
  return found

::routine shape
  call fail 'the filter must be `not (` entries `)`, one entry per line'

/* The binary id and test name of the entry `line`, either .nil, or .nil for a line that is not
   an entry: blanks, an optional `|`, an optional `(`, an optional `binary_id(=B)`, an optional
   `&`, an optional `test(=T)` and an optional `)`, with at least one of the two terms. */
::routine entry
  use strict arg line
  at = 1
  at = skip(line, at)
  if has(line, at, '|') then at = skip(line, at + 1)
  if has(line, at, '(') then at = skip(line, at + 1)
  binary = term(line, at, 'binary_id')
  if binary \== .nil then at = skip(line, binary[2])
  if has(line, at, '&') then at = skip(line, at + 1)
  test = term(line, at, 'test')
  if test \== .nil then at = skip(line, test[2])
  if has(line, at, ')') then at = skip(line, at + 1)
  if at <= line~length then return .nil
  if binary == .nil & test == .nil then return .nil
  if binary \== .nil then binary = binary[1]
  if test \== .nil then test = test[1]
  return .array~of(binary, test)

/* Whether `text` stands at `at` in `line`. */
::routine has
  use strict arg line, at, text
  return line~substr(at, text~length) == text

/* The position after the blanks of `line` from `at` on. */
::routine skip
  use strict arg line, at
  do while at <= line~length
    if verify(line~subchar(at), '20090a0b0c0d'x) \= 0 then leave
    at += 1
  end
  return at

/* `NAME(=VALUE)` at `at` in `line`, VALUE neither empty nor holding `(`, `)`, `&` or `|`: an
   array of VALUE and the position after the term, or .nil. */
::routine term
  use strict arg line, at, name
  opening = name'(='
  if \has(line, at, opening) then return .nil
  start = at + opening~length
  close = verify(line, '()&|', 'M', start)
  if close = 0 | close = start then return .nil
  if line~subchar(close) \== ')' then return .nil
  return .array~of(line~substr(start, close - start), close + 1)

/* The test list on `input`: a table of binary id to a set of its test names. */
::routine suites
  use strict arg input
  listed = .table~new
  do line over input~arrayIn
    if line == '' then iterate
    /* CARGO_TERM_COLOR=always colours a oneline list unless it is made with
       --color never, and a coloured name matches no entry. */
    if pos('1b'x, line) > 0 then
      call fail 'the test list has terminal colour codes; list it with --color never'
    parse var line binary ' ' test
    if binary == '' | test == '' then call fail 'not a line of a oneline test list:' line
    if \listed~hasIndex(binary) then listed[binary] = .set~new
    listed[binary]~put(test)
  end
  return listed

/* The entries that name no binary or test of `listed`. */
::routine unresolved
  use strict arg found, listed
  missing = .array~new
  do entry over found
    binary = entry[1]
    test = entry[2]
    select
      when binary == .nil then do
        ok = .false
        do tests over listed~allItems
          if tests~hasIndex(test) then ok = .true
        end
      end
      when \listed~hasIndex(binary) then ok = .false
      otherwise ok = test == .nil | listed[binary]~hasIndex(test)
    end
    if \ok then missing~append(entry)
  end
  return missing

/* The binary ids the filter's entries `found` or the list `listed` name, as a set. */
::routine binaries
  use strict arg found, listed
  named = .set~new
  do entry over found
    if entry[1] \== .nil then named~put(entry[1])
  end
  do binary over listed~allIndexes
    named~put(binary)
  end
  return named

/* The tier lines of the comment block right above `[profile.NAME]` in the TOML file `path`,
   those whose words before the first `: ` are one of the binary ids `named`: a table of binary
   id to the sum of the counts its lines state. A tier line that states no count is refused. */
::routine tiers
  use strict arg path, name, named
  stream = .stream~new(path)
  if stream~open('read') \= 'READY:' then call fail 'cannot read' path
  lines = stream~arrayIn
  stream~close
  header = '[profile.'name']'
  at = 0
  do i = 1 to lines~items
    if lines[i]~strip == header then do
      at = i
      leave
    end
  end
  if at = 0 then call fail path 'has no' header 'table'
  first = at
  do while first > 1
    if \lines[first - 1]~strip~startsWith('#') then leave
    first -= 1
  end
  stated = .table~new
  do i = first to at - 1
    parse value lines[i]~strip~substr(2)~strip with binary ': ' rest
    if rest == '' | \named~hasIndex(binary) then iterate
    count = counts(rest)
    if count == .nil then call fail 'the tier line of' binary 'states no count:' lines[i]~strip
    if \stated~hasIndex(binary) then stated[binary] = 0
    stated[binary] += count
  end
  return stated

/* The sum of the `(N test)` and `(N tests)` counts in `text`, or .nil where it holds none. */
::routine counts
  use strict arg text
  sum = .nil
  at = 1
  do forever
    at = text~pos('(', at)
    if at = 0 then leave
    parse value text~substr(at + 1) with number ' ' word ')'
    at += 1
    if \datatype(number, 'W') | (word \== 'test' & word \== 'tests') then iterate
    if sum == .nil then sum = 0
    sum += number
  end
  return sum

/* What the tier counts `stated` get wrong against the filter's entries `found` and the test
   list `listed`: one line for each binary whose count differs, whose entry has no tier line, or
   whose tier line names no entry. */
::routine miscounted
  use strict arg stated, found, listed
  actual = .table~new
  do entry over found
    binary = entry[1]
    test = entry[2]
    if binary == .nil then iterate
    if \actual~hasIndex(binary) then actual[binary] = 0
    if test \== .nil then actual[binary] += 1
    else if listed~hasIndex(binary) then actual[binary] += listed[binary]~items
  end
  wrong = .array~new
  do binary over actual~allIndexes~sort
    if \stated~hasIndex(binary) then wrong~append('binary' binary': no tier line')
    else if stated[binary] \= actual[binary] then
      wrong~append('binary' binary': the tier lines count' stated[binary]', the filter holds' actual[binary])
  end
  do binary over stated~allIndexes~sort
    if \actual~hasIndex(binary) then wrong~append('binary' binary': a tier line, but no entry names it')
  end
  return wrong
