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
call call_trap_after_finally
call call_trap_of_an_interpret
call call_trap_set_by_finally
call call_trap_and_throw_after_finally
call call_trap_handler_fails
call signal_trap_before_a_call_trap
call raise_leaves_the_routine
call two_conditions_in_turn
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

/* A CALL ON trap in force once a FINALLY clause has run takes a condition that
   was raised, not thrown, and the routine goes on after the block. */
::routine call_trap_after_finally
  do
    call middle
  catch user late
    say '12 block'
  end
  return
middle: call on user late name first
  do 2
    call inner
    say 'not here'
  finally
    say '12 finally'
  end
  say '12 after the block'
  return
inner: call off user late
  call raises
  say 'not here'
  return
first: say '12 trap' condition('i') condition('d') condition('o')~propagated sigl
  do line over condition('o')~traceback
    say line
  end
  return

::routine call_trap_of_an_interpret
  do
    call middle
  catch user late
    say '13 block'
  end
  return
middle: call on user late name first
  interpret "do; call inner; finally; say '13 finally'; end; say '13 rest'"
  return
inner: call off user late
  call raises
  return
first: say '13 trap' condition('o')~traceback~makeArray[3]
  return

::routine call_trap_set_by_finally
  do
    call middle
  catch any
    say '14 block'
  end
  return
middle:
  do
    do
      call inner
    finally
      call on any name first
    end
    say '14 between'
  finally
    say '14 outer finally'
  end
  return
inner:
  call raises
  return
first: say '14 trap' condition('c')
  return

::routine call_trap_and_throw_after_finally
  do
    call middle
  catch user late
    say '15 block'
  end
  return
middle: call on user late name first
  do
    call inner
  finally
    say '15 finally'
  end
  say 'not here'
  return
inner: call off user late
  throw user late
  return
first: say '15 trap'
  return

/* The handler is called from the clause that the condition left. */
::routine call_trap_handler_fails
  do
    call middle
  catch user late
    say '16 block'
  catch problem = syntax
    do line over problem~traceback
      say line
    end
  end
  return
middle: call on user late name first
  do
    call inner
  finally
    say '16 finally'
  end
  say 'not here'
  return
inner: call off user late
  call raises
  return
first: x = 1 / 0
  return

/* A SIGNAL ON trap that took the condition before the FINALLY clause ran keeps
   it. */
::routine signal_trap_before_a_call_trap
  signal on user late name taken
  do
    call raises
  finally
    call on user late name called
  end
  say 'not here'
  return
taken: say '17 signal trap' condition('i')
  return
called: say '17 call trap'
  return

/* A RAISE with neither RETURN nor EXIT leaves the internal routines, past the
   CALL ON traps in them. */
::routine raise_leaves_the_routine
  do
    call leaves
    say 'not here'
  catch user late
    say '18 block'
  end
  return

::routine leaves
  call middle
  say 'not here'
  return
middle: call on user late name first
  do
    call inner
  finally
    say '18 finally'
  end
  say 'not here'
  return
inner: raise user late
first: say '18 trap'
  return

/* A block that takes one condition doesn't take the next, which is raised in a
   caller of the routine the block is in. */
::routine two_conditions_in_turn
  do
    call middle
  catch user other
    say 'not here'
  end
  return
middle: call inner
  call raises
  say '19 middle goes on'
  return
inner:
  do
    call innermost
  catch user late
    say '19 block of inner'
  end
  return
innermost: call raises
  say 'not here'
  return
