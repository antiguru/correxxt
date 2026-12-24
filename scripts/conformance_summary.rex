/* Render tracked inventories and optional gate observations as Markdown. */
numeric digits 18
signal on syntax name failed
parse source . . script
root = .file~new(script)~parentFile~parent

options = .table~new
args = .syscargs~allItems
do i = 1 to args~items
  parse value args[i] with option '=' attached
  if option == '--help' | option == '-h' then do
    say 'Usage: rexx conformance_summary.rex [--corpus-log FILE] [--suite-report FILE] [--run-commit SHA]'
    exit 0
  end
  if wordpos(option, '--corpus-log --suite-report --run-commit') = 0 then
    call fail 'unknown option:' option, 2
  if pos('=', args[i]) = 0 then do
    i += 1
    if i > args~items then call fail 'missing value for' option, 2
    attached = args[i]
    if attached~startsWith('--') then call fail 'missing value for' option, 2
  end
  if attached == '' then call fail 'missing value for' option, 2
  options[option] = attached
end

/* Keep report paths relative to the caller, even when Git runs in the checkout. */
do option over .array~of('--corpus-log', '--suite-report')
  if options~hasIndex(option) then
    options[option] = .file~new(options[option])~absolutePath
end
if directory(root) == '' then call fail 'cannot enter the checkout:' root
commit = gitId('rev-parse HEAD')
oracle = gitId('rev-parse' commit':third_party/ooRexx')
if (options~hasIndex('--corpus-log') | options~hasIndex('--suite-report')) & ,
    \options~hasIndex('--run-commit') then
  call fail 'observations require --run-commit' commit
if options~hasIndex('--run-commit') & options['--run-commit'] \== commit then
  call fail '--run-commit does not match the inventory commit' commit

revisions = .array~new
do line over inventory(commit, 'suite-revision.txt')
  if \blank(line) then revisions~append(strip(line))
end
if revisions~items <> 1 then call fail 'suite-revision.txt does not contain an SVN revision'
revision = revisions[1]
if \decimal(revision) then call fail 'suite-revision.txt does not contain an SVN revision'
included = .table~new
do line over inventoryLines(inventory(commit, 'differential.txt'))
  included[line] = .true
end
programs = included~items
unfiled = .array~new
do line over inventoryLines(inventory(commit, 'unfiled.txt'))
  if pos('09'x, line) = 0 then call fail 'unfiled.txt has a malformed row:' line
  parse var line path '09'x reason
  unfiled~append(.array~of(path, reason))
end
builtins = .table~new
do fields over records(inventory(commit, 'builtin-status.txt'), 2, 'builtin-status.txt')
  status = fields[2]
  if \builtins~hasIndex(status) then builtins[status] = .array~new
  builtins[status]~append(fields[1])
end
deviations = .table~new
do fields over records(inventory(commit, 'deviations.tsv'), 4, 'deviations.tsv')
  status = fields[2]
  if status \== 'active' & status \== 'untestable' & status \== 'withdrawn' then
    call fail 'deviations.tsv has an unknown status:' status
  /* An untestable Deviation is an active one that nothing here can check. */
  if status == 'untestable' then call increment deviations, 'active'
  call increment deviations, status
end
concurrent = concurrentTests(commit)
counts = .table~new
reasons = .table~new
tab = '09'x
do name over .array~of('suite-licences.txt', 'suite-not-run.txt')
  lines = inventory(commit, name)
  call checkRevision lines, revision, name
  do fields over records(lines, 4, name)
    area = suiteArea(fields[1], fields[2], concurrent)
    category = fields[3]
    select
      when category == 'NotRun' then kind = 'Not run'
      /* An Excluded row covers a whole group, its test field `*`. */
      when category == 'Excluded' then kind = 'Excluded group'
      when category == 'Unspecified' then kind = 'Assertion allowance'
      otherwise kind = 'Test licence'
    end
    if \counts~hasIndex(area) then counts[area] = .table~new
    call increment counts[area], kind
    call increment reasons, area || tab || category || tab || fields[4]
  end
end

/* Validate observations before writing any part of the summary. */
corpus = .nil
if options~hasIndex('--corpus-log') then corpus = corpusResults(readLines(options['--corpus-log']), programs)
suite = .nil
if options~hasIndex('--suite-report') then suite = suiteResults(readLines(options['--suite-report']), revision, concurrent, groupInventory(commit))

