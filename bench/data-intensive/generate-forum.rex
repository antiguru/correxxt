/* Original deterministic forum fixture generator (Linux, ASCII and LF).
   SQLite independently computes the report; this program emits data only.
   Usage: rexx generate.rex 12000 300 240000 <existing empty directory>
          rexx generate.rex --witness <existing empty directory> */
numeric digits 20
parse arg first rest
if first == '--witness' then do
  folder = rest
  if folder = '' then signal usage
end
else do
  parse arg people forums posts folder
  if folder = '' then signal usage
  if \datatype(people, 'W') | \datatype(forums, 'W') | \datatype(posts, 'W') then signal usage
  if people < 64 | people > 250000 | forums < 17 | forums > 10000 | posts < 1 | posts > 2000000 then signal usage
end

/* Refuse to replace existing inputs; the caller makes an empty directory. */
do name over .array~of('people.tbl', 'forums.tbl', 'memberships.tbl', 'posts.tbl')
  path = folder || '/' || name
  if stream(path, 'c', 'query exists') \== '' then do
    call lineout 'stderr:', 'Refusing to replace' path
    exit 2
  end
end
if first == '--witness' then do
  call witness
  exit 0
end

rng = x2d('32424111')
writer = new_table('people.tbl', people)
do p = 1 to people
  if below(100) < 62 then region = 1
  else region = 2 + below(4)
  writer~lineout(p || '|' || region)
end
writer~close

writer = new_table('forums.tbl', forums)
do f = 1 to forums
  if f <= 16 then day = 80 + f // 40
  else day = 1 + below(130)
  writer~lineout(f || '|' || day)
end
writer~close

/* Count first so the header is exact without holding all the edges. Restore
   RNG state for the emitting pass, which must end at the same state. */
saved_rng = rng
edges = memberships(0, 0)
end_rng = rng
rng = saved_rng
if memberships(1, edges) \== edges | rng \== end_rng then exit 1

writer = new_table('posts.tbl', posts)
do post = 1 to posts
  band = below(100)
  if band < 47 then forum = 1
  else if band < 75 then forum = 2 + below(15)
  else forum = 17 + below(forums - 16)
  if below(100) < 22 then person = 1 + below(64)
  else person = 1 + below(people)
  day = 1 + below(160)
  writer~lineout(post || '|' || forum || '|' || person || '|' || day)
end
writer~close
exit 0

memberships: procedure expose rng people forums folder
  use strict arg writing, edges
  if writing then writer = new_table('memberships.tbl', edges)
  count = people * 5 + people % 11
  do person = 1 to people
    if below(2) = 0 then do
      count = count + 1
      if writing then writer~lineout('1|' || person)
    end
    do 2
      f = 2 + below(15)
      if writing then writer~lineout(f || '|' || person)
    end
    do 3
      f = 17 + below(forums - 16)
      if writing then writer~lineout(f || '|' || person)
    end
    if writing & person // 11 = 0 then writer~lineout(f || '|' || person)
  end
  if writing then writer~close
  return count

below: procedure expose rng
  use strict arg bound
  rng = (1664525 * rng + 1013904223) // 4294967296
  return (rng % 256) // bound

new_table: procedure expose folder
  use strict arg name, rows
  writer = .stream~new(folder || '/' || name)
  if writer~open('write replace') \== 'READY:' then do
    call lineout 'stderr:', 'Cannot create' name
    exit 1
  end
  writer~lineout(rows)
  return writer

witness: procedure expose folder
  call emit 'people.tbl', '1|1 2|1 3|2 4|1 5|1'
  call emit 'forums.tbl', '1|100 2|100 3|100 4|40'
  call emit 'memberships.tbl', '1|1 1|1 1|2 1|3 2|1 2|2 3|4 3|5 4|1 4|2 4|3'
  call emit 'posts.tbl', '1|1|1|70 2|2|1|80 3|1|2|90 4|2|2|100 5|2|3|70' ,
    '6|3|1|70 7|1|4|70 8|1|1|69 9|4|2|70'
  return

emit: procedure expose folder
  use strict arg name, rows
  writer = new_table(name, words(rows))
  do i = 1 to words(rows)
    writer~lineout(word(rows, i))
  end
  writer~close
  return

usage:
  call lineout 'stderr:', 'Usage: generate.rex <people> <forums> <posts> <directory>'
  call lineout 'stderr:', '       generate.rex --witness <directory>'
  exit 2
