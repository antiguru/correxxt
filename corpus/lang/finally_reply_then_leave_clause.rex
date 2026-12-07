/* After a REPLY, a RETURN with a value that an INTERPRET runs in a FINALLY
   clause is refused as a RETURN after the reply first (98.936), and an EXIT
   with a value as leaving the clause first (98.953)
   (r[instr.finally.dynamic], r[conv.error.precedence]). */
o = .t~new
r = o~m
o~wait
say 'got' r
exit
::class t
::method wait
::method m
  reply 'v'
  do
    nop
  finally
    do
      interpret 'return 5'
    catch syntax
      say 'return:' condition('O')~code
    end
    do
      interpret 'exit 5'
    catch syntax
      say 'exit:' condition('O')~code
    end
  end
