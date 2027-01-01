/* Properties, Validate, ArgUtil and Singleton.
   Properties: r[class.properties.*], Validate: r[class.validate.*],
   Singleton: r[class.singleton.*]. */

::class "ArgUtil" public
/* No members: r[class.index.hierarchy] keeps `.ArgUtil` in `.environment`. */

::class "Singleton" public mixinclass Class

/* r[class.singleton.new]: the first `new` makes the object, `copy` answers it
   (r[class.singleton.copy]), every later `new` answers it. */
::method new
  expose single
  if var('single') then return single
  self~define('COPY', 'return self')
  forward class (super) arguments (arg(1, 'A')) continue
  single = result
  return single

::class "Properties" public subclass Directory

/* r[class.properties.put]: `put(value, name)`. Two arguments exactly, the
   value read as a string, then the name as a directory reads it. */
::method put
  n = arg()
  do while n > 0
    if arg(n, 'E') then leave
    n = n - 1
  end
  if n < 2 then raise syntax 93.901 array (2)
  if n > 2 then raise syntax 93.902 array (2)
  if \arg(1, 'E') then raise syntax 93.903 array (1)
  text = propertyText(arg(1))
  if .nil == text then raise syntax 93.938 array (1)
  self~put:super(text, arg(2))

/* r[class.properties.put]: `[name] = value` is `put(value, name)`. */
::method '[]='
  forward message 'PUT' class (.properties)

/* r[class.properties.put]: the value is the second argument of setProperty. */
::method setProperty
  n = arg()
  do while n > 0
    if arg(n, 'E') then leave
    n = n - 1
  end
  if n < 2 then raise syntax 93.901 array (2)
  if n > 2 then raise syntax 93.902 array (2)
  if \arg(1, 'E') then raise syntax 93.903 array (1)
  text = propertyText(arg(2))
  if .nil == text then raise syntax 93.938 array (2)
  self~put:super(text, arg(1))

/* r[class.properties.getproperty] */
::method getProperty
  n = arg()
  do while n > 0
    if arg(n, 'E') then leave
    n = n - 1
  end
  if n < 1 then raise syntax 93.901 array (1)
  if n > 2 then raise syntax 93.902 array (2)
  if \arg(1, 'E') then raise syntax 93.903 array (1)
  item = self~at(arg(1))
  if item \== .nil then return item
  if arg(2, 'E') then return arg(2)
  return .nil

/* r[class.properties.getlogical] */
::method getLogical
  forward message 'GETPROPERTY' continue
  found = result
  select case propertyText(found, 1)
    when '1', 'true' then return .true
    when '0', 'false' then return .false
    otherwise raise syntax 34.904 array (found)
  end

/* r[class.properties.getwhole] */
::method getWhole
  numeric digits 9
  forward message 'GETPROPERTY' continue
  value = result
  text = propertyText(value, 1)
  if .nil \== text then do
    if datatype(text, 'W') then return text
  end
  raise syntax 26.901 array (value)

/* r[class.properties.setlogical] */
::method setLogical
  n = arg()
  do while n > 0
    if arg(n, 'E') then leave
    n = n - 1
  end
  if n < 2 then raise syntax 93.901 array (2)
  if n > 2 then raise syntax 93.902 array (2)
  if \arg(1, 'E') then raise syntax 93.903 array (1)
  value = arg(2)
  text = propertyText(value, 1)
  if .nil == text then raise syntax 34.901 array (value)
  if \datatype(text, 'O') then raise syntax 34.901 array (value)
  if text then flag = 'true'
  else flag = 'false'
  self~setProperty(arg(1), flag)

/* r[class.properties.setwhole] */
::method setWhole
  numeric digits 9
  n = arg()
  do while n > 0
    if arg(n, 'E') then leave
    n = n - 1
  end
  if n < 2 then raise syntax 93.901 array (2)
  if n > 2 then raise syntax 93.902 array (2)
  if \arg(1, 'E') then raise syntax 93.903 array (1)
  value = arg(2)
  text = propertyText(value, 1)
  if .nil == text then raise syntax 93.905 array (2, value)
  if \datatype(text, 'W') then raise syntax 93.905 array (2, value)
  self~setProperty(arg(1), text)

/* r[class.properties.load.class] */
::method load class
  n = arg()
  do while n > 0
    if arg(n, 'E') then leave
    n = n - 1
  end
  if n < 1 then raise syntax 93.901 array (1)
  if n > 1 then raise syntax 93.902 array (1)
  properties = .properties~new
  properties~load(arg(1))
  return properties