say '# Correxxt conformance'
say
say '- Correxxt inventory commit ' || code(commit)
say '- ooRexx pin ' || code(oracle) || ' from ' || code('third_party/ooRexx')
say '- ooTest pin r' || revision
say
say '## Tracked inventories'
say
say 'These counts describe recorded coverage and exclusions.'
say
say '-' programs 'programs are listed in ' || code('differential.txt') || '.'
say '-' unfiled~items 'programs are outside the differential in ' || code('unfiled.txt') || '.'
untestable = ''
if tally(deviations, 'untestable') > 0 then
  untestable = ' (' || tally(deviations, 'untestable') 'of them untestable)'
say '- ' || code('deviations.tsv') || ' lists' tally(deviations, 'active') ,
    'active' || untestable 'and' tally(deviations, 'withdrawn') 'withdrawn Deviations.'
say
call tableHeader .array~of('Recorded built-in probe status', 'Names', 'Detail')
do status over builtins~allIndexes~sort
  detail = ''
  if status \== 'implemented' then detail = builtins[status]~makeString('L', ', ')
  call tableRow .array~of(status, builtins[status]~items, detail)
end
say
say 'The suite inventory groups ooTest paths by area. Test licences describe why a test'
say 'is outside the required pass set. Assertion allowances leave the test in that set.'
say code('suite-not-run.txt') 'records framework exclusions on the gate host, and the groups'
say 'the gate excludes on correxxt, each with its reason.'
say
call tableHeader .array~of('ooTest area', 'Test licences', 'Assertion allowances', 'Framework exclusions', ,
  'Excluded groups')
do area over counts~allIndexes~sort
  row = counts[area]
  call tableRow .array~of(area, tally(row, 'Test licence'), tally(row, 'Assertion allowance'), tally(row, 'Not run'), ,
    tally(row, 'Excluded group'))
end
say
say '## Observed results'
say
say '### Differential corpus'
say
if corpus == .nil then say 'No strict corpus log supplied.'
else do
  say 'Strict differential reports cover' corpus[1] 'of' corpus[2] 'shards.'
  say 'Counts describe those shards only. Programs that did not finish are among the non-matches.'
  say
  call tableHeader .array~of('Program comparisons reported', 'Matching', 'Did not match')
  call tableRow .array~of(corpus[3], corpus[4], corpus[3] - corpus[4])
end
say
say '### ooTest suite'
say
if suite == .nil then say 'No ooTest per-test report supplied.'
else call printSuite suite, revision
say
say '## Recorded exclusions and allowances'
say
say '### ooTest'
say
call tableHeader .array~of('Area', 'Category', 'Reason', 'Rows')
do key over reasons~allIndexes~sort
  row = key~makeArray(tab)
  row~append(reasons[key])
  call tableRow row
end
say
say '### Corpus programs outside the differential'
say
call tableHeader .array~of('Program', 'Reason')
do row over unfiled
  call tableRow row
end
exit 0

failed:
  problem = condition('O')
  if problem~code \== '93.900' then raise propagate
  details = problem~additional
  if details~items <> 3 | details[1] \== 'conformance summary' then raise propagate
  .stderr~say(details[1] || ':' details[2])
  exit details[3]

::routine fail
  use strict arg message, status = 1
  raise syntax 93.900 array ('conformance summary', message, status)

::routine git
  use strict arg command
  output = .array~new
  errors = .array~new
  address path 'git' command with output using (output) error using (errors)
  if rc <> 0 then call fail 'git' command 'failed:' errors~makeString('L', ' ')
  return output

::routine inventory
  use strict arg commit, name
  return git('show' commit':corpus/'name)

/* Older inventory commits did not have a census. Distinguish an absent path
   from a failed Git read, and never certify completeness without it. */
::routine groupInventory
  use strict arg commit
  if git('ls-tree --name-only' commit '-- corpus/suite-groups.txt')~items = 0 then return .nil
  return inventory(commit, 'suite-groups.txt')

::routine gitId
  use strict arg command
  lines = git(command)
  if lines~items <> 1 then call fail 'git' command 'did not return one object ID'
  id = lines[1]
  if (length(id) <> 40 & length(id) <> 64) | verify(id, '0123456789abcdef') <> 0 then
    call fail 'git' command 'did not return a full object ID'
  return id

::routine readLines
  use strict arg path
  file = .stream~new(path)
  signal on notready name cannotRead
  if file~open('read') \== 'READY:' then signal cannotRead
  lines = .array~new
  do while file~lines('N') > 0
    line = file~lineIn
    if right(line, 1) == '0d'x then line = left(line, length(line) - 1)
    lines~append(line)
  end
  file~close
  return lines
