/* t41: r[instr.throw.kind]. */
do
 throw novalue description "v"
catch novalue
 say "nv caught" condition("D")
end
throw lostdigits
