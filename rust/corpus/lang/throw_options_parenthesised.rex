/* t32: r[instr.throw.form]. */
do
 throw user x description ("a" || "b") additional (1+1)
catch c = user x
 say c~description c~additional
end
do
 throw failure (-1) array (1,2)
catch c = failure
 say rc c~additional~items
end
