/* SELECT branches that end ahead of the CATCH clauses (r[instr.catch.form]), and a
   trap that answers a condition raised in a CATCH clause (r[instr.catch.inside]). */
select
 when 0 then nop
 otherwise say 'o'
catch syntax
 say 'c'
end
select
 when 1 then say 'w'
catch syntax
 say 'c2'
end
select case 2
 when 1 then nop
 when 2 then say 'w2'
 otherwise nop
catch syntax
 say 'c3'
end
signal on novalue
do
 say a
catch novalue
 say b
end
exit
novalue: say 'trap' sigl
