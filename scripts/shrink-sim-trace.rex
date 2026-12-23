/* Minimize a reproducible failing correxxt simulation trace.

   usage: rexx scripts/shrink-sim-trace.rex [--rexx PATH] [--bounded-run PATH]
              [--timeout SECONDS] [--trials N] TRACE OUTPUT [--] PROGRAM [ARG]...

   The options come before TRACE; --help prints the usage.

   --rexx         the interpreter under test (default target/debug/rexx)
   --bounded-run  the time limit each replay runs under (default: bounded-run
                  beside --rexx)
   --timeout      seconds per replay (default 10)
   --trials       maximum omission trials (default 256)
   PROGRAM ARG... the original rexx arguments

   Each replay runs PROGRAM under --rexx with REXX_SWITCH_MODE set, standard
   input empty, through `bounded-run -s KILL -r FILE`, which kills the
   replay's whole process group at the bound and writes to FILE whether it
   did. A replay that FILE says was cut off has no signature, whatever its
   status: a program may itself exit 124 or 137, the statuses a cut-off
   answers. Like a shell, bounded-run reports a run that a signal ended as
   128 plus the signal, so such a run counts as a failure with that status. */
signal on syntax name failed
tmp = ''

rexx = 'target/debug/rexx'
bounded = ''
timeout = 10
trials = 256
args = .syscargs~allItems
i = 1
do while i <= args~items
  arg = args[i]
  if \arg~startsWith('--') | arg == '--' then leave
  if arg == '--help' then do
    call showUsage .stdout
    exit 0
  end
  parse var arg option '=' attached
  if wordpos(option, '--rexx --bounded-run --timeout --trials') = 0 then
    call usage 'unrecognized argument:' arg
  if pos('=', arg) = 0 then do
    i += 1
    if i > args~items then call usage 'argument' option': expected one argument'
    attached = args[i]
  end
  select
    when option == '--rexx' then rexx = attached
    when option == '--bounded-run' then bounded = attached
    when option == '--timeout' then do
      if \datatype(attached, 'N') then
        call usage 'argument --timeout: invalid float value:' attached
      timeout = attached + 0
    end
    otherwise
      if \datatype(attached, 'W') then
        call usage 'argument --trials: invalid int value:' attached
      trials = attached + 0
  end
  i += 1
end
if i + 1 > args~items then call usage 'the following arguments are required: trace, output'
trace = args[i]
output = args[i + 1]
/* An option after TRACE, or a stray `--`, would otherwise be taken as a path. */
if trace~startsWith('--') | output~startsWith('--') then
  call usage 'the options come before TRACE:' trace output
i += 2
if i <= args~items then
  if args[i] == '--' then i += 1
  else if args[i]~startsWith('--') then
    call usage 'the options come before TRACE, or put -- before PROGRAM:' args[i]
if i > args~items then call usage 'supply the original rexx program and its arguments'
if timeout <= 0 | trials <= 0 then call usage 'timeout and trials must be positive'
if .file~new(output)~exists then call usage 'output already exists:' output
if bounded == '' then bounded = filespec('location', rexx)'bounded-run'
/* Checked here because a replay that cannot start answers 127, which would
   read as a trace that did not replay. */
call requireCommand rexx, '--rexx'
call requireCommand bounded, '--bounded-run'
command = quote(rexx)
do i = i to args~items
  command = command quote(args[i])
end
/* Python's check was for the variable's presence, so a value of '' counts. */
address system 'test "${REXX_SIM_CHILD+set}" = set'
child = (rc = 0)

address system 'mktemp -d "${TMPDIR:-/tmp}/rexx-sim-shrink-XXXXXX"' with output stem made.
if rc \= 0 | made.0 \= 1 then call fail 'cannot make a temporary directory'
tmp = made.1
shrunk = shrink(.file~new(trace)~absolutePath, tmp, command, bounded, timeout, trials, child)
best = shrunk[1]
staged = tmp'/best.trace'
writer = .stream~new(staged)
if writer~open('write replace') \= 'READY:' then call fail 'cannot write' staged
if writer~charout(best) \= 0 then call fail 'cannot write' staged
writer~close
/* noclobber creates OUTPUT exclusively, as Python's "xb" did: an OUTPUT made
   meanwhile, or a dangling symlink there, is refused. */
address system 'set -C; cat' quote(staged) '>' quote(output)
if rc \= 0 then call fail 'cannot create' output '(it may already exist)'
call cleanUp tmp
tmp = ''
say shrunk[2] '->' splitLines(best)~items - 1 'recorded decisions in' shrunk[3] 'trials'
exit 0

failed:
  problem = condition('o')
  if tmp \== '' then call cleanUp tmp
  if problem~code == 93.900 then do
    .stderr~say('shrink-sim-trace:' problem~additional[1])
    exit problem~additional[2]
  end
  .stderr~say('shrink-sim-trace:' problem~message '(line' problem~position')')
  exit 1

