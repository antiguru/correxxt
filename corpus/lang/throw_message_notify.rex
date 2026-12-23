/* v02: r[instr.throw.threads]. */
m = .message~new(.t~new, "m")
m~notify(.w~new)
do
  m~send
catch c = user snd
  say "caught" m~completed m~hasError
end
signal on user snd
m2 = .message~new(.t~new, "m")
m2~notify(.w~new)
m2~send
exit
snd: say "trapped" m2~completed m2~hasError
::class t
::method m
  throw user snd
::class w inherit MessageNotification
::method messageComplete
  say "notified" arg(1)~hasError
