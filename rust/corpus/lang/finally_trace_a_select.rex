/* r02: r[instr.finally.trace]. */
trace a
select
 when 0 then nop
 otherwise
  nop
catch syntax
 nop
finally
 say "f"
end
