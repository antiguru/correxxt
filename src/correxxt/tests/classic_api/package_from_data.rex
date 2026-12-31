t = .methodtester~new
name = "pantry-of-the-day.cls"
shelf = .array~of("say 'the pantry opens'", "::class jam public", "::method spread", "  return 'thick'")
pantry = t~TestLoadPackageFromData(name, shelf~makeString)
say pantry~class~id pantry~name pantry~publicClasses~items
drop pantry
toast = .array~of("return arg(1) .jam~new~spread", "::requires '"name"'")
do meal over "breakfast", "lunch", "supper"
  say .routine~new(meal, toast)~call(meal)
  call clutter 5000
end
again = t~TestLoadPackageFromData(name, "say 'a second pantry opens'")
say again~name again~publicClasses~items
cellar = t~TestLoadPackageFromData("cellar.cls", "say 'the cellar opens'; return 'dark'")
say cellar~name cellar~publicClasses~items
exit

/* Leaves objects that nothing holds, enough for a collection. */
clutter: procedure
  pile = .queue~new
  loop plate = 1 to arg(1)
    pile~queue(.mutableBuffer~new("plate" plate, 300))
  end
  return

::requires 'METHODPackage.cls'
