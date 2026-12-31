/* The lines that orxfunction's I/O handler reads and writes through its
   redirection context. INPUTOUTPUT copies the input to the output, INPUTERROR
   to the error, and INPUTBOTH to the two in turn; the BUFFER commands read or
   write in one piece, which a target gets as lines, and the NOBLANK ones leave
   the empty lines out. Every kind of source and target takes part, also one
   that is both, and a setting that holds for all commands to the
   environment. */
call TestAddCommandEnvironment "io", "redirecting"
address io

say "- a stem from a stem"
shop.0 = 3
shop.1 = "flour"
shop.2 = ""
shop.3 = "salt and oil"
cart.0 = 5
cart.5 = "left over"
address io "INPUTOUTPUT" with input stem shop. output stem cart.
call tally "replaced"
address io "INPUTOUTPUT" with input stem shop. output append stem cart.
call tally "appended"
say "the end of it" cart.4 "/" cart.6
address io "NOBLANKOUTPUT" with input stem shop. output append stem basket.
say "appended to nothing" rc basket.0":" basket.1 "/" basket.2
address io "INPUTERROR" with input using ("eggs") error append stem basket.
say "error appended" rc basket.0":" basket.3
address io "INPUTOUTPUT" with input stem shop.
say "no target" rc

say "- the commands"
do word over .array~of("INPUTOUTPUT", "INPUTERROR", "INPUTBOTH", "BUFFERINPUT", -
    "BUFFEROUTPUT", "BUFFERERROR", "NOBLANKOUTPUT", "NOBLANKERROR")
  out = .array~new
  err = .array~new
  address io word with input stem shop. output using (out) error using (err)
  say word rc "out" listed(out) "err" listed(err)
end

say "- a buffer with line ends in it"
parts = .array~of("ab" || "0A"x || "cd", "0D0A"x || "ef", "0A0A"x || "gh" || "0A"x)
do word over .array~of("INPUTOUTPUT", "BUFFEROUTPUT", "BUFFERINPUT")
  out = .array~new
  address io word with input using (parts) output using (out)
  say word rc listed(out)
end
do parts over .array~of(("no end"), ("end" || "0D0A"x), ("two", "pieces"), -
    ("cut" || "0D"x, "0A"x || "in the pair"), ("lone" || "0D"x || "return"), -
    ("return" || "0D"x, "then text"), ("first" || "0A"x || "hal", "ves" || "0D0A"x || "last"))
  out = .array~new
  address io "BUFFEROUTPUT" with input using (parts) output using (out)
  say listed(out)
end
parts = ("ab" || "0A"x || "cd", "ef")
err = .array~of("kept")
address io "BUFFERERROR" with input using (parts) error append using (err)
say "BUFFERERROR" rc listed(err)
address io "BUFFERINPUT" with output using (err)
say "BUFFERINPUT of nothing" rc listed(err)

say "- objects"
do source over .array~of("one line", .mutableBuffer~new("buffered"), .list~of("l1", "l2"), -
    .queue~of("q1"), .array~new, .array~of(12, .array~of("in", "side")))
  out = .queue~of("gone")
  address io "INPUTOUTPUT" with input using (source) output using (out)
  say source~class~id rc listed(out)
end
line = .rexxQueue~new
address io "INPUTBOTH" with input using (("r1", "r2", "r3")) output using (line) error using (line)
say "RexxQueue" rc line~queued line~pull line~pull line~pull

say "- a stream object and a file"
name = "ledger.txt"
book = .stream~new(name)
book~open("write replace")
address io "INPUTOUTPUT" with input stem shop. output using (book)
book~close
say "stream object" rc listed(book~arrayIn)
book~close
address io "INPUTOUTPUT" with input stem shop. output using (.printer~new("out"))
address io "INPUTERROR" with input stem shop. error using (.printer~new("err"))
address io "INPUTERROR" with input using ("added") error append stream (name)
say "file" rc listed(book~arrayIn)
book~close
address io "NOBLANKOUTPUT" with input stream (name) output stream (name)
say "file onto itself" rc listed(book~arrayIn)
book~close
call sysFileDelete name

say "- a target that is the source"
address io "INPUTBOTH" with input stem shop. output stem shop.
say "stem" rc shop.0 shop.1 "/" shop.2
address io "INPUTERROR" with input stem shop. error append stem shop.
say "stem, appended" rc shop.0 shop.1 "/" shop.2 "/" shop.3 "/" shop.4
ring = .array~of("x", "y", "z")
address io "INPUTOUTPUT" with input using (ring) output append using (ring)
say "array" rc listed(ring)
address io "INPUTBOTH" with input using (ring) output using (ring) error using (ring)
say "array, output and error" rc listed(ring)

say "- a setting that stays"
feed = .array~of("m", "n")
address io with input using (feed) output stem kept. error stem wrong.
"INPUTOUTPUT"
call state "set"
feed = .array~of("p")
address
address
"INPUTERROR"
call state "after two swaps"
address io "INPUTOUTPUT" with input using ("once")
call state "another input"
elsewhere = .array~new
address io "INPUTOUTPUT" with output using (elsewhere)
call state "another output"
say "which got" listed(elsewhere)
address io "INPUTOUTPUT" with input normal
call state "no input"
address io "INPUTERROR" with error normal
call state "no error target"
"INPUTBOTH"
call state "as set"
address io with output normal
"INPUTOUTPUT"
call state "set again"
exit

tally:
  say arg(1) rc cart.0":" cart.1 "/" cart.2 "/" cart.3
  return

/* What the command left in the two stems of the setting, which are then unset. */
state:
  say arg(1) rc "KEPT" kept.0 kept.1 kept.2 "WRONG" wrong.0 wrong.1
  drop kept. wrong.
  return

listed: procedure
  use arg lines
  text = lines~items":"
  do entry over lines
    text = text "["entry~string~changeStr("0A"x, "<LF>")~changeStr("0D"x, "<CR>")"]"
  end
  return text

::routine TestAddCommandEnvironment EXTERNAL "LIBRARY orxfunction TestAddCommandEnvironment"

::class printer inherit OutputStream
::method init
  expose label
  use strict arg label
::method lineOut
  expose label
  say " " label "gets" arg(1)
  return 0
::method charOut
  raise syntax 93.963
