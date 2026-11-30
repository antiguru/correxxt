/* The value of an EXIT that leaves a block through a function call lives
   while the FINALLY clause runs, though the clause calls a function that
   returns a value and allocates (r[instr.finally.resume]). */
do; say f(); finally; y = g(); t = .array~new; do k = 1 to 50; t~append(.array~of(k, copies('z', k))); end; end; exit
f: exit copies('0',40)||7
g: return copies('q',30)
