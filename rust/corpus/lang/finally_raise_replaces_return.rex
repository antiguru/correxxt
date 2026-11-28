/* f10: r[instr.finally.replace]. */
say f()
exit
f: procedure
  signal on syntax
  do
    return "result"
  finally
    x = 1 / 0
  end
syntax:
  return "error" rc "instead of the result"
