/* c17b: r[instr.catch.trapped]. */
call c17x
::routine c17x
 do
 say zz
 catch novalue
 say "caughtnv"
 end
 say qq
::options novalue syntax
