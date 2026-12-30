/*----------------------------------------------------------------------------*/
/* yaml.cls: YAML text to and from Rexx objects, and an XML form of both.     */
/*                                                                            */
/* Written for this crate from the package's documented behaviour and the     */
/* YAML 1.2.2 specification; its line numbers are its own (Deviation 89).     */
/*----------------------------------------------------------------------------*/

::requires "logicalwrapper.cls"


/*----------------------------------------------------------------------------*/
/* The public face: instances read, and the class writes.                     */
/*----------------------------------------------------------------------------*/
::class "YAML" public

/* These two ignore arguments.                                                */
::method true class unguarded
  return .YamlBoolean~true

::method false class unguarded
  return .YamlBoolean~false

::method toYaml class unguarded
  use strict arg object, indentSize = 2, anchorMap = .nil, -
    mergeSourceMap = .nil, directivesMap = .nil
  return .YamlEmitter~new(indentSize, anchorMap, mergeSourceMap, -
    directivesMap)~emit(object)

/* A document whose directives would be read as the text of the one before it */
/* needs an end marker in front. Any other one gets an empty line in front,   */
/* but not after a text that keeps its empty lines, as it would be one more.  */
::method toYamlAll class unguarded
  use strict arg documents, indentSize = 2, anchorMap = .nil, -
    mergeSourceMap = .nil, directivesMap = .nil
  emitter = .YamlEmitter~new(indentSize, anchorMap, mergeSourceMap, directivesMap)
  text = .MutableBuffer~new
  do document over documents
    part = emitter~emit(document)
    if text~length > 0 then do
      if part~startsWith('%') then text~append('...', '0a'x)
      else if \text~endsWith('0a0a'x) then text~append('0a'x)
    end
    if \part~startsWith('%') then text~append('---', '0a'x)
    text~append(part)
  end
  return text~string

::method toYamlArray class unguarded
  use strict arg object, indentSize = 2, anchorMap = .nil, -
    mergeSourceMap = .nil, directivesMap = .nil
  return linesOf(self~toYaml(object, indentSize, anchorMap, mergeSourceMap, -
    directivesMap))

::method toYamlFile class unguarded
  use strict arg object, path, indentSize = 2, anchorMap = .nil, -
    mergeSourceMap = .nil, directivesMap = .nil
  call writeFile path, self~toYaml(object, indentSize, anchorMap, -
    mergeSourceMap, directivesMap)

::method toYamlFMFile class unguarded
  use strict arg object, path, indentSize = 2, anchorMap = .nil, -
    mergeSourceMap = .nil, directivesMap = .nil
  text = self~toYaml(object, indentSize, anchorMap, mergeSourceMap, directivesMap)
  call writeFile path, '---' || '0a'x || text || '---' || '0a'x

::method yamlToXml class unguarded
  use strict arg object, schema = 'xsd', anchorMap = .nil, -
    directivesMap = .nil, mergeSourceMap = .nil
  return .YamlXmlEmitter~new(schema, anchorMap, directivesMap, -
    mergeSourceMap)~emit(object)

::method yamlToXmlFile class unguarded
  use strict arg object, path, schema = 'xsd', anchorMap = .nil, -
    directivesMap = .nil, mergeSourceMap = .nil
  call writeFile path, self~yamlToXml(object, schema, anchorMap, -
    directivesMap, mergeSourceMap)

/* What the last text read had that its objects do not show: the name of each */
/* object with an anchor, the mappings merged into a mapping, and the         */
/* directives of a document.                                                  */
::attribute anchorMap get
::attribute mergeSourceMap get
::attribute directivesMap get

::method init
  expose unescape preserveTags
  use strict arg unescape = .true, preserveTags = .false
  self~init:super
  self~forget

::method forget private
  expose anchorMap mergeSourceMap directivesMap
  anchorMap = .IdentityTable~new
  mergeSourceMap = .IdentityTable~new
  directivesMap = .IdentityTable~new

::method parseString
  use strict arg input
  return self~read(textOf(input), .false, 0)[1]

::method parseArray
  use strict arg anArray
  if \anArray~isA(.Array) then
    raise syntax 88.914 array ('anArray', 'Array')
  return self~read(textOf(anArray), .false, 0)[1]

::method parseFile
  use strict arg path
  return self~read(readFile(path), .false, 0)[1]

::method parseAll
  use strict arg input
  return self~read(textOf(input), .true, 0)

::method parseAllFile
  use strict arg path
  return self~read(readFile(path), .true, 0)

::method parseFrontMatter
  use strict arg input
  return self~frontMatter(linesOf(textOf(input)))

::method parseFrontMatterFile
  use strict arg path
  return self~frontMatter(linesOf(readFile(path)))

::method frontMatter private
  use strict arg lines
  if lines~isEmpty then return .nil
  if lines[1]~strip('T') \== '---' then return .nil
  do number = 2 to lines~items
    line = lines[number]~strip('T')
    if line == '---' | line == '...' then
      return self~read(lines~section(2, number - 2)~toString('L', '0a'x), .false, 1)[1]
  end
  return .nil

::method readFileLines unguarded
  use strict arg path
  return linesOf(readFile(path))

::method parseXml
  expose anchorMap mergeSourceMap directivesMap
  use strict arg input
  parser = .YamlXmlParser~new
  object = parser~parse(textOf(input))
  self~forget
  mergeSourceMap = parser~mergeSourceMap
  directivesMap = parser~directivesMap
  do with index name item anchored over parser~xmlAnchors
    if .nil \== anchored then anchorMap[anchored] = name
  end
  return object

::method parseXmlFile
  use strict arg path
  return self~parseXml(readFile(path))

/* TAG in full, where HANDLES has its handle.                                 */
::method resolveTagHandle unguarded
  use strict arg tag, handles
  if .nil == handles | tag~startsWith('!<') then return tag
  handle = tagHandle(tag)
  if handle == '' | \handles~hasIndex(handle) then return tag
  return '!<' || handles[handle] || tag~substr(handle~length + 1) || '>'

/* The documents of TEXT in an array: all of them, or the first alone. A text */
/* without any has one, an empty mapping. SKIPPED lines were in front of it.  */
::method read private
  expose unescape preserveTags anchorMap mergeSourceMap directivesMap
  use strict arg text, all, skipped
  self~forget
  if preserveTags then tags = 1; else tags = 0
  events = yamlEvents(text, all, unescape \== .false)
  if events~isA(.String) then do
    parse var events line message
    call fail 'YAML', message, line + skipped, linesOf(text)[line]
  end
  return .Composer~new(tags, anchorMap, mergeSourceMap, -
    directivesMap)~documents(events)


