trace off
a = .array~new
call check a
a = .array~new(8)
call check a
a[8] = .nil
call check a
a[8] = ''
call check a
a[3] = 'other'
call check a
a~remove(8)
call check a
b = a~copy
call check b
b~remove(3)
call check b
call check a
a~remove(3)
call check a
a~append(.nil)
call check a
a~empty
call check a
/* The count's debug consistency check is deliberately bounded at 4096
   slots. Exercise a larger array where it cannot catch a stale count. */
a = .array~new(4097)
call check a
a[4097] = .nil
call check a
a~remove(4097)
call check a
exit

check: procedure
  use strict arg a
  say a~isEmpty || ':' || referenceArrayIsEmpty(a) || ':' || a~items
  return
