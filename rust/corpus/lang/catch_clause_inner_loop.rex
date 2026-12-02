/* r[instr.catch.ends], r[instr.catch.inside]: a jump inside a CATCH clause,
   such as an inner loop's, stays inside the block until its END. */
loop i = 1 to 3
  x = 1/0
catch syntax
  say 'loop caught' i
  do k = 1 to 2; nop; end
  say 'after inner' k
end
say 'loop done' i
/* r[instr.catch.covers]: a SELECT's 7.3 is caught once. */
select
  when i = 0 then nop
catch syntax
  say 'select caught' condition('o')~code
  do k = 1 to 2; nop; end
  if k = 3 then say 'k is 3'; else say 'k is not 3'
end
say 'select done'
call leaves
call iterates
call nested
exit

leaves:
  signal on syntax name leaveTrap
  loop i = 1 to 3
    x = 1/0
  catch syntax
    do k = 1 to 2; nop; end
    leave
  end
  say 'leave not refused'
  return
leaveTrap:
  say 'leave refused' condition('o')~code
  return

iterates:
  signal on syntax name iterateTrap
  loop i = 1 to 3
    x = 1/0
  catch syntax
    do k = 1 to 2; nop; end
    iterate
  end
  say 'iterate not refused'
  return
iterateTrap:
  say 'iterate refused' condition('o')~code
  return

nested:
  do
    x = 1/0
  catch syntax
    do
      y = 1/0
    catch syntax
      do k = 1 to 2; nop; end
      say 'inner caught'
    end
    do k = 1 to 2; nop; end
    say 'outer clause done'
  end
  say 'nested done'
  return
