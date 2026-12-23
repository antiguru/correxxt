/* e01-e13: r[instr.throw.number]. */
do v over .array~of("abc", "42.3.1", "-1", "42.30", "99.9999", "1e2", "1e999999999", "42.1234", "42.3e0", "-42.3", "+42", ".5", "", " 42.3", "4 2", "42.3", "40", "42.999", "40.0010", "4E1")
 call try v
end
call literal
exit
try: procedure
 signal on syntax name e
 throw syntax (arg(1)) description (seen())
e: say "["arg(1)"]" condition("o")~code condition("o")~thrown condition("o")~description
 return
seen: say " evaluated"; return "d"
literal: procedure
 signal on syntax name l
 throw syntax 42.3.1
l: say "literal" condition("o")~code
 return
