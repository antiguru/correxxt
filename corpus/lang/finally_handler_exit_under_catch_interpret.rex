/* As finally_handler_exit_under_catch, with the blocks in INTERPRET'ed code:
   the handler's EXIT runs their FINALLY clauses. */
call on notready
interpret "do; do; x = linein('no-such-file.txt') || (1/0);",
  "catch syntax; say 'not reached'; end;",
  "finally; say 'finally'; end"
say 'not reached'
exit
notready:
  say 'handler'
  exit 5