/*----------------------------------------------------------------------------*/
/* The classes that keep apart what a Rexx string does not.                   */
/*----------------------------------------------------------------------------*/
::class "YamlBoolean" public subclass LogicalWrapper

::method makeYAML unguarded
  if self~value then return 'true'
  return 'false'

/* A value with the tag it had.                                               */
::class YamlTagged public

::attribute tag get
::attribute value get

::method init
  expose tag value
  use strict arg tag, value
  self~init:super

::method makeString unguarded
  expose value
  if .nil == value then return ''
  return value~string

/* What is wrong with a YAML text, and where.                                 */
::class YamlError public

::attribute message
::attribute lineNumber
::attribute column
::attribute contextLine

::method init
  expose message lineNumber column contextLine
  use strict arg message, lineNumber = 0, column = 0, contextLine = ''
  self~init:super

/* The message with its place, as far as that is known.                       */
::method located package
  expose message lineNumber
  if lineNumber = 0 then return message
  return message '(line' lineNumber')'

::method makeString
  expose contextLine
  text = 'YamlError:' self~located
  if contextLine \== '' then text = text || .endOfLine || '  >' contextLine
  return text

/* A string that has an anchor. Two strings can be one object where they are  */
/* equal, but only this one has the anchor. It passes for the String that a   */
/* scalar without an anchor is (r[pkg.yaml.read.anchors]).                    */
::class AnchoredString private subclass String

::method class
  return .String

::method defaultName
  return ''~defaultName


/*----------------------------------------------------------------------------*/
/* Reading. The native routine finds the parts of the text; this builds the   */
/* objects.                                                                   */
/*----------------------------------------------------------------------------*/
::routine yamlEvents external "LIBRARY correxxt_packages YamlEvents"

::class Composer private

::method init
  expose preserveTags anchorMap mergeSourceMap directivesMap
  use strict arg preserveTags, anchorMap, mergeSourceMap, directivesMap
  self~init:super

::method documents
  expose preserveTags anchorMap mergeSourceMap directivesMap
  use strict arg events
  documents = .Array~new
  anchored = .Array~new             /* the nodes that aliases stand for       */
  open = .Array~new                 /* the collections that are not complete  */
  keys = .Array~new                 /* for each, its key without a value yet  */
  merged = .IdentityTable~new       /* the values of merge keys, by mapping   */
  directives = .Table~new
  root = .nil
  tag = ''                          /* of the next node, as is its anchor     */
  name = ''
  do event over events
    mark = event[1]
    select case mark
      when '&' then do
        name = event~substr(2)
        iterate
      end
      when '!' then do
        tag = event
        iterate
      end
      when 'V' then do
        directives['yamlVersion'] = event~substr(2)
        iterate
      end
      when 'T' then do
        parse var event 2 handle prefix
        if \directives~hasIndex('tagHandles') then directives['tagHandles'] = .Table~new
        directives['tagHandles'][handle] = prefix
        iterate
      end
      when '.' then do
        documents~append(root)
        if \directives~isEmpty then directivesMap[root] = directives
        directives = .Table~new
        root = .nil
        iterate
      end
      when ']', '}' then do
        closed = open~lastItem
        if merged~hasIndex(closed) then self~merge(closed, merged[closed])
        open~delete(open~last)
        keys~delete(keys~last)
        iterate
      end
      when '*' then value = anchored[event~substr(2)]
      when '[' then value = .Array~new
      when '{' then value = .Table~new
      otherwise value = scalarValue(mark, event~substr(2), tag, directives['tagHandles'])
    end
    collection = value
    if preserveTags, tag \== '' then value = .YamlTagged~new(tag, value)
    if name \== '' then do
      /* Equal strings can be one object, but only this one has the anchor.   */
      if value~isA(.String) then value = .AnchoredString~new(value)
      anchored~append(value)
      if .nil \== value then anchorMap[value] = name
    end
    if open~isEmpty then root = value
    else do
      owner = open~lastItem
      if owner~isA(.Array) then owner~append(value)
      else do
        key = keys~lastItem
        if key == self then do      /* no key waits, so this is one           */
          if tag == '', event == '=<<' | event == ':<<' then value = .MergeKey
          keys[keys~last] = value
        end
        else do
          keys[keys~last] = self
          select
            when key \== .MergeKey then owner[key] = value
            when .nil == value then nop
            when merged~hasIndex(owner) then merged[owner]~append(value)
            otherwise merged[owner] = .Array~of(value)
          end
        end
      end
    end
    tag = ''
    name = ''
    if mark == '[' | mark == '{' then do
      open~append(collection)
      keys~append(self)
    end
  end
  if documents~isEmpty then documents~append(.Table~new)
  return documents

/* Gives MAP the entries merged into it by VALUES, those of its merge keys:   */
/* mappings, or sequences of mappings. Anything else merges nothing. Its own  */
/* entries come first, and those of an earlier source before those of a later */
/* one.                                                                       */
::method merge private
  expose mergeSourceMap
  use strict arg map, values
  sources = .Array~new
  do value over values
    if value~isA(.YamlTagged) then value = value~value
    if \value~isA(.Array) then value = .Array~of(value)
    do source over value
      if source~isA(.YamlTagged) then source = source~value
      if source~isA(.Table) then sources~append(source)
    end
  end
  if sources~isEmpty then return
  mergeSourceMap[map] = sources
  do source over sources
    do with index key item value over source
      if \map~hasIndex(key) then map[key] = value
    end
  end

/* What stands for a merge key.                                               */
::class MergeKey private


/* The value of a scalar with the MARK that the native gives it. Without a    */
/* tag, quotes keep TEXT as it is, and so does being the key of a mapping.    */
::routine scalarValue
  use strict arg mark, text, tag, handles
  if tag == '' then do
    if mark == ':' then return plainValue(text)
    return text
  end
  type = coreType(tag, handles)
  if type == '' then return text
  value = plainValue(text)
  select case type
    when 'null' then if .nil == value then return value
    when 'bool' then if value~isA(.YamlBoolean) then return value
    otherwise
      if .nil \== value, value~isA(.String) then return value
  end
  return text