cannotRead:
  call fail 'cannot read' path

::routine blank
  use strict arg value
  return strip(translate(value, ' ', '09'x)) == ''

::routine decimal
  use strict arg value
  return value \== '' & verify(value, '0123456789') = 0

::routine dataLines
  use strict arg lines
  data = .array~new
  do line over lines
    if \line~startsWith('#') & \blank(line) then data~append(line)
  end
  return data

::routine inventoryLines
  use strict arg lines
  data = .array~new
  do line over lines
    line = trimInventoryLine(line)
    if line \== '' & \line~startsWith('#') then data~append(line)
  end
  return data

::routine trimInventoryLine
  use strict arg line
  ascii = '090a0b0c0d20'x
  /* The corpus readers use Rust's str::trim on UTF-8 input. */
  unicode = 'c285 c2a0 e19a80 e28080 e28081 e28082 e28083 e28084 e28085 e28086' ,
            'e28087 e28088 e28089 e2808a e280a8 e280a9 e280af e2819f e38080'
  do forever
    before = line
    first = verify(line, ascii)
    if first = 0 then return ''
    last = length(line) - verify(reverse(line), ascii) + 1
    line = substr(line, first, last - first + 1)
    do marker over unicode~makeArray(' ')
      char = x2c(marker)
      if line~startsWith(char) then line = substr(line, length(char) + 1)
      if line~endsWith(char) then line = left(line, length(line) - length(char))
    end
    if line == before then return line
  end

::routine records
  use strict arg lines, width, source
  rows = .array~new
  do line over dataLines(lines)
    fields = line~makeArray('09'x)
    if fields~items <> width then call fail source 'has a malformed row:' line
    do field over fields
      if blank(field) then call fail source 'has a malformed row:' line
    end
    rows~append(fields)
  end
  return rows

::routine metadata
  use strict arg lines, prefix, source
  found = 0
  do line over lines
    if \line~startsWith(prefix) then iterate
    found += 1
    value = substr(line, length(prefix) + 1)
  end
  if found <> 1 then call fail source 'must contain one' strip(prefix) 'line'
  if value == '' then call fail source 'has empty metadata for' strip(prefix)
  return value

::routine checkRevision
  use strict arg lines, revision, source
  if metadata(lines, '# ootest revision ', source) \== revision then
    call fail source 'does not match the ooTest pin r' || revision

::routine increment
  use strict arg counts, key
  counts[key] = tally(counts, key) + 1

::routine tally
  use strict arg counts, key
  if counts~hasIndex(key) then return counts[key]
  return 0

/* The tests the concurrency fixture lists, keyed by upper-case group, a tab and upper-case test. */
::routine concurrentTests
  use strict arg commit
  tests = .table~new
  path = 'src/correxxt/tests/concurrency_tests/derived-list.txt'
  do line over git('show' commit':'path)
    if blank(line) then iterate
    parse upper var line group test reason
    if group~right(10) \== '.TESTGROUP' | test == '' | blank(reason) then
      call fail 'derived-list.txt has a malformed row:' line
    tests[group~left(group~length - 10) || '09'x || test] = .true
  end
  return tests

/* An area is a test's own when the concurrency list names it, otherwise its group's: the
   directory under the ooTest root, one level deeper below base/ and extensions/. A group
   excluded whole has the test field `*` and takes its group's area. */
