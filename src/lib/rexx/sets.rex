/* SetMixin and BagMixin: the set operations that Set and Bag take from them.
   Neither class is public. See spec/src/classes/set.md and bag.md, rules
   class.set.operand, class.set.operand.list, class.bag.operand and
   class.bag.operand.list; Deviation 125 is the List case of the walk. */

::class "SetMixin"

/* Sends the message NAME to OBJ, with ARG as its argument when one is given.
   An object that does not understand it raises SYNTAX 93.948, the error of an
   argument that is not a collection (r:class.set.operand,
   r:class.set.operand.list). */
::method correxxt_ask private
  use arg obj, name
  signal on nomethod name missing
  if arg() > 2 then return obj~send(name, arg(3))
  return obj~send(name)
missing:
  raise syntax 93.948 array (1, 'Collection')

/* Visits the members of ANSWER, the answer of allItems or makeArray, in the
   order of r:class.set.operand.list, by sending STEP to the receiver with
   each member and the two objects A and B. A List answer gives all its
   items; any other answer is read by items and then [] for the positions 1
   up to the number items answered. */
::method correxxt_walk private
  use arg answer, step, a, b
  if answer~isA(.list) then do
    do member over answer
      self~send(step, member, a, b)
    end
    return
  end
  n = self~correxxt_ask(answer, 'items')
  -- r[class.set.operand.list]: an answer that is not a String, .nil among
  -- them, is not a count
  if \n~isA:.Object(.String) then raise syntax 93.948 array (1, 'Collection')
  do i = 1 to n
    self~send(step, self~correxxt_ask(answer, '[]', i), a, b)
  end

/* The answer of allItems or makeArray of OTHER, chosen by what isA with the
   class Collection answers, read as the value of an IF is
   (r:class.set.operand). */
::method correxxt_read private
  use arg other
  if other~isA(.collection) then return self~correxxt_ask(other, 'allItems')
  return self~correxxt_ask(other, 'makeArray')

/* r[class.set.putall] */
::method putAll
  if arg() = 0 then raise syntax 93.901 array (1)
  if arg() > 1 then raise syntax 93.902 array (1)
  self~correxxt_walk(self~correxxt_read(arg(1)), 'correxxt_put')
  return self

::method correxxt_put private
  use arg member
  self~put(member)

/* r[class.set.union] */
::method union
  if arg() = 0 then raise syntax 93.901 array (1)
  if arg() > 1 then raise syntax 93.902 array (1)
  copy = self~copy
  self~correxxt_walk(self~correxxt_read(arg(1)), 'correxxt_union', copy)
  return copy

