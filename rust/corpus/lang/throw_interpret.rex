/* t33: r[instr.throw.propagation]. */
do
 interpret "throw user q"
 say "no"
catch c = user q
 say "c" sigl c~propagated
end
interpret "throw user z description zz"