::routine usage
  use strict arg message
  call showUsage .stderr
  raise syntax 93.900 array (message, 2)

::routine showUsage
  use strict arg stream
  stream~say('usage: rexx scripts/shrink-sim-trace.rex [--rexx PATH] [--bounded-run PATH]' ,
    '[--timeout SECONDS] [--trials N] TRACE OUTPUT [--] PROGRAM [ARG]...')

/* Fails unless `path` names a program sh would run: an executable file, or a
   bare name found on PATH. */
::routine requireCommand
  use strict arg path, option
  if pos('/', path) = 0 then
    address system 'command -v' quote(path) '> /dev/null 2>&1 || exit 1'
  else
    address system 'test -f' quote(path) '&& test -x' quote(path)
  if rc \= 0 then call fail 'no program to run at' path '('option')'

::routine fail
  use strict arg message
  raise syntax 93.900 array (message, 1)

/* `text` as one sh word. */
::routine quote
  use strict arg text
  return "'" || text~changeStr("'", "'\''") || "'"

::routine cleanUp
  use strict arg dir
  if pos('/rexx-sim-shrink-', dir) > 0 then address system 'rm -rf' quote(dir)

::routine trialDirPath
  use strict arg path
  if pos(',', path) > 0 then call fail 'simulation paths cannot contain commas:' path
  return path

/* The whole of the file at `path`, or .nil when there is none. */
::routine slurp
  use strict arg path
  if \.file~new(path)~isFile then return .nil
  stream = .stream~new(path)
  if stream~open('read') \= 'READY:' then call fail 'cannot read' path
  data = stream~charin(1, stream~chars)
  stream~close
  return data

/* The lines of `data`, split at LF, CR and CRLF, with no empty line after a
   final line end. */
::routine splitLines
  use strict arg data
  data = data~changeStr('0d0a'x, '0a'x)~changeStr('0d'x, '0a'x)
  found = .array~new
  at = 1
  do while at <= data~length
    next = data~pos('0a'x, at)
    if next = 0 then do
      found~append(data~substr(at))
      leave
    end
    found~append(data~substr(at, next - at))
    at = next + 1
  end
  return found

/* Whether `left` from its item `from` on is the same lines as `right`. */
::routine sameLines
  use strict arg left, from, right
  if max(left~items - from + 1, 0) \= right~items then return .false
  do k = 1 to right~items
    if left[from + k - 1] \== right[k] then return .false
  end
  return .true

/* Whether two signatures, each an array of status, stdout and stderr or
   .nil, are the same. */
::routine sameSignature
  use strict arg left, right
  if left == .nil | right == .nil then return left == .nil & right == .nil
  return left[1] == right[1] & left[2] == right[2] & left[3] == right[3]

/* Whether replays `left` and `right`, each an array of signature and
   recorded trace, are the same. */
::routine sameReplay
  use strict arg left, right
  if \sameSignature(left[1], right[1]) then return .false
  if left[2] == .nil | right[2] == .nil then return left[2] == .nil & right[2] == .nil
  return left[2] == right[2]

/* `text` without the interpreter's final simulation summary: a line
   "rexx-sim: seed=D policy=S steps=D contended=D switches=D [trace=H16]
   [hash=D] profile=debug|release stack=D" that ends `text`. */
::routine stripReport
  use strict arg text
  if \text~endsWith('0a'x) then return text
  body = text~left(text~length - 1)
  at = body~lastPos('0a'x) + 1
  do forever
    at = body~pos('rexx-sim: seed=', at)
    if at = 0 then return text
    if isReport(body~substr(at)) then return text~left(at - 1)
    at += 1
  end

::routine isReport
  use strict arg line
  tokens = .array~new
  at = 1
  do forever
    next = line~pos(' ', at)
    if next = 0 then do
      tokens~append(line~substr(at))
      leave
    end
    tokens~append(line~substr(at, next - at))
    at = next + 1
  end
  if tokens[1] \== 'rexx-sim:' then return .false
  k = 2
  do name over .array~of('seed', 'steps', 'contended', 'switches')
    if name == 'steps' then do
      if \field(tokens, k, 'policy', 'S') then return .false
      k += 1
    end
    if \field(tokens, k, name, 'D') then return .false
    k += 1
  end
  if field(tokens, k, 'trace', 'H') then k += 1
  if field(tokens, k, 'hash', 'D') then k += 1
  if \field(tokens, k, 'profile', 'P') then return .false
  if \field(tokens, k + 1, 'stack', 'D') then return .false
  return tokens~items = k + 1

/* Whether token `k` is `name=` and a value of `kind`: D digits, S no white
   space, H 16 lowercase hex digits, P debug or release. */
