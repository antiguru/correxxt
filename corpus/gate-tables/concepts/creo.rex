/* provide.xml `creo`: `new` runs KITE's INIT with both arguments, and that INIT
   forwards the first of them to TOY's. */
kite = .kite~new("orange", 12)
say 'name' kite~name
say 'colour' kite~colour
say 'reach' kite~reach

::class toy
::attribute colour get
::method init
  expose colour
  use strict arg colour
::method name
  return 'a toy'

::class kite subclass toy
::attribute reach get
::method init
  expose reach
  use strict arg shade, reach
  forward class (super) array (shade) continue
::method name
  return 'a kite for' self~colour 'skies'
