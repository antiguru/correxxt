/* A condition that no trap answers in the routine that raises it goes to the
   CATCH clause of a caller, past the traps of the routines between them. */
call trap_off
call routine_called
call name_not_trapped
call any_of_an_outer_caller
call call_trap_and_throw
call user_condition
call finally_on_the_way
call finally_ends_the_trap
call trap_without_a_block
call passed_on_from_the_block
call passed_on_from_the_handler
exit

::routine trap_off
  do
    call middle
    say 'not here'
  catch syntax
    say '1 block'
  end
  return
middle: signal on syntax name first
  call inner
  return
inner: signal off syntax
  call deeper
  return
deeper: x = 1 / 0
  return
first: say '1 trap'
  return

::routine routine_called
  do
    call middle
  catch syntax
    say '2 block'
  end
  return
middle: signal on any name first
  call inner
  return
inner: procedure
  signal off any
  interpret 'call fails'
  return
first: say '2 trap'
  return

::routine fails
  x = 1 / 0

::routine name_not_trapped
  do
    call middle
  catch novalue
    say '3 block' condition('d')
  end
  return
middle: signal on novalue name first
  call inner
  return
inner: signal off novalue
  say unset
  return
first: say '3 trap'
  return

/* The trap in force where the condition is raised is ANY, which MIDDLE, with a
   trap of its own, only passes on. */
::routine any_of_an_outer_caller
  signal on any name outer
  do
    call middle
  catch syntax
    say '4 block'
  end
  call between
  return
between: signal on any name second
  do
    call middle
  catch syntax
    say '4 block of between'
  end
  return
middle: signal on syntax name first
  call inner
  return
inner: signal off syntax
  x = 1 / 0
  return
first: say '4 trap of middle'
  return
second: say '4 trap of between'
  return
outer: say '4 outer trap'
  return

/* A CALL ON trap does not take a thrown condition. */
::routine call_trap_and_throw
  do
    call middle
  catch user late
    say '5 block'
  end
  return
middle: signal on user late name first
  call inner
  return
inner: call on user late name second
  throw user late
  return
first: say '5 signal trap'
  return
second: say '5 call trap'
  return

::routine user_condition
  do
    call middle
  catch user late
    say '6 block' condition('d')
  end
  return
middle: signal on user late name first
  call inner
  return
inner: signal off user late
  call raises
  say 'not here'
  return
first: say '6 trap'
  return

::routine raises
  raise user late description 'raised' return

/* The trap of the routine whose FINALLY clause runs takes the condition after
   it, and a block between that routine and the condition changes nothing. */
::routine finally_on_the_way
  do
    call outer
  catch syntax
    say '7 block'
  end
  do
    call middle_with_finally
  catch syntax
    say '7 second block'
  end
  return
outer:
  do
    call middle
  finally
    say '7 finally of outer'
  end
  return
middle: signal on syntax name first
  call inner
  return
middle_with_finally: signal on syntax name first
  do
    call inner
  finally
    say '7 finally of middle'
  end
  return
inner: signal off syntax
  do
    x = 1 / 0
  finally
    say '7 finally of inner'
  end
  return
first: say '7 trap'
  return

::routine finally_ends_the_trap
  do
    call middle
  catch syntax
    say '8 block'
  end
  return
middle: signal on syntax name first
  do
    call inner
  finally
    signal off syntax
  end
  return
inner: signal off syntax
  x = 1 / 0
  return
first: say '8 trap'
  return

::routine trap_without_a_block
  do
    call middle
  catch syntax 40
    say '9 block'
  finally
    say '9 finally'
  end
  return
middle: signal on syntax name first
  call inner
  return
inner: signal off syntax
  x = 1 / 0
  return
first: say '9 trap'
  return

/* Thrown on from the clause that took it, it meets the traps again. */
::routine passed_on_from_the_block
  do
    call outer
  catch syntax
    say '10 outer block'
  end
  return
outer: signal on syntax name first
  do
    call middle
  catch syntax
    say '10 block'
    throw propagate
  end
  return
middle: signal on syntax name second
  call inner
  return
inner: signal off syntax
  x = 1 / 0
  return
first: say '10 trap of outer'
  return
second: say '10 trap of middle'
  return

/* Thrown on by the handler of a trap that INNER inherited and that is off
   now, it passes the same trap of the routine that set it. */
::routine passed_on_from_the_handler
  do
    call middle
  catch syntax
    say '11 block'
  end
  return
middle: signal on syntax name first
  call inner
  return
inner: x = 1 / 0
  return
first: say '11 trap'
  throw propagate