::routine suiteArea
  use strict arg group, test, concurrent
  group = translate(group)
  if concurrent~hasIndex(group || '09'x || translate(test)) then return 'Concurrency'
  select
    when wordpos(group, 'BASE/BIF/CHARIN BASE/BIF/CHAROUT BASE/BIF/CHARS BASE/BIF/LINEIN BASE/BIF/LINEOUT BASE/BIF/LINES BASE/BIF/STREAM BASE/CLASS/STREAM') > 0 then return 'Streams'
    when group~startsWith('API/') then return 'Native API'
    when group~startsWith('BASE/BIF/') then return 'Built-in functions'
    when group~startsWith('BASE/CLASS/') then return 'Classes'
    when group~startsWith('BASE/DIRECTIVES/') then return 'Directives'
    when group~startsWith('BASE/EXPRESSIONS/') then return 'Expressions'
    when group~startsWith('BASE/KEYWORD/') then return 'Keywords'
    when group~startsWith('BASE/REXXUTIL/') then return 'RexxUtil'
    when wordpos(word(translate(group, ' ', '/'), 1)'/'word(translate(group, ' ', '/'), 2), 'BASE/RUNTIME.OBJECTS BASE/SECURITY.MANAGER BASE/SOURCE.FILE BASE/SPECIAL.VARIABLES') > 0 then return 'Runtime and source'
    when group~startsWith('EXTENSIONS/PLATFORM/') then return 'Platform extensions'
    when group~startsWith('EXTENSIONS/RXSOCK/') then return 'RxSock'
    when group~startsWith('EXTENSIONS/SOCKETS/') then return 'ooSockets'
    when group~startsWith('EXTENSIONS/') then return 'Other extensions'
    when group~startsWith('SAMPLES/') then return 'Samples'
    when group~startsWith('UTILITIES/') then return 'Utilities'
    when group~startsWith('REGRESSIONS/') then return 'Regressions'
    when group~startsWith('DOC/') then return 'Documentation examples'
    otherwise return 'Other'
  end

::routine corpusResults
  use strict arg lines, programs
  prefix = 'correxxt differential corpus report -- corpus/differential.txt -- shard '
  strict = 'mode: STRICT (the gate) -- REXX_CORPUS_GATE is set'
  report = '*** REPORT MODE -- NOT THE GATE. Set REXX_CORPUS_GATE=1 to run this as the gate. ***'
  seen = .table~new
  matched = 0
  total = 0
  width = 0
  do i = 1 to lines~items
    if \lines[i]~startsWith(prefix) then iterate
    if lines[i + 1] == report then iterate
    if lines[i + 1] \== strict | i + 2 > lines~items then
      call fail 'corpus log has an incomplete shard report at line' i
    parse value substr(lines[i], length(prefix) + 1) with shard ' of ' count
    parse value lines[i + 2] with matches ' of ' size ' matching' trailing
    if trailing \== '' | right(lines[i + 2], 9) \== ' matching' | ,
        \decimal(shard) | \decimal(count) | \decimal(matches) | \decimal(size) then
      call fail 'corpus log has a malformed shard report at line' i
    shard = shard + 0
    count = count + 0
    if seen~items = 0 then width = count
    if width < 1 | count <> width | shard >= width | seen~hasIndex(shard) then
      call fail 'corpus log has repeated or inconsistent shard indices'
    expected = 0
    if shard < programs then expected = 1 + (programs - shard - 1) % width
    if size <> expected | matches > size then
      call fail 'corpus shard' shard 'does not match the tracked inventory size'
    seen[shard] = .true
    matched += matches
    total += size
  end
  if seen~items = 0 then call fail 'corpus log has no strict differential report'
  return .array~of(seen~items, width, total, matched)

::routine suiteResults
  use strict arg lines, revision, concurrent, manifest
  source = 'ooTest tests.tsv'
  tab = '09'x
  call checkRevision lines, revision, source
  selected = metadata(lines, '# groups ', source)
  raw = lines
  lines = dataLines(lines)
  if lines~items = 0 then call fail source 'has no per-test header'
  if lines[1] \== .array~of('group', 'test', 'row', 'oracle', 'crate')~makeString('L', tab) then
    call fail source 'has no per-test header'
  lines~delete(1)
  counts = .table~new
  seen = .table~new
  /* The first four are the started outcomes; an excluded test was not run, for its reason. */
  valid = 'passed|failed|blocked|started|blocked at load|not started|excluded'~makeArray('|')
  engines = .array~of('ooRexx', 'correxxt')
  do fields over records(lines, 5, source)
    identity = fields[1] || tab || fields[2]
    if seen~hasIndex(identity) then call fail source 'repeats' fields[1] fields[2]
    seen[identity] = .true
    area = suiteArea(fields[1], fields[2], concurrent)
    do column = 4 to 5
      engine = engines[column - 3]
      verdict = fields[column]
      parse var verdict status ': ' reason
      select
        when status == 'blocked' | status == 'blocked at load' | status == 'excluded' then
          known = verdict \== status & \blank(reason)
        otherwise known = valid~hasItem(verdict)
      end
      if \known then call fail source 'has an unknown verdict:' verdict
      key = area || tab || engine
      if \counts~hasIndex(key) then counts[key] = .table~new
      call increment counts[key], status
    end
  end
  if seen~items = 0 then call fail source 'has no test results'
  judged = completion(raw, seen, source)
  if manifest == .nil then return .array~of(selected, counts, valid, .nil, 'inventory has no pinned group manifest')
  call checkRevision manifest, revision, 'suite-groups.txt'
  expected = .table~new
  do path over inventoryLines(manifest)
    if expected~hasIndex(path) then call fail 'suite-groups.txt repeats' path
    expected[path] = .true
  end
  if expected~items = 0 then call fail 'suite-groups.txt has no group paths'
  if judged \== .nil then do
    if selected == 'all but extensions/sockets' then do
      do path over expected~allIndexes
        if left(path, max(0, lastpos('/', path) - 1)) == 'extensions/sockets' then expected~remove(path)
      end
    end
    extra = .array~new
    missing = .array~new
    do path over judged~allIndexes~sort
      if \expected~hasIndex(path) then extra~append(path)
    end
    if selected == 'all' | selected == 'all but extensions/sockets' then do
      do path over expected~allIndexes~sort
        if \judged~hasIndex(path) then missing~append(path)
      end
    end
    if extra~items > 0 | missing~items > 0 then
      call fail source 'group census differs: missing' missing~makeString('L', ',') 'extra' extra~makeString('L', ',')
  end
  return .array~of(selected, counts, valid, judged, 'the record has no completion line')

