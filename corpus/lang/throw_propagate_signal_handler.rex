/* t15: r[instr.throw.propagate]. */
call ext
exit
::routine ext
signal on syntax
x = 1/0
syntax: throw propagate