/* r[class.properties.load.format], r[class.properties.load] */
::method load
  n = arg()
  do while n > 0
    if arg(n, 'E') then leave
    n = n - 1
  end
  if n < 1 then raise syntax 93.901 array (1)
  if n > 1 then raise syntax 93.902 array (1)
  source = arg(1)
  path = propertyPath(source, 'LINEIN')
  if .nil \== path then do
    stream = .stream~new(path)
    self~load(stream)
    stream~close
    return
  end
  blanks = ' ' || '09'x
  signal on notready name finished
  do forever
    line = source~linein
    first = verify(line, blanks)
    if first == 0 then iterate
    if substr(line, first, 2) == '--' then iterate
    equals = pos('=', line)
    if equals == 0 then do
      before = line
      value = ''
    end
    else do
      before = left(line, equals - 1)
      value = substr(line, equals + 1)
    end
    start = verify(before, blanks)
    if start == 0 then name = ''
    else do
      finish = length(before) - verify(reverse(before), blanks) + 1
      name = substr(before, start, finish - start + 1)
    end
    self~put(value, name)
  end
finished:
  return

/* r[class.properties.save] */
::method save
  n = arg()
  do while n > 0
    if arg(n, 'E') then leave
    n = n - 1
  end
  if n < 1 then raise syntax 93.901 array (1)
  if n > 1 then raise syntax 93.902 array (1)
  target = arg(1)
  path = propertyPath(target, 'LINEOUT')
  if .nil \== path then do
    stream = .stream~new(path)
    stream~open('write replace')
    self~save(stream)
    stream~close
    return
  end
  entries = self~supplier
  do while entries~available
    item = entries~item
    if \item~isInstanceOf:.Object(.string) then do
      text = item~request('STRING')
      if \text~isInstanceOf:.Object(.string) then text = item~string
      item = text
    end
    target~lineout(entries~index || '=' || item)
    entries~next
  end

::class "Validate" public

/* Each check hands its arguments to `!run`, which counts them first
   (r[class.validate.arguments]), reads `digits`
   (r[class.validate.digits]) and then judges the value. */
::method classType class
  self~!run('classType', arg(1, 'A'))
::method length class
  self~!run('length', arg(1, 'A'))
::method logical class
  self~!run('logical', arg(1, 'A'))
::method nonNegativeNumber class
  self~!run('nonNegativeNumber', arg(1, 'A'))
::method nonNegativeWholeNumber class
  self~!run('nonNegativeWholeNumber', arg(1, 'A'))
::method number class
  self~!run('number', arg(1, 'A'))
::method numberRange class
  self~!run('numberRange', arg(1, 'A'))
::method position class
  self~!run('position', arg(1, 'A'))
::method positiveNumber class
  self~!run('positiveNumber', arg(1, 'A'))
::method positiveWholeNumber class
  self~!run('positiveWholeNumber', arg(1, 'A'))
::method requestClassType class
  /* The usual three present arguments need no Array copy or generic dispatch.
     Keep the old helper for all omissions and excess arguments. */
  /* Inherited methods retain their dynamic private-helper send. */
  if .Validate \== self then return self~!run('requestClassType', arg(1, 'A'))
  if arg() \== 3 then return self~!run('requestClassType', arg(1, 'A'))
  if \arg(1, 'E') | \arg(2, 'E') | \arg(3, 'E') then
    return self~!run('requestClassType', arg(1, 'A'))
  /* Keep the conversion below in sync with the requestClassType branch of !run. */
  use arg name, value, class
  id = class~id
  answer = value~request(id)
  if \ ('' || answer~isA(class)) then raise syntax 93.978 array (name, id, value)
  return answer
::method wholeNumber class
  self~!run('wholeNumber', arg(1, 'A'))
::method wholeNumberRange class
  self~!run('wholeNumberRange', arg(1, 'A'))

