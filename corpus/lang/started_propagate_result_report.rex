/* A started method passes on an internal routine's error with RAISE
 * PROPAGATE. The started activity reports it with no position, and RESULT
 * raises it again: that report names the program and the line of the
 * RESULT send. */
say .worker~new~start('RUN')~result
::class worker
::method run
  signal on syntax name s
  call inner
  exit
inner: say 1 + "a"
s: raise propagate
