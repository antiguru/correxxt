/* FILESPEC and DIRECTORY are builtin functions. BEEP's accepted calls are in
   builtin_beep_accepted_arguments.rex, which the oracle does not run. */
say filespec('N', '/a/b.c') filespec('L', '/a/b.c') filespec('E', '/a/b.c') filespec('P', '/a/b.c')
say '[' || filespec('D', '/a/b.c') || ']'
say '[' || filespec('N', 'plain') || ']' '[' || filespec('E', 'plain') || ']' '[' || filespec('L', 'plain') || ']'
/* A dot opening the name is still a dot: the extension is what follows the
   last one, wherever it sits. */
say '[' || filespec('E', '/a/.hidden') || ']' '[' || filespec('N', '/a/.hidden') || ']'
say '[' || filespec('e', '/a/b.c.d') || ']'
here = directory()
say directory('/')
say directory(here) == here
say '[' || directory('/nonexistent_phase7_directory') || ']'
say directory() == here
