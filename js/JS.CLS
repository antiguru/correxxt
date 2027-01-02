/* The host chooses which objects and members this session may use. */
::class JS public
::method object class
  use strict arg name
  return .JSObject~new(jsReference(name))

-- A class message looks up one of the host's named objects. Object(name)
-- remains available for names like "new" or "request".
::method unknown class
  use strict arg name, args
  if args~size > 0 then raise syntax 93.902 array(0)
  pair = resolve(jsMembers(), name, "object")
  return self~object(pair[2])

-- A listener keeps the target alive until release. The JavaScript function
-- calls dispatch later, when the session can accept another message.
::method callback class
  use strict arg target, message, count = .nil
  return self~bind(target, message, count, .false, .false)

::method queuedCallback class
  use strict arg target, message, count = .nil
  return self~bind(target, message, count, .true, .false)

-- The host selects the fields. Only the event handle crosses into Rexx.
::method eventCallback class
  use strict arg target, message, queued = .false
  return self~bind(target, message, 1, queued, .true)

::method bind class private
  expose listeners
  use strict arg target, message, count, queued, event
  if \var("LISTENERS") then listeners = .directory~new
  id = jsBind(count, queued, event)
  listeners[id] = .array~of(target, message, event)
  return .JSCallback~new(id)

-- Keep the selected pair in a local before running arbitrary guest code.
-- Another activity may release the listener; the in-flight pair stays live.
::method dispatch class unguarded
  expose listeners
  use strict arg id, ...
  pair = listeners[id]
  args = arg(2, "A")
  if pair[3] then args[1] = .JSObject~new(args[1])
  pair[1]~sendWith(pair[2], args)
  if var("RESULT") then return result

::method release class
  expose listeners
  use strict arg id
  call jsUnbind id
  listeners~remove(id)

::class JSCallback
::attribute handle get
::method init
  expose handle
  use strict arg handle
::method release
  expose handle
  .JS~release(handle)

::class JSObject
::method release
  expose handle
  call jsRelease handle

::attribute handle get
::method init
  expose handle
  use strict arg handle

-- Rexx sends the upper-case message name. Keep the original spelling for
-- JavaScript and choose a setter only for an assignment message.
::method unknown
  expose handle members
  use strict arg name, args
  -- The host fixes the permitted names for the lifetime of a handle.
  if \var("MEMBERS") then members = jsMembers(handle)
  if name~right(1) == "=" then
    pair = resolve(members, name~left(name~length - 1), "set")
  else if args~size > 0 then
    pair = resolve(members, name, "call")
  else
    pair = resolve(members, name, "get call")
  return self~invoke(pair[1], pair[2], args)

::method get
  use strict arg name
  return self~invoke("get", name, .array~new)

::method set
  use strict arg name, value
  return self~invoke("set", name, .array~of(value))

::method call
  use strict arg name, ...
  return self~invoke("call", name, arg(2, "A"))

-- A scripting exit takes scalars. Keep holes, .nil, references and byte
-- strings distinct in the argument list, including an empty last string.
::method invoke private
  expose handle
  use strict arg op, name, args
  list = ""
  do i = 1 to args~size
    if i > 1 then list ||= ","
    value = args[i]
    select
      when \args~hasIndex(i) then list ||= "U"
      when value == .nil then list ||= "N"
      when value~isA(.JSObject) then list ||= "O" || value~handle
      when value~isA(.JSCallback) then list ||= "C" || value~handle
      when value~isA(.String) then list ||= "S" || value~c2x
      otherwise raise syntax 93.900 array("Expected a scalar or JS object")
    end
  end
  result = jsInvoke(handle, op, name, list)
  if result == .nil then return .nil
  if result~left(1) == "O" then return .JSObject~new(result~substr(2))
  return result~substr(2)

-- Reject ambiguous messages. In particular foo and Foo cannot both be
-- selected by FOO. An explicit get, set or call always uses the exact name.
::routine resolve
  use strict arg members, name, operations
  found = .nil
  do while members \== ""
    parse var members op actual members
    if operations~wordPos(op) == 0 then iterate
    if actual~upper \== name then iterate
    if found \== .nil then raise syntax 93.900 array("Ambiguous JS name" name)
    found = .array~of(op, actual)
  end
  if found == .nil then raise syntax 97.1 array("JS object", name)
  return found
