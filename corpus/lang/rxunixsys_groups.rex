/* The fields of a group that is there and of one that isn't. The group with
   the number 0 is root on Linux and wheel on macOS, and neither system has
   the other's name for it as a rule. */
do group over .array~of('root', 'wheel', 'daemon', 'c5zqnogroup', '')
  answers = ''
  do option over .array~of('n', 'g', 'p', 'm', 'x', '')
    answers = answers option || try("SysGetgrnam('"group"', '"option"')")
  end
  say '['group']' answers
end
do group over .array~of(0, 1, 2147483646)
  answers = ''
  do option over .array~of('n', 'g', 'p', 'm', 'x', '')
    answers = answers option || try("SysGetgrgid("group", '"option"')")
  end
  say group answers
end
exit

try: procedure
  signal on syntax
  interpret 'answer =' arg(1)
  if answer~isA(.array) then return '['answer~items 'members]'
  return '['answer']'
syntax: return '['condition('o')~code']'

::requires 'rxunixsys' library
