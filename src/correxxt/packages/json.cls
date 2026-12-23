/*----------------------------------------------------------------------------*/
/* json.cls: JSON text to and from Rexx objects, and an XML form of both.     */
/*                                                                            */
/* Written for this crate from the package's documented behaviour and         */
/* RFC 8259; its line numbers are its own (Deviation 89).                     */
/*----------------------------------------------------------------------------*/

::requires "logicalwrapper.cls"


/*----------------------------------------------------------------------------*/
/* The public face: a class method makes an instance where it needs one.      */
/*----------------------------------------------------------------------------*/
::class "JSON" public

::method true class unguarded
  return .JsonBoolean~true

::method false class unguarded
  return .JsonBoolean~false

::method fromJSON class unguarded
  forward to (self~new)

::method toJSON class unguarded
  forward to (self~new)

::method fromJsonFile class unguarded
  use strict arg file
  stream = .Stream~new(file)
  stream~open('read shared')
  text = stream~charIn(1, stream~chars)
  stream~close
  return self~new~fromJSON(text)

::method toJsonFile class unguarded
  use strict arg file, object, legible = .false
  call writeFile file, self~new~toJSON(object, legible)

::method jsonToXml class unguarded
  use strict arg object, schema = 'xsd'
  return .JsonXmlEmitter~new(schema)~emit(object)

::method jsonToXmlFile class unguarded
  use strict arg object, file, schema = 'xsd'
  call writeFile file, self~jsonToXml(object, schema)

::method init
  use strict arg
  self~init:super

::method fromJSON unguarded
  use strict arg text
  /* What is no string is refused as an object without the method is.          */
  if \text~isA(.String) then raise syntax 97.1 array (text, 'JSONTEXT')
  return document(text)

::method toJSON unguarded
  use strict arg object, legible = .false
  if \datatype(legible, 'O') then
    raise syntax 88.927 array ('legible', legible)
  buffer = .MutableBuffer~new
  if legible then call encode buffer, object, .endOfLine
  else call encode buffer, object, ''
  return buffer~string

::method parseXml unguarded
  use strict arg input
  if input~isA(.Array) then input = input~makeString('L', '0a'x)
  if \input~isA(.String) then raise syntax 93.961 array ('input')
  return .JsonXmlParser~new~parse(input)

::method parseXmlFile unguarded
  use strict arg file
  stream = .Stream~new(file)
  if stream~open('read shared') \== 'READY:' then
    raise syntax 98.999 array (file)
  text = stream~charIn(1, stream~chars)
  stream~close
  return self~parseXml(text)


/*----------------------------------------------------------------------------*/
/* The classes that keep a JSON type apart from the Rexx string it reads as.  */
/*----------------------------------------------------------------------------*/
::class "JSONBoolean" public subclass LogicalWrapper

::method makeJSON unguarded
  if self~value then return 'true'
  return 'false'

::class "JsonString" public subclass String

::method makeJSON unguarded
  return quoted(self)


/* What is wrong with a JSON text, and where.                                 */
::class JsonError public

::attribute message
::attribute lineNumber
::attribute column
::attribute contextLine

::method init
  expose message lineNumber column contextLine
  use strict arg message, lineNumber = 0, column = 0, contextLine = ''

/* The message with its place, as far as that is known.                       */
::method located package
  expose message lineNumber column
  if lineNumber = 0 then return message
  if column = 0 then return message '(line' lineNumber')'
  return message '(line' lineNumber', column' column')'

::method makeString
  expose contextLine
  text = 'JsonError:' self~located
  if contextLine \== '' then
    text = text || .endOfLine || '  >' contextLine
  return text


/*----------------------------------------------------------------------------*/
/* Reading. The native routine finds the parts of the text; this builds the   */
/* objects.                                                                   */
/*----------------------------------------------------------------------------*/
::routine jsonEvents external "LIBRARY correxxt_packages JsonEvents"

