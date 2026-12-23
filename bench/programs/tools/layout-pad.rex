/* Insert COUNT never-called functions, kept by a #[used] static, into TREE's
   src/correxxt/src/ir/drive.rs.

   usage: rexx bench/programs/tools/layout-pad.rex TREE COUNT
   TREE is an extracted copy of the repository, not the working tree. */
numeric digits 30
signal on syntax name failed
args = .syscargs~allItems
if args~items <> 2 then call fail 'usage: rexx bench/programs/tools/layout-pad.rex TREE COUNT'
tree = strip(args[1], 'T', '/')
count = args[2]
if \datatype(count, 'W') | count < 0 then call fail 'COUNT is not a whole number:' count
drive = tree'/src/correxxt/src/ir/drive.rs'
nl = '0a'x
stream = .stream~new(drive)
if stream~open('read') \== 'READY:' then call fail 'cannot read' drive
text = stream~charIn(1, stream~chars)
stream~close
anchor = nl'impl Interp {'nl
at = pos(anchor, text)
if at = 0 then call fail drive 'has no line `impl Interp {`'
if pos('layout_pad_', text) > 0 then call fail drive 'is padded already'

fns = .array~new
golden = x2d('9E3779B97F4A7C15')
do k = 0 to count - 1
  body = .array~new
  do j = 0 to 7
    body~append('    v = (v ^ 0x'lower(d2x(golden + k * 31 + j))').wrapping_mul(' ||,
      2 * (k * 7 + j) + 1 || ').rotate_left(' || (k + j) // 63 + 1 || ');')
  end
  fns~append('#[inline(never)]'nl'fn layout_pad_'k'(x: u64) -> u64 {'nl ||,
    '    let mut v = x;'nl || body~makeString('L', nl) || nl'    v'nl'}'nl)
end
names = .array~new
do k = 0 to count - 1
  names~append('layout_pad_'k)
end
pad = nl || fns~makeString('L', nl) || nl'#[used]'nl ||,
  'static LAYOUT_PAD: [fn(u64) -> u64; 'count'] = ['names~makeString('L', ', ')'];'nl
stream = .stream~new(drive)
if stream~open('write replace') \== 'READY:' then call fail 'cannot write' drive
call charOut drive, left(text, at - 1) || nl || pad || substr(text, at)
stream~close
say drive':' count 'pad functions'
exit 0

failed:
  problem = condition('O')
  if problem~code == '93.900' then message = problem~additional[1]
  else message = problem~message '(line' problem~position')'
  .stderr~say('layout-pad:' message)
  exit 1

/* Ends the program with `message`: a routine's EXIT would end only the
   routine, so the condition carries it to `failed`. */
::routine fail
  use strict arg message
  raise syntax 93.900 array (message)
