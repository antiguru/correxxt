/* USE ARG >name refuses with 98.995 a target that is not an uninitialised
   local variable: one EXPOSE or USE LOCAL bound to the object's pool, set or
   not, one already assigned, an empty stem of another name, and one an
   earlier reference bound to the object's pool. An unset local target, a
   USE LOCAL name, a dropped stem, and a second reference to an unset local
   variable bind. A second >stem. compares the stem with the name of the
   variable that owns the storage, however many references and internal
   calls lie between. */
box = .locker~new
do entry over .locker~methods(.locker)~allIndexes~sort
  if entry~left(3) \== "TRY" then iterate
  coin = "copper"
  drop tray.
  tray.1 = "tin"
  reference = >coin
  if entry~right(4) == "STEM" then reference = >tray.
  say entry~substr(4)~lower":" box~attempt(entry, reference)
end

say "the caller has" coin tray.1

say "-- twice in one routine"
say "simple, unset:" twice(>loose) loose
drop loose
loose = "set"
say "simple, set:" twice(>loose) loose
do state over "never used", "read", "dropped", "dropped tail", "set"
  drop bag.
  select case state
    when "read" then seen = bag.
    when "dropped tail" then do; bag.1 = 0; drop bag.1; end
    when "set" then bag.1 = "set"
    otherwise nop
  end
  say "stem," state":" twiceStem(>bag.) bag.1
end

say "-- through more calls"
do calls = 0 to 2
  do before = 0 to 2
    drop bag.
    say calls "between," before "times inside:" relay(>bag., calls, before) bag.1
  end
end
do before = 0 to 1
  drop bag. sack.
  sack. = bag.
  say "a stem of another name," before "times inside:" relay(>sack., 1, before)
end
exit

twice: procedure
  signal on syntax name refused
  use arg >held
  use arg >held
  held = "written"
  return "bound"

twiceStem: procedure
  signal on syntax name refused
  use arg >held.
  use arg >held.
  held.1 = "written"
  return "bound"

/* Hands its stem on through `calls` more calls. The last one has an internal
   routine that shares its variables take the stem `before` times, and then
   takes it itself. */
relay: procedure
  signal on syntax name refused
  use arg , calls, before
  if calls > 0 then do
    use arg >passed.
    return relay(>passed., calls - 1, before)
  end
  if before > 0 then call sharing arg(1), before
  use arg >passed.
  passed.1 = "written" calls before
  return "bound"
sharing:
  do arg(2)
    use arg >passed.
  end
  return

refused:
  return condition("O")~code

::class locker
::method init
  expose kept filled. missing hollow.
  kept = "kept"
  filled.1 = "filled"

::method attempt
  use strict arg entry, reference
  signal on syntax name refused
  return self~send(entry, reference, "plain", .stem~new("OTHER."), .stem~new("FRESH."))
refused:
  return condition("O")~code

/* EXPOSE */
::method tryExposedSet
  expose kept
  use arg >kept
  return "bound" kept
::method tryExposedUnset
  expose missing
  use arg >missing
  return "bound" missing
::method tryExposedDropped
  expose spent
  spent = 1
  drop spent
  use arg >spent
  return "bound" spent
::method tryExposedSetStem
  expose filled.
  use arg >filled.
  return "bound" filled.1
::method tryExposedUnsetStem
  expose hollow.
  use arg >hollow.
  return "bound" hollow.1
::method tryExposedTailStem
  expose filled.1
  use arg >filled.
  return "bound" filled.1

/* USE LOCAL */
::method tryPoolSet
  use local
  use arg >kept
  return "bound" kept
::method tryPoolUnset
  use local other
  use arg >missing
  return "bound" missing
::method tryPoolUnsetStem
  use local other
  use arg >hollow.
  return "bound" hollow.1
::method tryLocalNamed
  use local kept
  use arg >kept
  return "bound" kept
::method tryLocalNamedStem
  use local filled.
  use arg >filled.
  return "bound" filled.1

/* Variables of the method alone */
::method tryPlain
  use arg >fresh
  return "bound" fresh
::method tryPlainStem
  use arg >fresh.
  return "bound" fresh.1
::method tryAssigned
  fresh = "stale"
  use arg >fresh
  return "bound" fresh
::method tryAssignedDropped
  fresh = "stale"
  drop fresh
  use arg >fresh
  return "bound" fresh
::method tryTailStem
  fresh.7 = "stale"
  use arg >fresh.
  return "bound" fresh.1
::method tryDefaultStem
  fresh. = "stale"
  use arg >fresh.
  return "bound" fresh.1
::method tryDroppedStem
  fresh.7 = "stale"
  drop fresh.
  use arg >fresh.
  return "bound" fresh.1
::method tryDroppedTailStem
  fresh.7 = "stale"
  drop fresh.7
  use arg >fresh.
  return "bound" fresh.1
::method tryReadStem
  seen = fresh.7
  use arg >fresh.
  return "bound" fresh.1
::method tryOtherNameStem
  fresh. = vacant.
  use arg >fresh.
  return "bound" fresh.1

/* A target that the same clause or an earlier one set from an argument */
::method tryListed
  use arg , fresh
  use arg >fresh
  return "bound" fresh
::method tryListedOtherStem
  use arg , , fresh.
  use arg >fresh.
  return "bound" fresh.1
::method tryListedOwnNameStem
  use arg , , , fresh.
  use arg >fresh.
  return "bound" fresh.1
::method tryListedDroppedStem
  use arg , , fresh.
  drop fresh.
  use arg >fresh.
  return "bound" fresh.1
::method trySameClause
  return self~oneClause("plain", arg(1))
::method trySameClauseStem
  return self~oneClauseStem(arg(3), arg(1))
::method oneClause private
  use arg fresh, >fresh
  return "bound" fresh
::method oneClauseStem private
  use arg fresh., >fresh.
  return "bound" fresh.1

/* A reference of the wrong kind to a target that is set as well */
::method tryKind
  expose filled.
  use arg >filled.
  return "bound" filled.1
::method tryKindStem
  expose kept
  use arg >kept
  return "bound" kept

/* A reference to a variable of the object, taken twice */
::method tryPoolTwice
  expose missing
  return self~takeTwice(>missing)
::method tryPoolTwiceStem
  expose hollow.
  return self~takeTwiceStem(>hollow.)
::method tryPoolOnce
  expose kept
  return self~takeOnce(>kept)
::method takeOnce private
  use arg >once
  return "bound" once
::method takeTwice private
  use arg >once
  use arg >once
  return "bound" once
::method takeTwiceStem private
  use arg >once.
  use arg >once.
  return "bound" once.1
