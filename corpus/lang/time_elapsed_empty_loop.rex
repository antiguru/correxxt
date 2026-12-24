/* A loop with no clause in its body still reads a new elapsed time on each
   pass, because its own clause runs again. */
call time 'r'
do while time('e') < 0.05
end
say 'while ended'
call time 'r'
do i = 1 while time('e') < 0.05
end
say 'controlled while ended' (i > 1)
call time 'r'
do until time('e') >= 0.05
end
say 'until ended'
call time 'r'
interpret "do while time('e') < 0.05; end"
say 'interpret ended'
