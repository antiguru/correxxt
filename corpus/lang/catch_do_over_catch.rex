/* m11: r[instr.catch.ends]. */
a = .array~of(1, 0, 2)
loop v over a
 say 1/v
catch syntax
 say "stop at" v
end