/* Which of the types that a plain scalar can have TAG names: null, bool, int */
/* or float. Any other tag leaves the text of a scalar alone.                 */
::routine coreType
  use strict arg tag, handles
  if tag~startsWith('!<') then uri = tag~substr(3, tag~length - 3)
  else do
    handle = tagHandle(tag)
    uri = tag
    if .nil \== handles, handles~hasIndex(handle) then
      uri = handles[handle] || tag~substr(handle~length + 1)
    else if handle == '!!' then uri = 'tag:yaml.org,2002:' || tag~substr(3)
  end
  parse var uri 'tag:yaml.org,2002:' type
  if wordPos(type, 'null bool int float') = 0 then return ''
  return type

/* The handle of a tag: !name!, !! or !.                                      */
::routine tagHandle
  use strict arg tag
  if \tag~startsWith('!') then return ''
  return tag~left(max(tag~pos('!', 2), 1))

/* What a plain scalar stands for.                                            */
::routine plainValue
  use strict arg text
  if .YamlWords~words~hasIndex(text) then return .YamlWords~words[text]
  if '+-.0123456789'~pos(text~left(1)) = 0 then return text
  digits = text~changeStr('_', '')
  select
    when digits~startsWith('0x') | digits~startsWith('0X') then do
      digits = digits~substr(3)
      if digits == '' | digits~verify('0123456789abcdefABCDEF') > 0 then return text
      numeric digits digits~length * 2 + 9
      return digits~x2d
    end
    when digits~startsWith('0o') | digits~startsWith('0O') then do
      digits = digits~substr(3)
      if digits == '' | digits~verify('01234567') > 0 then return text
      -- Three bits a digit, read as hexadecimal: a sum of digit times eight
      -- takes time and memory with the square of a long number's length.
      bits = .MutableBuffer~new(, digits~length * 3 + 3)
      do digit over digits~makeArray('')
        bits~append(digit~x2b~right(3))
      end
      bits = bits~string
      bits = bits~right((bits~length + 3) % 4 * 4, '0')
      numeric digits digits~length + 9
      return bits~b2x~x2d
    end
    when digits~verify('0123456789+-.eE') = 0 then do
      if \digits~datatype('N') then return text
      numeric digits max(9, digits~length)
      return digits + 0
    end
    otherwise nop
  end
  special = text~lower
  if special == '+.inf' then return '.inf'
  if wordPos(special, '.inf -.inf .nan') > 0 then return special
  return text

/* The value of an XML element for a number, with all of its digits.          */
::routine xmlNumber
  use strict arg text, type
  if type == 'float' then do
    value = plainValue(text)
    if .Array~of('.inf', '-.inf', '.nan')~hasItem(value) then return value
  end
  if \text~dataType('N') then raise syntax 41.1 array (text)
  numeric digits max(digits(), text~length)
  return text + 0

/* The words that are no strings.                                             */
::class YamlWords private

::attribute words class get

/* The logical values are there once their class is activated, before this.    */
::method activate class
  expose words
  self~activate:super
  words = .StringTable~new
  do word over ('', '~', 'null')
    call each words, word, .nil
  end
  do word over ('true', 'yes', 'on')
    call each words, word, .YamlBoolean~true
  end
  do word over ('false', 'no', 'off')
    call each words, word, .YamlBoolean~false
  end
  return

/* A word in lower case, in capitals, and with only its first a capital.      */
each: procedure
  use strict arg words, word, value
  words[word] = value
  words[word~upper] = value
  words[word~left(min(1, word~length))~upper || word~substr(2)] = value
  return


/*----------------------------------------------------------------------------*/
/* Writing.                                                                   */
/*----------------------------------------------------------------------------*/

/* What an emitter knows of the objects: what the maps say that it is given,  */
/* and which collections are in more than one place. The second is known only */
/* after all is written, so an emitter that finds such a collection writes    */
/* its text again, with an anchor for it.                                     */
::class Notes private

::method init
  expose anchorMap mergeSourceMap directivesMap given met repeated names taken -
    begun
  use strict arg anchorMap, mergeSourceMap, directivesMap
  self~init:super
  given = .Set~new                  /* the names in the anchor map            */
  met = .IdentityTable~new          /* the collections written without a name */
  repeated = .IdentityTable~new     /* those that need one                    */
  names = .IdentityTable~new        /* the anchors in the text so far         */
  taken = .Set~new                  /* and their names                        */
  begun = .IdentityTable~new

/* Before the text of another object.                                         */
::method start
  expose anchorMap given repeated
  use strict arg
  repeated~empty
  if .nil \== anchorMap then given~putAll(anchorMap~allItems)

/* Before each try to write it.                                               */
::method startTry
  expose met names taken begun count settled
  use strict arg
  met~empty
  names~empty
  taken~empty
  begun~empty
  count = 0
  settled = .true

/* Whether the last try has an anchor for every collection that needs one.    */
::attribute settled get

/* Whether COLLECTION, which has no name, was written before in this try.     */
::method isRepeated
  expose met repeated settled
  use strict arg collection
  if \met~hasIndex(collection) then do
    met[collection] = .true
    return .false
  end
  repeated[collection] = .true
  settled = .false
  return .true

/* The name of the anchor to write for OBJECT, or a null string. Two objects  */
/* never have the same one, as an alias stands for the last of them.          */
::method nameFor
  expose names taken given met repeated count
  use strict arg object
  name = self~anchorOf(object)
  if name == '' then
    if \repeated~hasIndex(object) | met~hasIndex(object) then return ''
  do while name == '' | taken~hasIndex(name)
    count += 1
    name = 'id'count~right(max(3, count~length), 0)
    if given~hasIndex(name) then name = ''
  end
  names[object] = name
  taken~put(name)
  return name

/* Whether OBJECT is to be told from an equal one: a string can be one object */
/* with every string equal to it.                                             */
::method anchorOf
  expose anchorMap
  use strict arg object
  if .nil == anchorMap | .nil == object then return ''
  if \anchorMap~hasIndex(object) then return ''
  return anchorMap[object]

/* Whether the text so far has an anchor for OBJECT, and its name.            */
::method isWritten
  expose names
  use strict arg object
  return names~hasIndex(object)

::method nameOf
  expose names
  use strict arg object
  return names[object]