::method '!run' class private
  use arg kind, args
  select
    when kind == 'number' | kind == 'logical' then do
      least = 2; most = 2
    end
    when kind == 'classType' | kind == 'requestClassType' then do
      least = 3; most = 3
    end
    when kind == 'numberRange' | kind == 'wholeNumberRange' then do
      least = 4; most = 5
    end
    otherwise do
      least = 2; most = 3
    end
  end
  n = args~size
  do while n > 0
    if args~hasIndex(n) then leave
    n = n - 1
  end
  if n < least then raise syntax 93.901 array (least)
  if n > most then raise syntax 93.902 array (most)
  do i = 1 to n
    if \args~hasIndex(i) then raise syntax 93.903 array (i)
  end
  name = args[1]
  value = args[2]
  if kind == 'logical' then do
    text = self~!text(value)
    if text == '1' | text == '0' then return
    raise syntax 88.927 array (name, value)
  end
  if kind == 'classType' then do
    class = args[3]
    -- read as the value of an IF (r[expr.logical.truth]), with `\`'s 34.901
    if \ ('' || value~isA(class)) then raise syntax 88.914 array (name, class~id)
    return
  end
  if kind == 'requestClassType' then do
    class = args[3]
    id = class~id
    answer = value~request(id)
    if \ ('' || answer~isA(class)) then raise syntax 93.978 array (name, id, value)
    return answer
  end
  /* The number checks. */
  if kind == 'numberRange' | kind == 'wholeNumberRange' then digitsAt = 5
  else digitsAt = 3
  if kind == 'position' | kind == 'length' then digits = .rexxinfo~internalDigits
  else digits = 9
  numeric digits 9
  if kind \== 'number' & args~hasIndex(digitsAt) then do
    given = args[digitsAt]
    text = self~!text(given)
    if text == .nil then raise syntax 26.5 additional (.array~of(given))
    if \text~datatype('W') then raise syntax 26.5 additional (.array~of(text))
    if text < 1 | text > 999999999 then raise syntax 26.5 additional (.array~of(text))
    digits = text
  end
  numeric digits digits
  op = ''
  whole = 0
  select
    when kind == 'number' then code = 88.902
    when kind == 'positiveNumber' then do
      code = 88.926; op = '>'
    end
    when kind == 'nonNegativeNumber' then do
      code = 88.925; op = '>='
    end
    when kind == 'wholeNumber' then do
      code = 88.903; whole = 1
    end
    when kind == 'positiveWholeNumber' then do
      code = 88.905; whole = 1; op = '>'
    end
    when kind == 'nonNegativeWholeNumber' then do
      code = 88.904; whole = 1; op = '>='
    end
    when kind == 'position' then do
      code = 88.912; whole = 1; op = '>'
    end
    when kind == 'length' then do
      code = 88.911; whole = 1; op = '>='
    end
    when kind == 'numberRange' then do
      code = 88.907; op = 'range'
    end
    otherwise do
      code = 88.907; whole = 1; op = 'range'
    end
  end
  if op == 'range' then extra = .array~of(name, args[3], args[4], value)
  else extra = .array~of(name, value)
  text = self~!text(value)
  ok = text \== .nil
  if ok then do
    if whole then ok = datatype(text, 'W')
    else ok = datatype(text, 'N')
  end
  if \ok then raise syntax (code) additional (extra)
  select
    when op == '>' then ok = (text > 0)
    when op == '>=' then ok = (text >= 0)
    when op == 'range' then do
      lowText = self~!text(args[3])
      highText = self~!text(args[4])
      if lowText == .nil | highText == .nil then raise syntax (code) additional (extra)
      ok = (text >= lowText)
      if ok then ok = (text <= highText)
    end
    otherwise return
  end
  if \ok then raise syntax (code) additional (extra)
  return

/* A value read as a string, r[conv.string.object]: an instance of String
   by its own characters, any other object by `request` with STRING and, when
   that does not answer a string, by `string`; `.nil` when neither does. */
::method '!text' class private
  use arg object
  if .nil == object then return .nil
  if object~isInstanceOf:.Object(.string) then return object~makeString:.string
  text = object~request('STRING')
  if text~isInstanceOf:.Object(.string) then return text~makeString:.string
  text = object~string
  if text~isInstanceOf:.Object(.string) then return text~makeString:.string
  return .nil

::routine propertyText
  use arg value, typed = 0
  if .nil == value then return .nil
  if value~isInstanceOf:.object(.string) then return value~makeString:.string
  value~request('STRING')
  if var('RESULT') then
    if result~isInstanceOf:.object(.string) then return result~makeString:.string
  if typed then do
    value~string
    if var('RESULT') then
      if result~isInstanceOf:.object(.string) then return result~makeString:.string
  end
  return .nil

/* File and String supply filenames. Other objects with the requested line
   method are used directly, at their current position when they are streams
   (r[class.properties.deviation.183]). */
::routine propertyPath
  use arg object, lineMethod
  if object~isInstanceOf:.object(.file) then return object~string
  if object~isInstanceOf:.object(.string) then return object~makeString:.string
  if object~isInstanceOf:.object(.stream) then return .nil
  if object~hasMethod:.object(lineMethod) then return .nil
  return propertyText(object)
