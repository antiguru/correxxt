/* Sum one callgrind output file's self instructions by object.

   usage: rexx bench/programs/tools/cgsum.rex CALLGRIND_OUT   (recorded with --compress-strings=no)
   prints: summary<TAB>libc.so.6<TAB>ld-linux<TAB>summary less both */
numeric digits 30
signal on syntax name failed
args = .syscargs~allItems
if args~items <> 1 then call fail 'usage: rexx bench/programs/tools/cgsum.rex CALLGRIND_OUT'
path = args[1]
lines = readLines(path)

tab = '09'x
ob = .nil
byOb = .table~new
/* Costs read before any `ob=` line, which belong to no object. */
loose = 0
summary = .nil
skip = .false
do line over lines
  if line~startsWith('summary:') then do
    summary = word(line, 2)
    iterate
  end
  if line~startsWith('ob=') then do
    ob = strip(substr(line, 4))
    iterate
  end
  if line~startsWith('calls=') then do
    skip = .true
    iterate
  end
  if verify(left(line, 1), '0123456789+-*') = 0 & line \== '' then do
    if words(line) < 2 then iterate
    if skip then do
      skip = .false
      iterate
    end
    cost = word(line, words(line))
    if ob == .nil then loose += cost
    else do
      if \byOb~hasIndex(ob) then byOb[ob] = 0
      byOb[ob] += cost
    end
  end
end
if summary == .nil then call fail path 'has no summary line'

total = loose
libc = 0
ld = 0
do name over byOb
  total += byOb[name]
  if name~endsWith('libc.so.6') then libc += byOb[name]
  if name~contains('ld-linux') then ld += byOb[name]
end
if total <> summary then call fail path': the self costs sum to' total', the summary says' summary
say summary || tab || libc || tab || ld || tab || summary - libc - ld
exit 0

failed:
  problem = condition('O')
  if problem~code == '93.900' then message = problem~additional[1]
  else message = problem~message '(line' problem~position')'
  .stderr~say('cgsum:' message)
  exit 1

::routine readLines
  use strict arg path
  stream = .stream~new(path)
  if stream~open('read') \== 'READY:' then call fail 'cannot read' path
  lines = stream~arrayIn
  stream~close
  return lines

/* Ends the program with `message`: a routine's EXIT would end only the
   routine, so the condition carries it to `failed`. */
::routine fail
  use strict arg message
  raise syntax 93.900 array (message)
