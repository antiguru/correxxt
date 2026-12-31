/* The trap a condition takes on its way out of nested blocks with FINALLY
   clauses is the one that took it first, though another trap would take it
   once that one is off (r[instr.finally.replace]). */
signal on any name general
signal on syntax name specific
do label street
  do label house
    do label room
      width = "wide" * 2
      say "not reached"
    finally
      say "left the room"
    end
  finally
    say "left the house"
  end
finally
  say "left the street"
end
say "not reached"
specific:
say "the SYNTAX trap has" condition("O")~code
width = "wide" * 2
say "not reached"
general:
say "the ANY trap has" condition("O")~code "from line" sigl
