/* Halts that come just as the wait begins. */
use arg name
pipe = .stream~new(name)
if pipe~open('both') \== 'READY:' then exit 1
r = .waiter~new
m = r~start('wait', pipe)
call SysSleep 0.2
slow = 0; longest = 0; missed = ''
do i = 1 to 1500
  before = r~turns
  do i // 60; nop; end
  call time 'r'
  m~halt
  do while r~turns == before
    if time('e') > 0.3 then do
      slow += 1; missed = missed i // 60
      do while r~turns == before
        m~halt; call SysSleep 0.05
      end
      leave
    end
  end
  longest = max(longest, time('e'))
end
r~over = 1
m~halt
say 'slow' slow 'of 1500, longest' longest 'at' missed
exit 0
::class waiter
::attribute turns unguarded
::attribute over unguarded
::method init
  expose turns over
  turns = 0; over = 0
::method wait unguarded
  expose turns over
  use arg stream
  call on halt name go_on
  do until over
    line = stream~linein
    turns += 1
  end
  return 0
go_on: return
