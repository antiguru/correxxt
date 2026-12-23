/* Runs the JIT's cases (src/correxxt/src/ir/drive/jit_cases) through a rexx binary.

   Usage: rexx jit-cases.rex REXX WORKDIR CASE_FILE...

   Each case's program is written to WORKDIR as t.rex and run there. Its stdout lines followed
   by its stderr lines, with any path to the program read as t.rex, must be the case's expected
   output without the lines that say which loops compiled and whether builtin calls took the
   quiet path: only the in-process test can see those. A platform where the library tests do
   not build (Windows) runs the cases this way, with a rexx built with the jit feature, so that
   the code Cranelift generates there runs on every case. This script itself runs on a rexx built
   without the feature, so that its own loops are not compiled by what it tests. */
parse arg rexx workdir files
if files = '' then do
  .stderr~lineout('usage: jit-cases.rex REXX WORKDIR CASE_FILE...')
  exit 2
end
reported = .array~of('compiled: ', 'quiet builtin calls: ', 'quiet compound accesses: ')
home = directory()
count = 0
failures = 0
do while files \= ''
  parse var files file files
  lines = .stream~new(file)~arrayIn
  i = 1
  do while i <= lines~items
    if lines[i] \== 'run' then do
      i = i + 1
      iterate
    end
    start = i + 1
    program = .array~new
    i = start
    do while lines[i] \== '----'
      program~append(lines[i])
      i = i + 1
    end
    expected = .array~new
    i = i + 1
    do while i <= lines~items
      line = lines[i]
      if line == '' then leave
      i = i + 1
      if \reportLine(line, reported) then expected~append(line)
    end
    count = count + 1
    actual = run(rexx, workdir, program, home)
    if \same(expected, actual) then do
      failures = failures + 1
      say file':'start': output differs'
      say '  expected:' expected~makeString('L', '|')
      say '  actual:  ' actual~makeString('L', '|')
    end
  end
end
say count - failures 'of' count 'cases match'
if failures > 0 | count = 0 then exit 1
exit 0

::routine reportLine
  use strict arg line, reported
  do prefix over reported
    if line~startsWith(prefix) then return .true
  end
  return .false

::routine same
  use strict arg expected, actual
  if expected~items <> actual~items then return .false
  do k = 1 to expected~items
    if expected[k] \== actual[k] then return .false
  end
  return .true

::routine run
  use strict arg rexx, workdir, program, home
  call directory workdir
  path = qualify('t.rex')
  file = .stream~new(path)
  file~open('write replace')
  file~arrayOut(program)
  file~close
  output = .array~new
  errors = .array~new
  address path rexx 't.rex' with output using (output) error using (errors)
  call directory home
  output~appendAll(errors)
  actual = .array~new
  do line over output
    actual~append(bareName(line~strip('T', '0d'x)))
  end
  return actual

/* An error message names the program by the path the interpreter resolved, which on Windows
   need not be spelled the way qualify() spells it, so any word that is a path to t.rex reads
   as t.rex. */
::routine bareName
  use strict arg line
  do n = line~words to 1 by -1
    word = line~word(n)
    if word~endsWith('\t.rex') | word~endsWith('/t.rex') then
      line = line~changeStr(word, 't.rex')
  end
  return line
