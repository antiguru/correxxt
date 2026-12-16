/* Check that every name in the `standalone` nextest filter exists in a test list.

   The `standalone` profile keeps the tests that need `third_party/` out of its run with a
   `default-filter` (`.config/nextest.toml`). A test that is renamed or removed would silently
   leave that filter and, with it, the upstream set, so this check resolves each entry against the
   list of the built test archive:

       cargo nextest list --archive-file ARCHIVE --message-format oneline |
           rexx check_standalone_filter.rex CONFIG

   A filter entry is `binary_id(=B)` (a whole binary), `(binary_id(=B) & test(=T))` (one test of a
   binary) or `test(=T)` (one test compiled into several binaries). The list must come from a
   profile without a default filter, as `default` and `ci` are. Each of its lines is a binary id
   and a test name, separated by one space.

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
missing = unresolved(found, suites(.input))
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

/* The `default-filter` of `[profile.NAME]` in the TOML file `path`, written as a multi-line
   literal string ('''...''') or a one-line literal string ('...'). Any other spelling is
   refused, so that the check never runs against less than the filter. */
::routine defaultFilter
  use strict arg path, name
  stream = .stream~new(path)
  if stream~open('read') \= 'READY:' then call fail 'cannot read' path
  lines = stream~arrayIn
  stream~close
  header = '[profile.'name']'
  i = 1
  do while i <= lines~items
    if lines[i]~strip == header then leave
    i += 1
  end
  if i > lines~items then call fail path 'has no' header 'table'
  do i = i + 1 to lines~items
    line = lines[i]~strip
    if line~startsWith('[') then leave
    if \line~startsWith('default-filter') then iterate
    parse var line key '=' value
    if key~strip \== 'default-filter' then iterate
    value = value~strip
    if value~startsWith("'''") then do
      value = value~substr(4)
      /* A newline right after the opening delimiter is not part of the string. */
      text = ''
      started = value \== ''
      do forever
        at = value~pos("'''")
        if at > 0 then do
          if value~substr(at + 3)~strip \== '' then
            call fail 'text after the default-filter string in' path
          return text || value~left(at - 1)
        end
        if started then text ||= value || '0a'x
        started = .true
        i += 1
        if i > lines~items then call fail 'the default-filter string in' path 'is not closed'
        value = lines[i]
      end
    end
    if value~startsWith("'") then do
      parse var value "'" text "'" rest
      if rest~strip \== '' | value~countStr("'") \= 2 then
        call fail 'the default-filter string in' path 'is not one literal string'
      return text
    end
    call fail 'the default-filter in' path 'is not a literal string'
  end
  call fail 'the' header 'table in' path 'has no default-filter'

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
