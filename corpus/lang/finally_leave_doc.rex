/* f01: r[instr.finally.runs]. */
do label packing
  loop crate = 1 to 3
    if crate = 2 then leave packing
    say crate "in"
  finally
    say crate "swept"
  end
  say "late"
finally
  say "locked"
end
say "home"
