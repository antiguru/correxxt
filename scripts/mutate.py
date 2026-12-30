import sys
m = sys.argv[1]
W = "src/correxxt/src/builtin/pipe_wait.rs"; R = "src/correxxt/src/builtin/rxsock.rs"
def sub(p, a, b):
    s = open(p, encoding="utf-8", newline="").read(); assert s.count(a) == 1, a
    open(p, "w", encoding="utf-8", newline="").write(s.replace(a, b))
if m == "once":  # one interruption, however early it comes, then a long wait for the return
    sub(W, "STOP_TRIES: u32 = 500", "STOP_TRIES: u32 = 1"); sub(W, "from_millis(1)", "from_millis(500)")
elif m == "noleave":  # no interruption at all
    sub(W, "thread.interrupt();", "let _ = thread;")
elif m == "nolook":  # the return of the read is taken for data
    sub(R, "return !crate::host::pipe_is_empty(pipe);", "return wait.helper.as_ref().is_some_and(|helper| helper.ended) || !crate::host::pipe_is_empty(pipe);")