::routine field
  use strict arg tokens, k, name, kind
  if k > tokens~items then return .false
  parse value tokens[k] with key '=' value
  if key \== name | pos('=', tokens[k]) = 0 then return .false
  select
    when kind == 'D' then return value \== '' & verify(value, '0123456789') = 0
    when kind == 'S' then return value \== '' & verify(value, '090a0b0c0d'x, 'M') = 0
    when kind == 'H' then return length(value) = 16 & verify(value, '0123456789abcdef') = 0
    otherwise return value == 'debug' | value == 'release'
  end

/* One run under REXX_SWITCH_MODE `mode` of the command in `setting` (an
   array of the command, bounded-run, the timeout, the temporary directory
   and whether REXX_SIM_CHILD is set): an array of its status, stdout and
   stderr, or .nil when it was killed at the bound. */
::routine attempt
  use strict arg mode, setting
  command = setting[1]
  bounded = setting[2]
  timeout = setting[3]
  dir = setting[4]
  child = setting[5]
  out = dir'/stdout'
  err = dir'/stderr'
  report = dir'/report'
  file = .file~new(report)
  if file~exists then file~delete
  address system 'REXX_SWITCH_MODE='quote(mode) quote(bounded) '-s KILL -r' quote(report) ,
    timeout command '< /dev/null >' quote(out) '2>' quote(err)
  status = rc
  said = slurp(report)
  if said == 'cut off' || '0a'x then return .nil
  if said \== 'ended' || '0a'x then
    call fail 'bounded-run did not report how the replay ended (status' status')'
  stdout = slurp(out)
  stderr = slurp(err)
  if stdout == .nil | stderr == .nil then call fail 'the replay left no output'
  if \child then stderr = stripReport(stderr)
  return .array~of(status, stdout, stderr)

/* A replay of `source` recording to `output`, omitting the decisions listed
   in `omit`: an array of its signature and the trace it recorded, or .nil
   for either. */
::routine replay
  use strict arg source, output, omit, setting
  file = .file~new(output)
  if file~exists then file~delete
  mode = 'sim:replay='source',trace='output
  if omit \== '' then mode ||= ',omit='omit
  signature = attempt(mode, setting)
  return .array~of(signature, slurp(output))

/* The shrunk trace, the input's decision count and the trials made. */
::routine shrink
  use strict arg original, directory, command, bounded, timeout, trials, child
  original = trialDirPath(original)
  canonical = trialDirPath(directory'/canonical.trace')
  trial = directory'/trial.trace'
  omitted = directory'/omit'
  setting = .array~of(command, bounded, timeout, directory, child)

  input = slurp(original)
  if input == .nil then call fail 'cannot read' original
  decisions = splitLines(input)
  count = max(decisions~items - 1, 0)
  first = replay(original, canonical, '', setting)
  baseline = first[1]
  best = first[2]
  if baseline == .nil | best == .nil then
    call fail 'the input trace did not replay to a completed failure'
  if baseline[1] <= 0 then
    call fail 'the input trace did not replay to a completed failure'
  if \sameLines(splitLines(best), 2, sub(decisions, 2)) then
    call fail 'strict replay did not consume the input trace'
  if \sameReplay(replay(canonical, trial, '', setting), first) then
    call fail "the input trace's failure did not repeat under strict replay"

  remaining = .array~new
  do k = 0 to count - 1
    remaining~append(k)
  end
  removed = .set~new
  partitions = 2
  attempts = 0
  do while remaining~items > 0 & attempts < trials
    width = (remaining~items + partitions - 1) % partitions
    broken = .false
    do start = 1 to remaining~items by width
      if attempts = trials then do
        broken = .true
        leave
      end
      attempts += 1
      block = remaining~section(start, width)
      subset = removed~union(block)
      call writeOmit omitted, subset, count
      tried = replay(original, trial, omitted, setting)
      recorded = tried[2]
      if \sameSignature(tried[1], baseline) | recorded == .nil then iterate
      if \sameReplay(replay(trial, canonical, '', setting), .array~of(baseline, recorded)) then
        iterate
      if splitLines(recorded)~items <= splitLines(best)~items then best = recorded
      removed = subset
      do width
        if start > remaining~items then leave
        remaining~delete(start)
      end
      partitions = max(2, partitions - 1)
      broken = .true
      leave
    end
    if \broken then do
      if width = 1 then leave
      partitions = min(remaining~items, partitions * 2)
    end
  end
  return .array~of(best, count, attempts)

/* `items` from its item `from` on. */
::routine sub
  use strict arg items, from
  if from > items~items then return .array~new
  return items~section(from)

/* The indexes in `subset`, in order, one to a line. */
::routine writeOmit
  use strict arg path, subset, count
  stream = .stream~new(path)
  if stream~open('write replace') \= 'READY:' then call fail 'cannot write' path
  do k = 0 to count - 1
    if subset~hasIndex(k) then stream~lineout(k)
  end
  stream~close
