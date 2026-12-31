/* The bug 2003 shape: ten REPLY continuations each send an unguarded
   method whose GUARD ON WHEN is true at once, so each waits only for the
   lock and they run one after another. */
bridge = .bridge~new
do walker = 1 to 10
  .walker~new~set_off(bridge)
end
say "crossed" bridge~crossed(10) "never more than" bridge~most "at a time"

::class walker
::method set_off
  use strict arg bridge
  reply
  bridge~cross

::class bridge
::method init
  expose open walking most crossed
  open = .true
  walking = 0
  most = 0
  crossed = 0
::attribute most get
::method cross unguarded
  expose open walking most crossed
  guard on when open
  walking += 1
  most = max(most, walking)
  do 3
    call sysSleep 0
  end
  walking -= 1
  crossed += 1
::method crossed unguarded
  expose crossed
  use strict arg awaited
  guard on when crossed = awaited
  return crossed