/* The one value of TEXT. A byte order mark in front of it is no part of it.  */
::routine document
  use strict arg text
  if text~startsWith('efbbbf'x) then text = text~substr(4)
  events = jsonEvents(text)
  if events~isA(.String) then do
    parse var events before message
    call fail text, before, message
  end
  /* What encloses the value at hand: the arrays and objects still open, and  */
  /* the name each member of an object goes under.                            */
  open = .Array~new
  names = .Array~new
  name = .nil
  do event over events
    select case event[1]
      when ':' then do
        name = event~substr(2)
        iterate
      end
      when '"' then value = .JsonString~new(event~substr(2))
      when '#' then value = event~substr(2)
      when 't' then value = .JsonBoolean~true
      when 'f' then value = .JsonBoolean~false
      when 'n' then value = .nil
      when '[', '{' then do
        names~append(name)
        if event == '[' then open~append(.Array~new)
        else open~append(.Directory~new)
        iterate
      end
      otherwise
        value = open~delete(open~last)
        name = names~delete(names~last)
    end
    if open~last == .nil then return value
    owner = open~lastItem
    if owner~isA(.Array) then owner~append(value)
    else owner[name] = value
  end

/* Raises the error for a fault after the first BEFORE bytes of TEXT. A line  */
/* ends at a line feed, a carriage return, or the two together.               */
::routine fail
  use strict arg text, before, message
  read = text~left(before)~changeStr('0d0a'x, '0a'x)~translate('0a'x, '0d'x)
  column = read~length - read~lastPos('0a'x) + 1
  rest = text~substr(before - column + 2)
  end = rest~verify('0a0d'x, 'M')
  if end > 0 then rest = rest~left(end - 1)
  error = .JsonError~new(message, read~countStr('0a'x) + 1, column, rest)
  raise syntax 88.941 array ('JSON', error~located, error~lineNumber, -
    error~column, error~contextLine)


/* Whether TEXT is a number as RFC 8259, section 6, writes one.               */
::routine isJsonNumber public
  use arg text = ''
  if text[1] == '-' then text = text~substr(2)
  e = text~verify('eE', 'M')
  if e > 0 then do
    exponent = text~substr(e + 1)
    if '+-'~pos(exponent~left(1)) > 0 then exponent = exponent~substr(2)
    if \isDigits(exponent) then return .false
    text = text~left(e - 1)
  end
  dot = text~pos('.')
  if dot > 0 then do
    if \isDigits(text~substr(dot + 1)) then return .false
    text = text~left(dot - 1)
  end
  if \isDigits(text) then return .false
  return text~length = 1 | text[1] \== '0'

::routine isDigits
  use strict arg text
  return text \== '' & text~verify('0123456789') = 0


/*----------------------------------------------------------------------------*/
/* Writing.                                                                   */
/*----------------------------------------------------------------------------*/

/* Appends OBJECT to BUFFER as JSON. BREAK is what comes before a value that  */
/* gets a line of its own: a line end and the indentation, or nothing for a   */
/* text without white space.                                                  */
::routine encode
  use strict arg buffer, object, break
  select
    when .nil == object then buffer~append('null')
    when object~isA(.String) then call string2json buffer, object
    when object~isA(.LogicalWrapper) then buffer~append(word('false true', object + 1))
    when object~isA(.OrderedCollection) then call encodeArray buffer, object, break
    when object~isA(.MapCollection) then call encodeObject buffer, object, break
    when object~hasMethod('makeJSON') then buffer~append(object~makeJSON)
    when object~hasMethod('makeArray') then
      call encodeArray buffer, object~makeArray, break
    when object~hasMethod('makeString') then
      call string2json buffer, object~makeString
    otherwise call string2json buffer, object~string
  end

::routine encodeArray
  use strict arg buffer, array, break
  inner = deeper(break)
  separator = '['
  do item over array~allItems
    buffer~append(separator, inner)
    call encode buffer, item, inner
    separator = ','
  end
  if separator == '[' then buffer~append('[]')
  else buffer~append(break, ']')

