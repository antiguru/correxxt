/* A RAISE with each ending: as the routine's only clause, in a routine with a
   trap for it, passed on by that trap, and in an internal routine. */
t = .methodtester~new
signal on user flood name again
do ending over "", "additional ('north')", "return 'sandbags'", "exit 'evacuated'"
  say "ending" "["ending"]"
  clause = "raise user flood description 'rising'" ending
  call attempt "alone", clause
  call attempt "own trap", "signal on user flood;" clause"; flood: return 'taken'"
  call attempt "passed on", .array~of("signal on user flood", "call upstream", -
    "return 'dry'", "flood: raise propagate", "::routine upstream", clause)
  call attempt "internal", .array~of("call upstream", "return 'dry'", "upstream: procedure", clause)
end
signal off user flood

/* The condition objects of a native routine and of a Rexx one. */
own = .array~of("height = 'wet'", "return height + 1")
do r over .context~package~findRoutine("ONEINTARG"), .routine~new("gauge", own)
  c = t~TestCallRoutineConditionObject(r, .array~of("deep"))
  say c~condition c~code "with" c~stackFrames~items "frames"
  do with index depth item f over c~stackFrames
    kind = f~type
    if .nil \== f~line then kind = kind "at" f~line
    if f~context == .nil then kind = kind "without a context"
    if f~executable == r then kind = kind "of the routine"
    say " " depth kind
  end
end
say "the Rexx one is at" c~position "of" c~program

x = 'mine'
r = .context~package~findRoutine("CALLERVARIABLES")
report = t~TestCallRoutine(r, .array~of("X"))
say 'variables:' report[1] report[2] report[3] report[4] report[5] report[6] report[7] x
signal on syntax
say 1 + 'b'
again:
say 'raised again in the caller'
exit
syntax:
say 'syntax:' condition('o')~position condition('o')~stackFrames~items
exit

/* Runs the source from native code and shows what is kept of its condition. */
attempt:
  report = t~TestCallRoutineCondition(.routine~new("gauge", arg(2)), .array~new)
  say " " arg(1)": result" report[1] "raised" report[2] report[3] "/" report[4] "/" report[5]
  return

::requires 'METHODPackage.cls'
::routine oneIntArg EXTERNAL "LIBRARY orxfunction TestOneIntArg"
::routine callerVariables EXTERNAL "LIBRARY orxfunction TestCallerVariables"
