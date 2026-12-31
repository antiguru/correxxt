/* A condition thrown below a native call keeps that call's level in its
   traceback: r[instr.throw.propagation]. */
bell = .tower~new
do way over .array~of("byRoutine", "byChecked", "byMessage", "byBoth")
  say way
  do
    say "  answered" bell~send(way)
  catch alarm = user tolled
    call levels alarm
  end
end
signal on user tolled
say "  answered" bell~byBoth
exit
tolled:
say "a trap"
call levels condition("O")
exit

/* The lines of the traceback, a level with no line by its method's name, and
   the kinds of the frames. */
levels: procedure
  use strict arg alarm
  do level over alarm~traceback
    parse var level line "*-*" clause
    if line = "" then parse var clause '"' clause '"'
    say " " line~strip clause~strip
  end
  kinds = "  position" alarm~position "frames"
  do frame over alarm~stackFrames
    kinds = kinds frame~type
  end
  say kinds
  return

::routine toll
  use strict arg hour
  if hour > 12 then
    throw user tolled description "no such hour"
  return hour "strokes"

::class tower
::method TestCallRoutine external "LIBRARY orxmethod"
::method TestCallRoutineCondition external "LIBRARY orxmethod"
::method TestSendMessage0 external "LIBRARY orxmethod"
::method strike
  return toll(13)
::method strikeBelow
  return self~TestCallRoutine(.context~package~findRoutine("toll"), .array~of(14))
::method byRoutine
  return self~TestCallRoutine(.context~package~findRoutine("toll"), .array~of(15))
::method byChecked
  return self~TestCallRoutineCondition(.context~package~findRoutine("toll"), .array~of(16))
::method byMessage
  return self~TestSendMessage0(self, "STRIKE")
::method byBoth
  return self~TestSendMessage0(self, "STRIKEBELOW")
