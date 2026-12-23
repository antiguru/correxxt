/*----------------------------------------------------------------------------*/
/* logicalwrapper.cls: logical values that can be told from "1" and "0".      */
/*                                                                            */
/* Written for this crate from the package's documented behaviour;            */
/* its line numbers are its own (Deviation 89).                               */
/*----------------------------------------------------------------------------*/

/* An instance holds the string "1" or "0" and hands it every message it has  */
/* no method for. Each class has two instances, which ACTIVATE makes: it runs */
/* once for this class and once for every subclass.                           */
::class "LogicalWrapper" public inherit Comparable

::attribute true  class get
::attribute false class get

::method activate class
  expose true false
  self~activate:super
  true = self~new(1)
  false = self~new(0)

/* Only ACTIVATE makes instances, so an instance always is one of the two.    */
::method new class private
  forward class (super)

::method of class
  use strict arg logical
  if logical~isA(.LogicalWrapper) then logical = logical~value
  if \logical~isA(.String) then logical = logical~request('String')
  if logical \== 1, logical \== 0 then
    raise syntax 34.901 array (logical)
  if logical then return self~true
  return self~false

::method init
  expose logical
  use strict arg logical

::method value unguarded
  expose logical
  return logical

::method string unguarded
  expose logical
  return logical

::method makeString unguarded
  expose logical
  return logical

::method defaultName unguarded
  expose logical
  return logical

::method hashCode unguarded
  expose logical
  return logical~hashCode

/* The order of the strings, as the operators < and = of a string have it.    */
::method compareTo unguarded
  expose logical
  use strict arg other
  text = other~request('String')
  if .nil == text then raise syntax 88.909 array ('other')
  if logical = text then return 0
  if logical < text then return -1
  return 1

::method "=" unguarded
  use strict arg other
  return self~compareTo(other) = 0

::method "\=" unguarded
  use strict arg other
  return self~compareTo(other) \= 0

::method "<>" unguarded
  forward message "\="

::method "><" unguarded
  forward message "\="

::method "==" unguarded
  expose logical
  use strict arg other
  return logical == other

::method "\==" unguarded
  expose logical
  use strict arg other
  return logical \== other

/* The interpreter gives both arguments. A program that leaves one out gets    */
/* the error that the string raises, as on ooRexx, so they are not checked.    */
::method unknown unguarded
  expose logical
  use arg messageName, arguments
  forward to (logical) message (messageName) arguments (arguments)
