t = .methodtester~new
name = "pantry-of-the-day.cls"
shelf = .array~of("say 'the pantry opens'", "::class jam public", "::method spread", "  return 'thick'")
pantry = t~TestLoadPackageFromData(name, shelf~makeString)
say pantry~class~id pantry~name pantry~publicClasses~items
drop pantry
toast = .array~of("return .jam~new~spread", "::requires '"name"'")
say "toast" .routine~new("breakfast", toast)~call
-- enough garbage for a collection
do 100
  crumbs = .array~new(100)~fill(copies("crumb", 20))
end
drop crumbs
say "toast again" .routine~new("supper", toast)~call
again = t~TestLoadPackageFromData(name, "say 'a second pantry opens'")
say again~name again~publicClasses~items
cellar = t~TestLoadPackageFromData("cellar.cls", "say 'the cellar opens'; return 'dark'")
say cellar~name cellar~publicClasses~items
::requires 'METHODPackage.cls'
