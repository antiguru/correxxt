/* r02: r[instr.finally.trace]. */
trace a
do light over "amber", "violet"
  select case light
    when "red" then say "stop"
    when "amber", "yellow" then do
      say "slow down"
    end
    otherwise
      say "guess"
  catch syntax, notready
    say "not reached"
  finally
    say "past the light"
  end
end
trace off
say "done"
