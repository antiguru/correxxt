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
r~finished = 1
m~halt
say 'slow' slow 'of 1500, longest' longest 'at' missed
exit 0
::class waiter
::attribute turns unguarded
::attribute finished unguarded
::method init
  expose turns finished
  turns = 0; finished = 0
::method wait unguarded
  expose turns finished
  use arg stream
  call on halt name go_on
  do until finished
    line = stream~linein
    turns += 1
  end
  return 0
go_on: return