/* The groups the record's completion lines say the run judged, or .nil for a record without
   them, which the summary then calls unverified. The suite gate writes a `# judged` line for each
   group it judged and a last line `# complete N` with their count once it has judged them all,
   so a record cut short, or rows from elsewhere, are told apart from a whole run. */
::routine completion
  use strict arg lines, seen, source
  judged = .table~new
  complete = .array~new
  last = ''
  do line over lines
    if \blank(line) then last = line
    if line~startsWith('# judged ') then do
      group = substr(line, length('# judged ') + 1)
      if group == '' | judged~hasIndex(group) then
        call fail source 'has a malformed or repeated judged line:' line
      judged[group] = .true
    end
    if line~startsWith('# complete ') then complete~append(substr(line, length('# complete ') + 1))
  end
  if complete~items = 0 then do
    if judged~items > 0 then call fail source 'has judged lines but no completion line'
    return .nil
  end
  if complete~items > 1 | \last~startsWith('# complete ') then
    call fail source 'must end with its one completion line'
  if \decimal(complete[1]) | complete[1] <> judged~items then
    call fail source 'has a completion line that does not count its judged groups'
  do identity over seen~allIndexes
    parse var identity group '09'x .
    if \judged~hasIndex(group) then call fail source 'has a row of a group it did not judge:' group
  end
  return judged

::routine printSuite
  use strict arg suite, revision
  selected = suite[1]
  counts = suite[2]
  valid = suite[3]
  judged = suite[4]
  scope = 'all groups'
  if selected \== 'all' then scope = 'selected groups (' || escapeHtml(selected) || ')'
  if judged == .nil then scope = scope || ', unverified: ' || suite[5]
  else if judged~items = 1 then scope = scope || ', the run complete over 1 group'
  else scope = scope || ', the run complete over' judged~items 'groups'
  say 'ooTest r' || revision || ', ' || scope || '. These are per-test outcomes as recorded by the suite gate.'
  say 'A test blocked at load never started. A started test can lack a final verdict.'
  say 'An excluded test is outside the gate on that engine, for the reason its group''s row records.'
  say
  call tableHeader .array~of('Area', 'Engine', 'Started', 'Passed', 'Failed', 'Blocked in test', ,
    'Started without verdict', 'Blocked at load', 'Not started', 'Excluded')
  do key over counts~allIndexes~sort
    outcomes = counts[key]
    row = key~makeArray('09'x)
    started = 0
    do i = 1 to 4
      started += tally(outcomes, valid[i])
    end
    row~append(started)
    do status over valid
      row~append(tally(outcomes, status))
    end
    call tableRow row
  end

::routine escapeHtml
  use strict arg value
  value = changestr('&', value, '&amp;')
  value = changestr('<', value, '&lt;')
  return changestr('>', value, '&gt;')

::routine code
  use strict arg value
  return '60'x || value || '60'x

::routine tableRow
  use strict arg cells
  columns = .array~new
  do cell over cells
    columns~append(changestr('|', escapeHtml(cell), '&#124;'))
  end
  say '| ' || columns~makeString('L', ' | ') || ' |'

::routine tableHeader
  use strict arg columns
  call tableRow columns
  say '| ' || copies('--- | ', columns~items - 1) || '--- |'