/* Around the writing of what COLLECTION holds. One that holds itself under   */
/* different tags can't be an alias there, so it has no end, which is the     */
/* error that such a recursion raises.                                        */
::method begin
  expose begun
  use strict arg collection
  if begun~hasIndex(collection) then raise syntax 11.1
  begun[collection] = .true

::method end
  expose begun
  use strict arg collection
  begun~remove(collection)

::method directivesOf
  expose directivesMap
  use strict arg object
  if .nil == directivesMap | .nil == object then return .nil
  return directivesMap[object]

::method sourcesOf
  expose mergeSourceMap
  use strict arg object
  if .nil == mergeSourceMap then return .Array~new
  if \mergeSourceMap~hasIndex(object) then return .Array~new
  return mergeSourceMap[object]

/* The names to merge into MAP by: those of its sources that have an anchor   */
/* and are written already. KEPT gets the keys that MAP must have for itself. */
::method mergesOf
  use strict arg map, kept
  names = .Array~new
  merged = .Table~new
  do source over self~sourcesOf(map)
    if \self~isWritten(source) then iterate
    names~append(self~nameOf(source))
    do with index key item value over source
      if \merged~hasIndex(key) then merged[key] = value
    end
  end
  do key over self~ordered(map)
    if merged~hasIndex(key), yaml.deepEqual(merged[key], map[key]) then iterate
    kept~append(key)
  end
  return names

/* The keys of MAP, with those first whose values have an anchor, so that it  */
/* is there before an alias or a merge needs it. A value that merges others   */
/* comes after them.                                                          */
::method ordered
  expose anchorMap
  use strict arg map
  keys = map~allIndexes
  if .nil == anchorMap then return keys
  first = .Array~new
  last = .Array~new
  known = .IdentityTable~new
  do key over keys
    if self~anchorOf(map[key]) \== '' then first~append(key)
    else last~append(key)
  end
  placedKeys = .Array~new
  do until placed = 0
    placed = 0
    do key over first
      waits = .false
      do source over self~sourcesOf(map[key])
        if self~anchorOf(source) \== '', \self~isWritten(source), -
          \known~hasIndex(source), first~hasItem(source) then waits = .true
      end
      if waits then iterate
      placedKeys~append(key)
      known[map[key]] = .true
      first~removeItem(key)
      placed += 1
    end
  end
  return placedKeys~~appendAll(first)~~appendAll(last)


/* Writes block collections. A small collection of plain values that has no   */
/* anchor is a flow collection, except at the top.                            */
::class YamlEmitter public

::method init
  expose size notes
  use strict arg size = 2, anchorMap = .nil, mergeSourceMap = .nil, -
    directivesMap = .nil
  self~init:super
  if .nil == size then size = 2
  if \size~datatype('W') then raise syntax 88.905 array ('indentSize', size)
  if size < 1 then raise syntax 88.905 array ('indentSize', size)
  notes = .Notes~new(anchorMap, mergeSourceMap, directivesMap)

::method emit
  expose notes
  use strict arg object
  notes~start
  text = .MutableBuffer~new
  directives = notes~directivesOf(object)
  if .nil \== directives then do
    version = directives['yamlVersion']
    if .nil \== version then text~append('%YAML ', version, '0a'x)
    handles = directives['tagHandles']
    if .nil \== handles then do handle over handles~allIndexes~sort
      text~append('%TAG ', handle, ' ', handles[handle], '0a'x)
    end
    text~append('---', '0a'x)
  end
  do until notes~settled
    notes~startTry
    body = self~node(object, 0, 0, '', .true)
  end
  return text~append(body)~string

/* The text of OBJECT, which ends with a line end. LEAD is what is on its     */
/* first line already and INDENT the column of a collection in it. A mapping  */
/* starts on that line if it is COMPACT and has no properties. INDENT is STEP */
/* columns to the right of the collection that OBJECT is in.                  */
::method node private
  expose size notes
  use strict arg object, indent, step, lead, compact
  if notes~isWritten(object) then return lead'*'notes~nameOf(object) || '0a'x
  name = notes~nameFor(object)
  if name == '', kindOf(valueOf(object)) \== '', notes~isRepeated(object) then
    return lead || '0a'x
  properties = ''
  if name \== '' then properties = '&'name' '
  if .nil \== object, object~isA(.YamlTagged) then
    properties = properties || object~tag' '
  object = valueOf(object)
  kind = kindOf(object)
  if kind == '' then return lead || properties || self~scalar(object, indent, step) || '0a'x
  if object~isEmpty then return lead || properties || word('[] {}', (kind == 'map') + 1) || '0a'x
  if lead \== '', name == '' then do
    flow = self~flow(object, kind)
    if flow \== '' then return lead || properties || flow || '0a'x
  end
  if properties == '', lead == '' | (compact & kind == 'map') then start = lead
  else start = (lead || properties)~strip('T') || '0a'x || ' '~copies(indent)
  notes~begin(object)
  if kind == 'seq' then text = self~sequence(object, indent, start)
  else text = self~mapping(object, indent, start)
  notes~end(object)
  return text

/* A collection of at most four plain values in one line of at most 80        */
/* characters, or a null string where OBJECT is no such.                      */
::method flow private
  expose notes
  use strict arg object, kind
  if object~items > 4 then return ''
  parts = .Array~new
  if kind == 'seq' then do item over object~allItems
    if \self~isSimple(item) then return ''
    parts~append(self~short(item))
  end
  else do
    if \notes~sourcesOf(object)~isEmpty then return ''
    do key over notes~ordered(object)
      if .nil == key then return ''
      if \key~isA(.String) | \self~isSimple(key) | \self~isSimple(object[key]) then return ''
      parts~append(keyText(key, .true)': 'self~short(object[key]))
    end
  end
  text = parts~toString('L', ', ')
  if text~length > 78 then return ''
  if kind == 'seq' then return '['text']'
  return '{'text'}'

::method isSimple private
  expose notes
  use strict arg object
  if .nil == object then return .true
  if object~isA(.YamlTagged) | kindOf(object) \== '' then return .false
  if notes~anchorOf(object) \== '' then return .false
  return object~string~pos('0a'x) = 0

::method short private
  use strict arg object
  if .nil == object then return 'null'
  if object~isA(.LogicalWrapper) then return word('false true', object + 1)
  return lineText(object~string, .true)

