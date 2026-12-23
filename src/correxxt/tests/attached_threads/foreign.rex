/* A thread a native call starts, which attaches to nothing, sends a message through that call's
   own thread context while the call joins it: the send answers nothing, and the call raises
   98.983 once it returns.
   spec: native.threads.context.deviation.19 */
signal on syntax
say 'answered' AtForeign('abc')
exit
syntax:
say 'trapped' condition('o')~code
::requires 'attach' LIBRARY