::method correxxt_union private
  use arg member, copy
  -- read as the value of an IF (r[expr.logical.truth]), with `\`'s 34.901
  if \ ('' || copy~hasIndex(member)) then copy~put(member)

/* r[class.set.intersection] */
::method intersection
  if arg() = 0 then raise syntax 93.901 array (1)
  if arg() > 1 then raise syntax 93.902 array (1)
  new = self~class~new
  self~correxxt_walk(self~correxxt_read(arg(1)), 'correxxt_intersection', new)
  return new

::method correxxt_intersection private
  use arg member, new
  if self~hasIndex(member) then new~put(member)

/* r[class.set.xor] */
::method xor
  if arg() = 0 then raise syntax 93.901 array (1)
  if arg() > 1 then raise syntax 93.902 array (1)
  copy = self~copy
  self~correxxt_walk(self~correxxt_read(arg(1)), 'correxxt_xor', copy)
  return copy

::method correxxt_xor private
  use arg member, copy
  if self~hasIndex(member) then copy~remove(member)
  else copy~put(member)

/* r[class.set.subset]: allItems is sent to the argument whatever it is. */
::method subset
  if arg() = 0 then raise syntax 93.901 array (1)
  if arg() > 1 then raise syntax 93.902 array (1)
  copy = self~copy
  self~correxxt_walk(self~correxxt_ask(arg(1), 'allItems'), 'correxxt_subset', copy)
  return copy~isEmpty

::method correxxt_subset private
  use arg member, copy
  copy~remove(member)

::class "BagMixin"

/* Sends the message NAME to OBJ, with ARG as its argument when one is given.
   An object that does not understand it raises SYNTAX 93.948, the error of an
   argument that is not a collection (r:class.bag.operand,
   r:class.bag.operand.list). */
::method correxxt_ask private
  use arg obj, name
  signal on nomethod name missing
  if arg() > 2 then return obj~send(name, arg(3))
  return obj~send(name)
missing:
  raise syntax 93.948 array (1, 'Collection')

/* Visits the members of ANSWER, the answer of allItems or makeArray, in the
   order of r:class.bag.operand.list, by sending STEP to the receiver with
   each member and the two objects A and B. A List answer gives all its
   items; any other answer is read by items and then [] for the positions 1
   up to the number items answered. */
::method correxxt_walk private
  use arg answer, step, a, b
  if answer~isA(.list) then do
    do member over answer
      self~send(step, member, a, b)
    end
    return
  end
  n = self~correxxt_ask(answer, 'items')
  -- r[class.bag.operand.list]: an answer that is not a String, .nil among
  -- them, is not a count
  if \n~isA:.Object(.String) then raise syntax 93.948 array (1, 'Collection')
  do i = 1 to n
    self~send(step, self~correxxt_ask(answer, '[]', i), a, b)
  end

/* The answer of allItems or makeArray of OTHER, chosen by what isA with the
   class Collection answers, read as the value of an IF is
   (r:class.bag.operand). */
::method correxxt_read private
  use arg other
  if other~isA(.collection) then return self~correxxt_ask(other, 'allItems')
  return self~correxxt_ask(other, 'makeArray')

/* r[class.bag.putall] */
::method putAll
  if arg() = 0 then raise syntax 93.901 array (1)
  if arg() > 1 then raise syntax 93.902 array (1)
  self~correxxt_walk(self~correxxt_read(arg(1)), 'correxxt_put')
  return self

::method correxxt_put private
  use arg member
  self~put(member)

/* r[class.bag.union] */
::method union
  if arg() = 0 then raise syntax 93.901 array (1)
  if arg() > 1 then raise syntax 93.902 array (1)
  copy = self~copy
  self~correxxt_walk(self~correxxt_read(arg(1)), 'correxxt_union', copy)
  return copy

::method correxxt_union private
  use arg member, copy
  copy~put(member)

/* r[class.bag.difference] */
::method difference
  if arg() = 0 then raise syntax 93.901 array (1)
  if arg() > 1 then raise syntax 93.902 array (1)
  copy = self~copy
  self~correxxt_walk(self~correxxt_read(arg(1)), 'correxxt_difference', copy)
  return copy

::method correxxt_difference private
  use arg member, copy
  copy~remove(member)

/* r[class.bag.intersection] */
::method intersection
  if arg() = 0 then raise syntax 93.901 array (1)
  if arg() > 1 then raise syntax 93.902 array (1)
  new = self~class~new
  copy = self~copy
  self~correxxt_walk(self~correxxt_read(arg(1)), 'correxxt_intersection', copy, new)
  return new

::method correxxt_intersection private
  use arg member, copy, new
  if copy~hasIndex(member) then do
    new~put(member)
    copy~remove(member)
  end

/* r[class.bag.xor] */
::method xor
  if arg() = 0 then raise syntax 93.901 array (1)
  if arg() > 1 then raise syntax 93.902 array (1)
  copy = self~copy
  new = self~class~new
  self~correxxt_walk(self~correxxt_read(arg(1)), 'correxxt_xor', copy, new)
  copy~putAll(new)
  return copy

::method correxxt_xor private
  use arg member, copy, new
  if copy~hasIndex(member) then copy~remove(member)
  else new~put(member)

/* r[class.bag.subset] */
::method subset
  if arg() = 0 then raise syntax 93.901 array (1)
  if arg() > 1 then raise syntax 93.902 array (1)
  copy = self~copy
  self~correxxt_walk(self~correxxt_read(arg(1)), 'correxxt_subset', copy)
  return copy~isEmpty

::method correxxt_subset private
  use arg member, copy
  copy~remove(member)
