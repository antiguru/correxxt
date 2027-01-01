/* The host chooses which objects and members this session may use. */
::class JS public
::method object class
  use strict arg name
  return .JSObject~new(jsReference(name))

-- A listener keeps the target alive until release. The JavaScript function
-- calls dispatch later, when the session can accept another message.
::method callback class
  expose listeners
  use strict arg target, message, count = .nil
  if \var("LISTENERS") then listeners = .directory~new
  id = jsBind(count)
  listeners[id] = .array~of(target, message)
  return .JSCallback~new(id)

-- Keep the selected pair in a local before running arbitrary guest code.
-- Another activity may release the listener; the in-flight pair stays live.
::method dispatch class unguarded
  expose listeners
  use strict arg id, ...
  pair = listeners[id]
  pair[1]~sendWith(pair[2], arg(2, "A"))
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
::attribute handle get
::method init
  expose handle
  use strict arg handle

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
