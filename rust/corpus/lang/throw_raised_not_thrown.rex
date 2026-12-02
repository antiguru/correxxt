/* t39: r[cond.information.object.thrown]. */
do
 x = 1/0
catch c = syntax
 say c~thrown c~propagated
end
signal on user u
call ext
exit
u: say condition("O")~thrown condition("O")~propagated
say condition("O")~allindexes~sort~makestring("L", " ")
::routine ext
 raise user u
