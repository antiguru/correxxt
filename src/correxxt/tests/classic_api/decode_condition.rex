t = .methodtester~new
sources = .list~of("height = 'wet' + 1", "raise failure (-9)", "raise error 'left'", -
  "raise error 255", "raise error 0", "raise error (-40)", "raise error 3", -
  "raise user jam description (7 * 6)", "raise user jam description (.array~of('top'))", -
  "raise user jam array ('tray', 2, 'front')", "raise notready description 'no paper'", -
  "raise user jam additional ('page 3') description 'stuck'")
do source over sources
  report = t~TestDecodeCondition(conditionOf(source))
  additional = report[5]
  if additional~isA(.array) then additional = 'array of' additional~items
  say report[1] '|' report[2] '|' report[3] '|' report[4] '|' additional '|' report[6]
end
exit
::requires 'METHODPackage.cls'
/* The condition object of what the source raises, in itself or in its caller. */
::routine conditionOf
  use strict arg source
  do
    .routine~new("snippet", source)~call
  catch met = any
    return met
  end
  return .nil