::routine encodeObject
  use strict arg buffer, map, break
  inner = deeper(break)
  colon = ':'
  if break \== '' then colon = ': '
  separator = '{'
  do index over sortedIndexes(map)
    buffer~append(separator, inner)
    call string2json buffer, index~string, .true
    buffer~append(colon)
    call encode buffer, map[index], inner
    separator = ','
  end
  if separator == '{' then buffer~append('{}')
  else buffer~append(break, '}')

/* The indexes of MAP in the order of their string values.  An index can be   */
/* an object that does not compare with others.                               */
::routine sortedIndexes
  use strict arg map
  return map~allIndexes~stableSortWith(.ByString~new)

::class "ByString" subclass Comparator private

::method compare unguarded
  use strict arg left, right
  return left~string~compareTo(right~string)

::routine deeper
  use strict arg break
  if break == '' then return ''
  return break || '   '

/* Appends a string to BUFFER as a JSON string or, where it is a plain Rexx   */
/* number, as a JSON number.                                                  */
::routine string2json public
  use strict arg buffer, string, forceQuoted = .false
  if \forceQuoted, isRexxNumber(string) then
    buffer~append(numberText(string))
  else buffer~append(quoted(string))

/* Whether a string is written as a number: a JsonString never is.            */
::routine isRexxNumber
  use strict arg string
  return \string~isA(.JsonString) & string~datatype('N')

/* A Rexx number as JSON writes it. One that JSON reads as it stands is kept, */
/* and any other goes through arithmetic with a digit for each character it   */
/* has, so that none is lost.                                                 */
::routine numberText
  use strict arg number
  if isJsonNumber(number) then return number
  numeric digits number~length
  return number + 0

::routine quoted
  use strict arg string
  return '"' || escaped(string, '"\/' || xrange('00'x, '1f'x)) || '"'

