/* SetMixin and BagMixin: the set operations that Set and Bag take from them.
   Neither class is public. See spec/src/classes/set.md and bag.md, rules
   class.set.operand, class.set.operand.list, class.bag.operand and
   class.bag.operand.list; Deviation 125 is the List case of setList.

   A program can define one of these methods on a class that is no Set or Bag,
   so a method sends its receiver only the messages that its rule names. What
   the methods share is in the routines at the end, not in private methods that
   such a receiver lacks. */

::class "SetMixin"

/* r[class.set.putall] */
::method putAll
  if arg() = 0 then raise syntax 93.901 array (1)
  if arg() > 1 then raise syntax 93.902 array (1)
  members = setList(setAnswer(arg(1)))
  do i = 1 to setCount(members)
    member = setAsk(members, '[]', i)
    self~put(member)
  end
  return self

/* r[class.set.union] */
::method union
  if arg() = 0 then raise syntax 93.901 array (1)
  if arg() > 1 then raise syntax 93.902 array (1)
  copy = self~copy
  members = setList(setAnswer(arg(1)))
  do i = 1 to setCount(members)
    member = setAsk(members, '[]', i)
    -- read as the value of an IF (r[expr.logical.truth]), with `\`'s 34.901
    if \ ('' || copy~hasIndex(member)) then copy~put(member)
  end
  return copy

/* r[class.set.intersection] */
::method intersection
  if arg() = 0 then raise syntax 93.901 array (1)
  if arg() > 1 then raise syntax 93.902 array (1)
  new = self~class~new
  members = setList(setAnswer(arg(1)))
  do i = 1 to setCount(members)
    member = setAsk(members, '[]', i)
    if self~hasIndex(member) then new~put(member)
  end
  return new

/* r[class.set.xor] */
::method xor
  if arg() = 0 then raise syntax 93.901 array (1)
  if arg() > 1 then raise syntax 93.902 array (1)
  copy = self~copy
  members = setList(setAnswer(arg(1)))
  do i = 1 to setCount(members)
    member = setAsk(members, '[]', i)
    if self~hasIndex(member) then copy~remove(member)
    else copy~put(member)
  end
  return copy

/* r[class.set.subset]: allItems is sent to the argument whatever it is. */
::method subset
  if arg() = 0 then raise syntax 93.901 array (1)
  if arg() > 1 then raise syntax 93.902 array (1)
  copy = self~copy
  members = setList(setAsk(arg(1), 'allItems'))
  do i = 1 to setCount(members)
    member = setAsk(members, '[]', i)
    copy~remove(member)
  end
  return copy~isEmpty

::class "BagMixin"

/* r[class.bag.putall] */
::method putAll
  if arg() = 0 then raise syntax 93.901 array (1)
  if arg() > 1 then raise syntax 93.902 array (1)
  members = setList(setAnswer(arg(1)))
  do i = 1 to setCount(members)
    member = setAsk(members, '[]', i)
    self~put(member)
  end
  return self

/* r[class.bag.union] */
::method union
  if arg() = 0 then raise syntax 93.901 array (1)
  if arg() > 1 then raise syntax 93.902 array (1)
  copy = self~copy
  members = setList(setAnswer(arg(1)))
  do i = 1 to setCount(members)
    member = setAsk(members, '[]', i)
    copy~put(member)
  end
  return copy

/* r[class.bag.difference] */
::method difference
  if arg() = 0 then raise syntax 93.901 array (1)
  if arg() > 1 then raise syntax 93.902 array (1)
  copy = self~copy
  members = setList(setAnswer(arg(1)))
  do i = 1 to setCount(members)
    member = setAsk(members, '[]', i)
    copy~remove(member)
  end
  return copy

/* r[class.bag.intersection] */
::method intersection
  if arg() = 0 then raise syntax 93.901 array (1)
  if arg() > 1 then raise syntax 93.902 array (1)
  new = self~class~new
  copy = self~copy
  members = setList(setAnswer(arg(1)))
  do i = 1 to setCount(members)
    member = setAsk(members, '[]', i)
    if copy~hasIndex(member) then do
      new~put(member)
      copy~remove(member)
    end
  end
  return new

/* r[class.bag.xor] */
::method xor
  if arg() = 0 then raise syntax 93.901 array (1)
  if arg() > 1 then raise syntax 93.902 array (1)
  copy = self~copy
  new = self~class~new
  members = setList(setAnswer(arg(1)))
  do i = 1 to setCount(members)
    member = setAsk(members, '[]', i)
    if copy~hasIndex(member) then copy~remove(member)
    else new~put(member)
  end
  copy~putAll(new)
  return copy

/* r[class.bag.subset] */
::method subset
  if arg() = 0 then raise syntax 93.901 array (1)
  if arg() > 1 then raise syntax 93.902 array (1)
  copy = self~copy
  members = setList(setAnswer(arg(1)))
  do i = 1 to setCount(members)
    member = setAsk(members, '[]', i)
    copy~remove(member)
  end
  return copy~isEmpty

/* Sends the message NAME to OBJ, with ARG as its argument when one is given.
   An object that does not understand it raises SYNTAX 93.948, the error of an
   argument that is not a collection (r:class.set.operand,
   r:class.set.operand.list, r:class.bag.operand, r:class.bag.operand.list). */
::routine setAsk
  use arg obj, name
  signal on nomethod name missing
  if arg() > 2 then return obj~send(name, arg(3))
  return obj~send(name)
missing:
  raise syntax 93.948 array (1, 'Collection')

/* The answer of allItems or makeArray of OTHER, chosen by what isA with the
   class Collection answers, read as the value of an IF is
   (r:class.set.operand, r:class.bag.operand). */
::routine setAnswer
  use arg other
  if other~isA(.collection) then return setAsk(other, 'allItems')
  return setAsk(other, 'makeArray')

/* The object that holds at the positions from 1 the members that ANSWER, the
   answer of allItems or makeArray, stands for: ANSWER, or an Array of all the
   items of a List (r:class.set.operand.list, r:class.bag.operand.list). */
::routine setList
  use arg answer
  if \ answer~isA(.list) then return answer
  members = .array~new
  do member over answer
    members~append(member)
  end
  return members

/* The number of members of MEMBERS, by its answer to items. */
::routine setCount
  use arg members
  n = setAsk(members, 'items')
  -- r[class.set.operand.list], r[class.bag.operand.list]: an answer that is
  -- not a String, .nil among them, is not a count
  if \ n~isA:.Object(.String) then raise syntax 93.948 array (1, 'Collection')
  return n