/* A column of INDENT, with START in front of the first item. An item is two  */
/* columns to the right of its dash, whatever the size of an indentation is.  */
::method sequence private
  use strict arg object, indent, start
  text = .MutableBuffer~new
  do item over object~allItems
    text~append(self~node(item, indent + 2, 2, start'- ', .true))
    start = ' '~copies(indent)
  end
  return text~string

::method mapping private
  expose size notes
  use strict arg object, indent, start
  text = .MutableBuffer~new
  kept = .Array~new
  names = notes~mergesOf(object, kept)
  margin = ' '~copies(indent)
  if \names~isEmpty then do
    aliases = '*'names~toString('L', ', *')
    if names~items > 1 then aliases = '['aliases']'
    text~append(start, '<<: ', aliases, '0a'x)
    start = margin
  end
  do key over kept
    if isShortKey(key), notes~anchorOf(key) == '' then
      text~append(self~node(object[key], indent + size, size, start || keyText(key, .false)': ', .false))
    else do
      text~append(self~node(key, indent + 2, 2, start'? ', .true))
      text~append(self~node(object[key], indent + 2, 2, margin': ', .true))
    end
    start = margin
  end
  return text~string

/* A value that is no collection, on the line it is on and, for a string that */
/* ends with a line end, on the lines after it.                               */
::method scalar private
  expose size
  use strict arg object, indent, step
  if .nil == object then return 'null'
  if object~isA(.LogicalWrapper) then return word('false true', object + 1)
  string = object~string
  if \string~endsWith('0a'x) then return lineText(string, .false)
  body = string~strip('T', '0a'x)
  rest = body~changeStr('0a'x, ' ')
  /* The digit that says how far a text is indented is one digit.             */
  if body == '' | needsEscape(rest) | step > 9 then return lineText(string, .false)
  lines = body~makeArray('0a'x)
  digit = ''
  do line over lines
    if line~startsWith(' ') | line~startsWith('09'x) then digit = step
  end
  /* At the top, readers do not agree what the digit counts from.             */
  if indent = 0 then do
    if digit \== '' then return lineText(string, .false)
    indent = size
  end
  if digit == '', lines~items = 1 then do
    style = '>'
    lines = folded(body, 76 - indent)
  end
  else style = '|'
  keep = ''
  if string~length - body~length > 1 then keep = '+'
  text = .MutableBuffer~new(style || digit || keep)
  do line over lines
    text~append('0a'x)
    if line \== '' then text~append(' '~copies(indent), line)
  end
  return text~append('0a'x~copies(string~length - body~length - 1))~string


/* Whether an object is a sequence, a mapping, or neither.                    */
::routine kindOf
  use strict arg object
  if .nil == object then return ''
  if object~isA(.OrderedCollection) then return 'seq'
  if object~isA(.MapCollection) | object~isA(.SetCollection) then return 'map'
  return ''

/* An object without its tag.                                                 */
::routine valueOf
  use strict arg object
  if .nil == object then return object
  if object~isA(.YamlTagged) then return object~value
  return object

/* Whether a key can stand in front of a colon. One that is no string needs a */
/* question mark, and so does one that is too long to be told as a key.       */
::routine isShortKey
  use strict arg key
  if .nil == key then return .false
  if key~isA(.LogicalWrapper) | key~isA(.YamlTagged) | kindOf(key) \== '' then
    return .false
  return key~string~length <= 200

/* A key is read as the text it is, but other readers take a plain number for */
/* a number, so it is quoted.                                                 */
::routine keyText
  use strict arg key, inFlow
  key = key~string
  if key == '<<' | key~datatype('N') then return "'"key"'"
  return lineText(key, inFlow)

/* A string as a scalar on one line: plain where that reads as the string or, */
/* for a Rexx number, as a number, else in quotes.                            */
::routine lineText
  use strict arg string, inFlow
  if string == '' then return '""'
  if needsEscape(string) then return doubleQuoted(string)
  if isPlain(string, inFlow) then return string
  return "'"string~changeStr("'", "''")"'"

::routine isPlain
  use strict arg string, inFlow
  first = string[1]
  if string~datatype('N') then return ' '~pos(first) = 0 & string~pos(' ') = 0
  if '-?:,[]{}#&*!|>''"%@` '~pos(first) > 0 then return .false
  if ' :'~pos(string~right(1)) > 0 then return .false
  if string~pos(': ') > 0 | string~pos(' #') > 0 | string~pos('"') > 0 then return .false
  if inFlow, string~verify(',[]{}?', 'M') > 0 then return .false
  if string == '<<' | string == '=' | string~startsWith('...') then return .false
  /* Readers of older YAML take these for a number, a time or a date.         */
  if string~verify('0123456789:.-+_ TtZz') = 0, -
    string~pos(':') > 0 | string~countStr('-') > 1 then return .false
  if string~strip('L', '-')~strip('L', '+')~startsWith('0b') then return .false
  value = plainValue(string)
  if .nil == value | value~isA(.YamlBoolean) then return .false
  return value == string