/* STRING with every character of SPECIAL replaced by its escape sequence.    */
::routine escaped
  use strict arg string, special
  at = string~verify(special, 'M')
  if at = 0 then return string
  result = .MutableBuffer~new
  from = 1
  do while at > 0
    result~append(string~substr(from, at - from))
    char = string[at]
    from = at + 1
    which = '"\/' || '080c0a0d09'x
    which = which~pos(char)
    select
      when char == '\', isUnicodeEscape(string, at), special~pos('/') > 0 then
        result~append(char)
      when which > 0 then result~append('\', '"\/bfnrt'[which])
      otherwise result~append('\u00', char~c2x)
    end
    at = string~verify(special, 'M', from)
  end
  return result~append(string~substr(from))~string

/* Whether STRING has \u and four hexadecimal digits at AT.                   */
::routine isUnicodeEscape
  use strict arg string, at
  if string~substr(at, 2) \== '\u' then return .false
  digits = string[at + 2, 4]
  return digits~length = 4 & digits~verify('0123456789abcdefABCDEF') = 0


/*----------------------------------------------------------------------------*/
/* The XML form.                                                              */
/*----------------------------------------------------------------------------*/

/* A character XML cannot hold, and the backslash, is written as the escape   */
/* sequence JSON has for it. A tab and a line feed stay as they are.          */
::class JsonXmlEmitter public

::method init
  expose schema indent
  use strict arg schema = 'xsd'
  schema = schema~lower
  if schema \== 'xsd', schema \== 'dtd' then
    raise syntax 88.916 array ('schema', '"xsd", "dtd"', arg(1))
  indent = '  '

::method emit unguarded
  expose schema indent
  use strict arg object
  buffer = .MutableBuffer~new('<?xml version="1.0" encoding="UTF-8"?>' || '0a'x)
  if schema == 'dtd' then
    buffer~append('<!DOCTYPE json SYSTEM "json.dtd">', '0a'x, '<json>', '0a'x)
  else buffer~append('<json xmlns="urn:json:xml:1.0">', '0a'x)
  self~element(buffer, object, indent)
  return buffer~append('</json>', '0a'x)~string

/* Appends the element for OBJECT, on lines of its own after MARGIN.          */
::method element private unguarded
  use strict arg buffer, object, margin
  select
    when .nil == object then text = '<null/>'
    when object~isA(.String) then
      if isRexxNumber(object) then text = '<number>'numberText(object)'</number>'
      else text = '<string>'xmlText(object)'</string>'
    when object~isA(.LogicalWrapper) then
      text = '<boolean>'word('false true', object + 1)'</boolean>'
    when object~isA(.OrderedCollection) then text = self~array(object, margin)
    when object~isA(.MapCollection) then text = self~object(object, margin)
    otherwise text = '<string>'xmlText(object~string)'</string>'
  end
  buffer~append(margin, text, '0a'x)

::method array private unguarded
  expose indent
  use strict arg array, margin
  items = array~allItems
  if items~isEmpty then return '<array/>'
  inner = margin || indent
  buffer = .MutableBuffer~new('<array>' || '0a'x)
  do item over items
    buffer~append(inner, '<item>', '0a'x)
    self~element(buffer, item, inner || indent)
    buffer~append(inner, '</item>', '0a'x)
  end
  return buffer~append(margin, '</array>')~string

::method object private unguarded
  expose indent
  use strict arg map, margin
  if map~isEmpty then return '<object/>'
  entry = margin || indent
  inner = entry || indent
  buffer = .MutableBuffer~new('<object>' || '0a'x)
  do index over sortedIndexes(map)
    buffer~append(entry, '<entry>', '0a'x)
    buffer~append(inner, '<n>', xmlText(index~string), '</n>', '0a'x)
    buffer~append(inner, '<value>', '0a'x)
    self~element(buffer, map[index], inner || indent)
    buffer~append(inner, '</value>', '0a'x)
    buffer~append(entry, '</entry>', '0a'x)
  end
  return buffer~append(margin, '</object>')~string


/* Reads what JsonXmlEmitter writes. It knows the elements above, takes any   */
/* attributes they have without looking at them, and is no parser for XML in  */
/* general.                                                                   */
::class JsonXmlParser public

::method init
  use strict arg
  self~init:super

::method parse unguarded
  use strict arg input
  reader = .XmlReader~new(stringOf(input, 'input'))
  reader~skipProlog
  reader~open('json')
  value = self~element(reader)
  reader~close('json')
  return value

::method element private unguarded
  use strict arg reader
  tag = reader~next
  if reader~kind \== 'open' & reader~kind \== 'empty' then
    reader~fail('An element is missing')
  empty = reader~kind == 'empty'
  select case tag
    when 'null' then do
      if \empty then reader~fail('A <null> has no content')
      return .nil
    end
    when 'string' then return .JsonString~new(rexxText(reader~content(tag, empty)))
    when 'number' then do
      number = reader~content(tag, empty)
      if number == '' then return 0
      return number + 0
    end
    when 'boolean' then do
      if reader~content(tag, empty)~strip~lower == 'true' then return .JsonBoolean~true
      return .JsonBoolean~false
    end
    when 'array' then return self~array(reader, empty)
    when 'object' then return self~object(reader, empty)
    otherwise reader~fail('Unknown element <'tag'>')
  end

::method array private unguarded
  use strict arg reader, empty
  array = .Array~new
  if empty then return array
  do count = 1 while reader~another('item', 'array')
    array[count] = self~element(reader)
    reader~close('item')
  end
  return array

::method object private unguarded
  use strict arg reader, empty
  object = .Directory~new
  if empty then return object
  do while reader~another('entry', 'object')
    reader~open('n')
    name = rexxText(reader~content('n', .false))
    reader~open('value')
    object[name] = self~element(reader)
    reader~close('value')
    reader~close('entry')
  end
  return object


/* The tags of an XML text, one after the other.                              */
::class XmlReader private

/* What NEXT found: 'open', 'close', 'empty' (an element without content), or */
/* 'end' where no tag follows.                                                */
::attribute kind get

::method init
  expose text at
  use strict arg text
  at = 1

/* Moves past the XML declaration, comments and the document type.            */
::method skipProlog
  expose text at
  do forever
    at = text~verify('20090a0d'x, 'N', at)
    if at = 0 then at = text~length + 1
    select
      when text~match(at, '<?') then end = '?>'
      when text~match(at, '<!--') then end = '-->'
      when text~match(at, '<!') then end = '>'
      otherwise return
    end
    stop = text~pos(end, at)
    if stop = 0 then self~fail('No' end 'after' text~substr(at, 4)~strip)
    at = stop + end~length
  end

/* The name of the next tag, with only blanks before it.                      */
::method next
  expose text at kind
  start = text~verify('20090a0d'x, 'N', at)
  if start = 0 then do
    kind = 'end'
    return ''
  end
  stop = text~pos('>', start)
  if text[start] \== '<' | stop = 0 then self~fail('A tag is missing')
  tag = text~substr(start + 1, stop - start - 1)
  at = stop + 1
  select
    when tag~startsWith('/') then do
      kind = 'close'
      tag = tag~substr(2)
    end
    when tag~endsWith('/') then do
      kind = 'empty'
      tag = tag~left(tag~length - 1)
    end
    otherwise kind = 'open'
  end
  return tag~translate(' ', '090a0d'x)~word(1)

::method open
  expose kind
  use strict arg name
  if self~next \== name | kind \== 'open' then self~fail('<'name'> is missing')

::method close
  expose kind
  use strict arg name
  if self~next \== name | kind \== 'close' then self~fail('</'name'> is missing')

/* Whether one more <NAME> follows in <PARENT>, or its end tag.               */
::method another
  expose kind
  use strict arg name, parent
  tag = self~next
  if tag == name, kind == 'open' then return .true
  if tag == parent, kind == 'close' then return .false
  self~fail('<'name'> or </'parent'> is missing')

/* The text up to the end tag of the element NAME, whose start tag was read.  */
::method content
  expose text at
  use strict arg name, empty
  if empty then return ''
  stop = text~pos('<', at)
  if stop = 0 then self~fail('</'name'> is missing')
  content = text~substr(at, stop - at)
  at = stop
  self~close(name)
  return content

::method fail
  use strict arg message
  raise syntax 88.941 array ('XML', message)


/* A string as the content of an element.                                     */
::routine xmlText
  use strict arg string
  text = escaped(string, '\' || xrange('00'x, '08'x) || xrange('0b'x, '1f'x))
  return text~changeStr('&', '&amp;')~changeStr('<', '&lt;') -
    ~changeStr('>', '&gt;')~changeStr('"', '&quot;')~changeStr("'", '&apos;')

/* The string that XMLTEXT wrote as TEXT.                                     */
::routine rexxText
  use strict arg text
  text = text~changeStr('&apos;', "'")~changeStr('&quot;', '"') -
    ~changeStr('&gt;', '>')~changeStr('&lt;', '<')~changeStr('&amp;', '&')
  at = text~pos('\')
  if at = 0 then return text
  string = .MutableBuffer~new
  from = 1
  do while at > 0
    string~append(text~substr(from, at - from))
    which = '\bfr'~pos(text[at + 1])
    select
      when text~match(at, '\u00'), text[at + 4]~verify('01') = 0, -
        isUnicodeEscape(text, at) then do
        string~append(text~substr(at + 4, 2)~x2c)
        from = at + 6
      end
      when which > 0, at < text~length then do
        string~append(('\' || '080c0d'x)[which])
        from = at + 2
      end
      otherwise
        string~append('\')
        from = at + 1
    end
    at = text~pos('\', from)
  end
  return string~append(text~substr(from))~string


/*----------------------------------------------------------------------------*/
/* Shared helpers.                                                            */
/*----------------------------------------------------------------------------*/

/* The string value of the argument NAME.                                     */
::routine stringOf
  use strict arg object, name
  string = object~request('String')
  if .nil == string then raise syntax 88.909 array (name)
  return string

/* Replaces the content of FILE.                                              */
::routine writeFile
  use strict arg file, text
  stream = .Stream~new(file)
  stream~open('write replace')
  stream~charOut(text)
  stream~close
