/* ERRORTEXT reads the values array's size once, then each item as it fills
   its place, and renders only an item that fills a place: an OBJECTNAME
   that changes the array changes what the later places read, and an item
   past the message's places, or given for a code with no places or no
   message, is sent nothing. Each OBJECTNAME says it ran; the message text
   is unspecified, so only which names it holds is printed. */

a = .array~of(.zq~new('A'), .zq~new('B'), .zq~new('C'))
.local~values = a
t = errortext('40.912', a)
say 'emptied ' (pos('obj A', t) > 0) (pos('obj B', t) > 0) (pos('obj C', t) > 0),
    countstr('&', t) a~items a~size

a = .array~of(.zq~new('D'), .zq~new('E'), .zq~new('F'))
.local~values = a
t = errortext('40.912', a)
say 'deleted ' (pos('obj D', t) > 0) (pos('obj E', t) > 0) (pos('obj F', t) > 0),
    countstr('&', t) a~items a~size

a = .array~of(.zq~new('G'), 'h', 'i')
.local~values = a
t = errortext('40.912', a)
say 'replaced' (pos('obj G', t) > 0) (pos('h', t) > 0) (pos('obj J', t) > 0),
    (pos('obj K', t) > 0) countstr('&', t)

a = .array~of(.zq~new('L'))
.local~values = a
t = errortext('40.912', a)
say 'grown   ' (pos('obj L', t) > 0) (pos('MMM', t) > 0) countstr('&', t) a~size

.local~values = .nil
t = errortext('40.912', .array~of(.zq~new('N'), .zq~new('O'), .zq~new('P'), -
  .zq~new('Q'), .zq~new('R')))
say 'past    ' (pos('obj Q', t) > 0) (pos('obj R', t) > 0) countstr('&', t)
say 'number  ' (errortext(40, .array~of(.zq~new('S'))) == errortext(40))
say 'none    ' '['errortext('60.1', .array~of(.zq~new('T')))']'
exit

::class zq
::method init
  expose n
  use arg n
::method objectname
  expose n
  say 'OBJECTNAME' n
  values = .values
  select
    when n == 'A' then values~empty
    when n == 'D' then values~delete(1)
    when n == 'G' then do
      values[2] = .zq~new('J')
      values[3] = .zq~new('K')
    end
    when n == 'J' then values~empty
    when n == 'L' then values~append('MMM')
    otherwise nop
  end
  return 'obj' n