/* Whether only double quotes can hold a string.                              */
::routine needsEscape
  use strict arg string
  return string~verify('\' || xrange('00'x, '1f'x) || '7f'x, 'M') > 0

::routine doubleQuoted
  use strict arg string
  special = '"\' || xrange('00'x, '1f'x) || '7f'x
  text = .MutableBuffer~new('"')
  from = 1
  do forever
    at = string~verify(special, 'M', from)
    if at = 0 then leave
    text~append(string~substr(from, at - from))
    which = ('"\' || '00 07 08 09 0a 0b 0c 0d 1b'x)~pos(string[at])
    if which > 0 then text~append('\', '"\0abtnvfre'[which])
    else text~append('\x', string[at]~c2x)
    from = at + 1
  end
  return text~append(string~substr(from), '"')~string

/* LINE in pieces of WIDTH characters or, where it has no blank to break at,  */
/* more. A break stands for one blank between two other characters.           */
::routine folded
  use strict arg line, width
  width = max(width, 20)
  lines = .Array~new
  start = 1
  /* Keep the unconsumed text in place: copying its suffix after every break
     would copy a long line once for each of its pieces. */
  do while line~length - start + 1 > width
    at = breakBefore(line, start, start + width)
    if at = 0 then at = breakAfter(line, start + width)
    if at = 0 then leave
    lines~append(line~substr(start, at - start))
    start = at + 1
  end
  return lines~~append(line~substr(start))

::routine breakBefore
  use strict arg line, start, at
  do forever
    at = line~lastPos(' ', at, at - start + 1)
    if at <= start then return 0
    if isBreak(line, at) then return at
    at -= 1
  end

::routine breakAfter
  use strict arg line, at
  do forever
    at = line~pos(' ', at)
    if at = 0 | at = line~length then return 0
    if isBreak(line, at) then return at
    at += 1
  end

::routine isBreak
  use strict arg line, at
  return ' '~pos(line[at - 1]) = 0 & ' '~pos(line[at + 1]) = 0


/*----------------------------------------------------------------------------*/
/* The XML form.                                                              */
/*----------------------------------------------------------------------------*/
::class YamlXmlEmitter public

::method init
  expose schema notes
  use strict arg schema = 'xsd', anchorMap = .nil, directivesMap = .nil, -
    mergeSourceMap = .nil
  self~init:super
  schema = schema~lower
  if schema \== 'xsd', schema \== 'dtd' then
    raise syntax 88.916 array ('schema', '"xsd" or "dtd"', arg(1))
  notes = .Notes~new(anchorMap, mergeSourceMap, directivesMap)

::method emit
  expose schema notes text
  use strict arg object
  notes~start
  text = .MutableBuffer~new('<?xml version="1.0" encoding="UTF-8"?>' || '0a'x)
  if schema == 'dtd' then
    text~append('<!DOCTYPE yaml SYSTEM "yaml.dtd">', '0a'x, '<yaml version="1.2">', '0a'x)
  else text~append('<yaml xmlns="urn:yaml:xml:1.0" version="1.2">', '0a'x)
  directives = notes~directivesOf(object)
  version = .nil
  handles = .nil
  if .nil \== directives then do
    version = directives['yamlVersion']
    handles = directives['tagHandles']
  end
  if .nil == version then text~append('  <document>', '0a'x)
  else text~append('  <document yaml-version="', xmlText(version), '">', '0a'x)
  if .nil \== handles then do handle over handles~allIndexes~sort
    text~append('    <tag-directive handle="', xmlText(handle), '" prefix="', -
      xmlText(handles[handle]), '"/>', '0a'x)
  end
  head = text~length
  do until notes~settled
    notes~startTry
    text~delete(head + 1)
    self~element(object, 4)
  end
  return text~append('  </document>', '0a'x, '</yaml>', '0a'x)~string

/* Appends the element for OBJECT, INDENT blanks in.                          */
::method element private
  expose notes text
  use strict arg object, indent, isText = .false
  margin = ' '~copies(indent)
  if notes~isWritten(object) then do
    text~append(margin, '<alias anchor="', xmlText(notes~nameOf(object)), '"/>', '0a'x)
    return
  end
  name = notes~nameFor(object)
  if name == '', kindOf(valueOf(object)) \== '', notes~isRepeated(object) then return
  attributes = ''
  if name \== '' then attributes = ' anchor="'xmlText(name)'"'
  if .nil \== object, object~isA(.YamlTagged) then do
    attributes = attributes || ' tag="'xmlText(object~tag)'"'
    isText = .true
  end
  object = valueOf(object)
  select case kindOf(object)
    when 'seq' then do
      if object~isEmpty then do
        text~append(margin, '<sequence', attributes, '/>', '0a'x)
        return
      end
      text~append(margin, '<sequence', attributes, '>', '0a'x)
      notes~begin(object)
      do item over object~allItems
        self~wrapped('item', item, indent + 2)
      end
      notes~end(object)
      text~append(margin, '</sequence>', '0a'x)
    end
    when 'map' then do
      if object~isEmpty then do
        text~append(margin, '<mapping', attributes, '/>', '0a'x)
        return
      end
      text~append(margin, '<mapping', attributes, '>', '0a'x)
      notes~begin(object)
      kept = .Array~new
      do merged over notes~mergesOf(object, kept)
        text~append(margin, '  <merge anchor="', xmlText(merged), '"/>', '0a'x)
      end
      do key over kept
        text~append(margin, '  <entry>', '0a'x)
        self~wrapped('key', key, indent + 4)
        self~wrapped('value', object[key], indent + 4)
        text~append(margin, '  </entry>', '0a'x)
      end
      notes~end(object)
      text~append(margin, '</mapping>', '0a'x)
    end
    otherwise
      if .nil == object then
        text~append(margin, '<scalar type="null"', attributes, '/>', '0a'x)
      else do
        if object~isA(.LogicalWrapper) then do
          type = 'bool'
          string = word('false true', object + 1)
        end
        else do
          string = object~string
          type = xmlType(string)
          /* A key or a tagged value is the text it is, and a number is read  */
          /* as its value.                                                    */
          if isText, plainValue(string) \== string then type = 'str'
        end
        text~append(margin, '<scalar type="', type, '"', attributes, '>', -
          xmlText(string), '</scalar>', '0a'x)
      end
  end

/* Appends OBJECT inside an element NAME.                                     */
::method wrapped private
  expose text
  use strict arg name, object, indent
  margin = ' '~copies(indent)
  text~append(margin, '<', name, '>', '0a'x)
  self~element(object, indent + 2, name == 'key')
  text~append(margin, '</', name, '>', '0a'x)

::routine xmlType
  use strict arg string
  if string~verify('0123456789') = 0, string \== '' then return 'int'
  if string~length > 1, '+-'~pos(string[1]) > 0, -
    string~verify('0123456789', 'N', 2) = 0 then return 'int'
  if string~datatype('N'), string~pos(' ') = 0 then return 'float'
  if wordPos(string, '.inf -.inf .nan') > 0, string~words = 1 then return 'float'
  return 'str'

/* A string in XML. A control character other than a tab and a line feed is   */
/* a character reference, since a reader changes or refuses a plain one.      */
::routine xmlText
  use strict arg string
  string = string~changeStr('&', '&amp;')~changeStr('<', '&lt;') -
    ~changeStr('>', '&gt;')~changeStr('"', '&quot;')~changeStr("'", '&apos;')
  controls = xrange('00'x, '08'x) || xrange('0b'x, '1f'x)
  if string~verify(controls, 'M') = 0 then return string
  do char over controls~makeArray('')
    string = string~changeStr(char, '&#'char~c2d';')
  end
  return string


/* Reads what YamlXmlEmitter writes. It knows the elements above and is no    */
/* parser for XML in general.                                                 */
::class YamlXmlParser public

::attribute directivesMap get
::attribute mergeSourceMap get
::attribute xmlAnchors get

::method init
  expose directivesMap mergeSourceMap xmlAnchors
  use strict arg
  self~init:super
  directivesMap = .IdentityTable~new
  mergeSourceMap = .IdentityTable~new
  xmlAnchors = .Table~new

::method parse
  expose directivesMap mergeSourceMap xmlAnchors merges reader
  use strict arg input
  self~init
  merges = .Array~new
  reader = .XmlReader~new(input)
  reader~open('yaml')
  reader~open('document')
  directives = .Table~new
  version = reader~attribute('yaml-version')
  if .nil \== version then directives['yamlVersion'] = version
  reader~next
  do while reader~tag == 'tag-directive', reader~kind == 'empty'
    if \directives~hasIndex('tagHandles') then directives['tagHandles'] = .Table~new
    directives['tagHandles'][reader~required('handle')] = reader~required('prefix')
    reader~next
  end
  object = self~element
  reader~close('document')
  reader~close('yaml')
  self~resolveMerges
  if \directives~isEmpty then directivesMap[object] = directives
  return object

/* The value of the element whose start tag was read.                         */
::method element private
  expose xmlAnchors reader
  tag = reader~tag
  empty = reader~kind == 'empty'
  if reader~kind == 'close' | reader~kind == 'end' then
    reader~fail('An element is missing')
  name = reader~attribute('anchor')
  yamlTag = reader~attribute('tag')
  type = reader~attribute('type')
  select case tag
    when 'alias' then do
      name = reader~required('anchor')
      if \xmlAnchors~hasIndex(name) then reader~fail('No element has the anchor "'name'"')
      if \empty then reader~close('alias')
      return xmlAnchors[name]
    end
    when 'scalar' then do
      if empty then string = ''
      else string = reader~content('scalar')
      select case type
        when 'null' then value = .nil
        when 'bool' then
          if empty then value = ''
          else if string~upper == 'TRUE' then value = .YamlBoolean~true
          else value = .YamlBoolean~false
        when 'int', 'float' then
          if empty then value = ''
          else value = xmlNumber(string, type)
        otherwise value = string
      end
    end
    when 'sequence' then value = .Array~new
    when 'mapping' then value = .Table~new
    otherwise reader~fail('Unknown element <'tag'>')
  end
  object = value
  if .nil \== yamlTag then object = .YamlTagged~new(yamlTag, value)
  if .nil \== name then do
    if .nil \== object, object~isA(.String) then object = .AnchoredString~new(object)
    xmlAnchors[name] = object
  end
  if tag == 'sequence', \empty then do while reader~another('item', 'sequence')
    value~append(self~inside('item'))
  end
  if tag == 'mapping', \empty then self~entries(value)
  return object

/* The value inside the element NAME, whose start tag was read.               */
::method inside private
  expose reader
  use strict arg name
  reader~next
  value = self~element
  reader~close(name)
  return value

::method entries private
  expose merges reader
  use strict arg map
  sources = .Array~new
  do forever
    reader~next
    if reader~tag == 'merge', reader~kind == 'empty' then do
      sources~append(reader~required('anchor'))
      iterate
    end
    if reader~tag == 'mapping', reader~kind == 'close' then leave
    if reader~tag \== 'entry' | reader~kind \== 'open' then
      reader~fail('<entry> or </mapping> is missing')
    reader~open('key')
    key = self~inside('key')
    reader~open('value')
    map[key] = self~inside('value')
    reader~close('entry')
  end
  if \sources~isEmpty then merges~append(.Array~of(map, sources))

/* A merge can name a mapping that comes later in the text, so they are done  */
/* at the end, each after the merges of its sources.                          */
::method resolveMerges private
  expose xmlAnchors mergeSourceMap merges reader
  do merge over merges
    mappings = .Array~new
    do name over merge[2]
      if \xmlAnchors~hasIndex(name) then reader~fail('No element has the anchor "'name'"')
      source = xmlAnchors[name]
      if .nil \== source, source~isA(.YamlTagged) then source = source~value
      if .nil == source then iterate
      if source~isA(.Table) then mappings~append(source)
    end
    mergeSourceMap[merge[1]] = mappings
  end
  done = .IdentityTable~new
  do merge over merges
    self~mergeInto(merge[1], done)
  end

::method mergeInto private
  expose mergeSourceMap
  use strict arg map, done
  if done~hasIndex(map) then return
  done[map] = .true
  do source over mergeSourceMap[map]
    if mergeSourceMap~hasIndex(source) then self~mergeInto(source, done)
    do with index key item value over source
      if \map~hasIndex(key) then map[key] = value
    end
  end


/* The tags of an XML text, one after the other.                              */
::class XmlReader private

/* What NEXT found: its name, and 'open', 'close', 'empty' (an element        */
/* without content), or 'end' where no tag follows.                           */
::attribute kind get
::attribute tag get

::method init
  expose text at
  use strict arg text
  self~init:super
  at = 1

/* Reads the next tag, past blanks, comments, declarations and processing     */
/* instructions.                                                              */
::method next
  expose text at kind tag attributes
  attributes = ''
  do forever
    at = text~verify('20090a0d'x, 'N', at)
    if at = 0 then do
      at = text~length + 1
      kind = 'end'
      tag = ''
      return
    end
    select
      when text~match(at, '<?') then end = '?>'
      when text~match(at, '<!--') then end = '-->'
      when text~match(at, '<!') then end = '>'
      otherwise leave
    end
    stop = text~pos(end, at)
    if stop = 0 then self~fail('No' end 'after' text~substr(at, 4)~strip)
    at = stop + end~length
  end
  stop = text~pos('>', at)
  if text[at] \== '<' | stop = 0 then self~fail('A tag is missing')
  inner = text~substr(at + 1, stop - at - 1)
  at = stop + 1
  select
    when inner~startsWith('/') then do
      kind = 'close'
      inner = inner~substr(2)
    end
    when inner~endsWith('/') then do
      kind = 'empty'
      inner = inner~left(inner~length - 1)
    end
    otherwise kind = 'open'
  end
  parse value inner~translate(' ', '090a0d'x) with tag attributes

/* The value of an attribute of the tag, or .nil.                             */
::method attribute
  expose attributes
  use strict arg name
  rest = attributes
  do while rest \= ''
    parse var rest found '=' rest
    rest = rest~strip('L')
    quote = rest~left(1)
    if quote \== '"', quote \== "'" then self~fail('An attribute has no value in quotes')
    parse var rest (quote) value (quote) rest
    if found~strip == name then return rexxText(value)
  end
  return .nil

::method required
  expose tag
  use strict arg name
  value = self~attribute(name)
  if .nil == value then self~fail('<'tag'> has no attribute "'name'"')
  return value

::method open
  expose kind tag
  use strict arg name
  self~next
  if tag \== name | kind \== 'open' then self~fail('<'name'> is missing')

::method close
  expose kind tag
  use strict arg name
  self~next
  if tag \== name | kind \== 'close' then self~fail('</'name'> is missing')

/* Whether one more <NAME> follows in <PARENT>, or its end tag.               */
::method another
  expose kind tag
  use strict arg name, parent
  self~next
  if tag == name, kind == 'open' then return .true
  if tag == parent, kind == 'close' then return .false
  self~fail('<'name'> or </'parent'> is missing')

/* The text up to the end tag of the element NAME, whose start tag was read.  */
::method content
  expose text at
  use strict arg name
  stop = text~pos('<', at)
  if stop = 0 then self~fail('</'name'> is missing')
  content = text~substr(at, stop - at)
  at = stop
  self~close(name)
  return rexxText(content)

::method fail
  use strict arg message
  call fail 'XML', message, 0, ''

/* The string that XMLTEXT wrote as TEXT.                                     */
::routine rexxText
  use strict arg text
  amp = text~pos('&')
  if amp = 0 then return text
  string = .MutableBuffer~new
  at = 1
  do while amp > 0
    string~append(text~substr(at, amp - at))
    stop = text~pos(';', amp + 1)
    /* An absent semicolon, as with a PARSE literal that was not found,   */
    /* leaves the whole remainder as the entity's name.                  */
    if stop = 0 then stop = text~length + 1
    name = text~substr(amp + 1, stop - amp - 1)
    select case name
      when 'lt' then string~append('<')
      when 'gt' then string~append('>')
      when 'quot' then string~append('"')
      when 'apos' then string~append("'")
      when 'amp' then string~append('&')
      otherwise
        parse var name '#' number
        if number~startsWith('x'), number~substr(2)~datatype('X') then
          number = number~substr(2)~x2d
        if \number~datatype('W') then call fail 'XML', 'Unknown entity &'name';', 0, ''
        string~append(utf8(number))
    end
    at = stop + 1
    amp = text~pos('&', at)
  end
  return string~append(text~substr(at))~string

::routine utf8
  use strict arg number
  select
    when number < 128 then return number~d2c(1)
    when number < 2048 then return (192 + number % 64)~d2c(1)(128 + number // 64)~d2c(1)
    when number < 65536 then return (224 + number % 4096)~d2c(1) || -
      (128 + number % 64 // 64)~d2c(1) || (128 + number // 64)~d2c(1)
    otherwise return (240 + number % 262144)~d2c(1) || -
      (128 + number % 4096 // 64)~d2c(1) || -
      (128 + number % 64 // 64)~d2c(1) || (128 + number // 64)~d2c(1)
  end


/*----------------------------------------------------------------------------*/
/* Comparing.                                                                 */
/*----------------------------------------------------------------------------*/
/* Nothing equals an argument that is left out, and a third one is ignored.    */
::routine yaml.deepEqual public
  use arg expected, actual
  if arg(1, 'o') | arg(2, 'o') then return .false
  if .nil == expected | .nil == actual then return .nil == expected & .nil == actual
  if expected~isA(.YamlTagged) | actual~isA(.YamlTagged) then do
    if \expected~isA(.YamlTagged) | \actual~isA(.YamlTagged) then return .false
    if expected~tag \== actual~tag then return .false
    return yaml.deepEqual(expected~value, actual~value)
  end
  /* A collection equals itself, however often it holds the same parts.       */
  if expected~isA(.Table), actual~isA(.Table) then do
    if expected == actual then return .true
    if expected~items \= actual~items then return .false
    others = .nil
    do with index key item value over expected
      if actual~hasIndex(key) then do
        if \yaml.deepEqual(value, actual[key]) then return .false
        iterate
      end
      /* A key that is a collection equals only itself as an index.           */
      if .nil == others then others = actual~allIndexes
      found = .false
      do other over others
        if \yaml.deepEqual(key, other) then iterate
        found = yaml.deepEqual(value, actual[other])
        if found then leave
      end
      if \found then return .false
    end
    return .true
  end
  if expected~isA(.Array), actual~isA(.Array) then do
    if expected~items \= actual~items then return .false
    do index = 1 to expected~items
      value = expected[index]
      other = actual[index]
      if expected == actual then return .true
      if \yaml.deepEqual(value, other) then return .false
    end
    return .true
  end
  return expected == actual


/*----------------------------------------------------------------------------*/
/* Shared helpers.                                                            */
/*----------------------------------------------------------------------------*/

/* Raises the error for a fault in a text of the KIND YAML or XML.            */
::routine fail
  use strict arg kind, message, line, context
  if .nil == context then context = ''
  error = .YamlError~new(message, line, 0, context)
  raise syntax 88.941 array (kind, error~located, line, 0, context)

/* A text that is a string, or an array of its lines.                         */
::routine textOf
  use strict arg input
  if .nil \== input then do
    if input~isA(.String) then return input
    if input~isA(.Array) then return input~toString('L', '0a'x)
  end
  raise syntax 93.961 array ('input')

/* The lines of a text, without their line ends.                              */
::routine linesOf
  use strict arg text
  text = text~changeStr('0d0a'x, '0a'x)~translate('0a'x, '0d'x)
  if text~endsWith('0a'x) then text = text~left(text~length - 1)
  return text~makeArray('0a'x)

::routine readFile
  use strict arg path
  stream = .Stream~new(path)
  result = stream~open('read shared')
  if result \== 'READY:' then raise syntax 98.999 array (path, result)
  text = stream~charIn(1, stream~chars)
  stream~close
  return text

/* Replaces the content of the file PATH.                                     */
::routine writeFile
  use strict arg path, text
  stream = .Stream~new(path)
  result = stream~open('write replace')
  if result \== 'READY:' then raise syntax 98.920 array (path, result)
  stream~charOut(text)
  stream~close
